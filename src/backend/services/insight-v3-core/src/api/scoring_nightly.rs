use std::collections::HashMap;

use chrono::{Days, NaiveDate};
use serde_json::{Value, json};
use toolkit_canonical_errors::CanonicalError;
use uuid::Uuid;

use super::AppState;
use super::errors::ApiErrors;
use super::scoring::{
    RecalculateRequest, RunStamp, readings, run_calculation_by, scoring_roster, store_error,
};
use crate::domain::access::{Caller, PersonId};
use crate::domain::scoring::calculate::{CohortRunStatus, PlanPerson, score_plan};
use crate::domain::scoring::plan::{
    PreviewPerson, ScoringPlan, SourceTitle, assign, is_v2_document,
};

pub(crate) const SYSTEM: &str = "system";

const WINDOW: Days = Days::new(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BaselineKind {
    Published,
    Snapshot,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BaselineRun<'a> {
    pub(crate) id: &'a str,
    pub(crate) compat_id: Option<&'a str>,
    pub(crate) kind: BaselineKind,
}

pub(crate) struct NightlyOptions {
    pub(crate) cohorts_v2: bool,
    pub(crate) titles: Vec<(String, String, String)>,
}

pub(crate) fn nightly_request(today: NaiveDate) -> RecalculateRequest {
    let from = today - WINDOW;
    RecalculateRequest {
        from: day(from),
        to: day(today),
        compare_from: Some(day(from - WINDOW)),
        compare_to: Some(day(from)),
        config_version: None,
        scoring_version: None,
        dry_run: false,
    }
}

pub(crate) fn choose_baseline<'a>(runs: &[BaselineRun<'a>], compat_id: &str) -> Option<&'a str> {
    if let Some(run) = runs
        .iter()
        .find(|run| run.compat_id == Some(compat_id) && run.kind == BaselineKind::Published)
    {
        return Some(run.id);
    }
    runs.iter()
        .find(|run| run.compat_id == Some(compat_id) && run.kind == BaselineKind::Snapshot)
        .map(|run| run.id)
}

pub(crate) async fn run_nightly(
    state: &AppState,
    today: NaiveDate,
) -> Result<Value, CanonicalError> {
    run_nightly_with(
        state,
        today,
        NightlyOptions {
            cohorts_v2: crate::domain::scoring::plan::SCORING_COHORTS_V2,
            titles: Vec::new(),
        },
    )
    .await
}

pub(crate) async fn run_nightly_with(
    state: &AppState,
    today: NaiveDate,
    options: NightlyOptions,
) -> Result<Value, CanonicalError> {
    let system = Caller::administrator(PersonId::new(Uuid::nil()));
    if !options.cohorts_v2 {
        return run_calculation_by(state, system, SYSTEM, nightly_request(today), None).await;
    }
    let Some(version) = state
        .scoring()
        .active_version()
        .await
        .map_err(|error| store_error(&error))?
    else {
        tracing::warn!(
            "Nightly scoring skipped the tenant. The tenant has no active scoring plan."
        );
        return Ok(json!({ "skipped": true, "reason": "no_active_plan" }));
    };
    let stored = state
        .scoring()
        .config(version)
        .await
        .map_err(|error| store_error(&error))?
        .ok_or_else(|| {
            tracing::warn!(
                version,
                "Nightly scoring skipped the tenant. The active scoring plan is missing."
            );
            store_error(&crate::store::scoring::StoreError::Failed)
        })?;
    let plan = ScoringPlan::parse(stored.document.clone()).map_err(|error| {
        super::scoring::ScoringApiError::invalid_field("config", error.to_string())
    })?;
    let request = nightly_request(today);
    let baseline = baseline_id(state, &request, &plan.scoring_compat_id).await?;
    let stamp = RunStamp {
        baseline_run_id: baseline,
        scoring_compat_id: plan.scoring_compat_id.clone(),
    };
    if is_v2_document(&stored.document) {
        return publish_cohort_plan(state, system, version, &plan, &request, &stamp, &options)
            .await;
    }
    let mut pinned = request;
    pinned.config_version = Some(version);
    run_calculation_by(state, system, SYSTEM, pinned, Some(stamp)).await
}

fn day(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

async fn baseline_id(
    state: &AppState,
    request: &RecalculateRequest,
    compat_id: &str,
) -> Result<Option<String>, CanonicalError> {
    let (Some(from), Some(to)) = (&request.compare_from, &request.compare_to) else {
        return Ok(None);
    };
    let runs = state
        .scoring()
        .runs_for_window(from, to)
        .await
        .map_err(|error| store_error(&error))?;
    let candidates: Vec<BaselineRun<'_>> = runs
        .iter()
        .map(|run| BaselineRun {
            id: run.id.as_str(),
            compat_id: run
                .document
                .get("scoring_compat_id")
                .and_then(Value::as_str),
            kind: if run.document.get("kind").and_then(Value::as_str) == Some("snapshot") {
                BaselineKind::Snapshot
            } else {
                BaselineKind::Published
            },
        })
        .collect();
    Ok(choose_baseline(&candidates, compat_id).map(ToOwned::to_owned))
}

async fn publish_cohort_plan(
    state: &AppState,
    caller: Caller,
    version: u64,
    plan: &ScoringPlan,
    request: &RecalculateRequest,
    stamp: &RunStamp,
    options: &NightlyOptions,
) -> Result<Value, CanonicalError> {
    // INVARIANT: the permit lives until the run answers; it is what caps
    // concurrent scoring runs at one.
    let _permit = std::sync::Arc::clone(state.scoring_slots())
        .try_acquire_owned()
        .map_err(|_| {
            super::scoring::ScoringApiError::resource_exhausted(
                "a scoring run is in progress; try again when it ends",
            )
            .with_quota_violation("scoring runs", "concurrency limit reached")
            .create()
        })?;
    let people = if state.preset_scores().is_some() {
        preset_people(state, &options.titles)
    } else {
        scoring_roster(state).await?
    };
    let sources = source_names(&people);
    let source_refs: Vec<&str> = sources.iter().map(String::as_str).collect();
    let assignments = assign(plan, &people, &source_refs);
    let assigned: HashMap<String, String> = assignments
        .iter()
        .filter_map(|assignment| {
            assignment
                .cohort_id
                .clone()
                .map(|cohort| (assignment.person_id.clone(), cohort))
        })
        .collect();
    let compare = request
        .compare_from
        .as_ref()
        .zip(request.compare_to.as_ref())
        .map(|(from, to)| (from.clone(), to.clone()));
    let mut now = Vec::new();
    let mut prior = Vec::new();
    for cohort in &plan.cohorts {
        let (current, earlier) = readings(
            state,
            &caller,
            &cohort.formula,
            &request.from,
            &request.to,
            compare.as_ref(),
        )
        .await?;
        now.extend(in_cohort(current, &cohort.id, &assigned));
        prior.extend(in_cohort(earlier, &cohort.id, &assigned));
    }
    let runs = score_plan(plan, &now, &prior);
    let id = Uuid::now_v7().to_string();
    let mut document = json!({
        "run_id": &id,
        "schema_version": 2,
        "kind": "published",
        "from": request.from,
        "to": request.to,
        "compare_from": request.compare_from,
        "compare_to": request.compare_to,
        "config_version": version,
        "scoring_compat_id": stamp.scoring_compat_id,
        "cohorts": runs.iter().map(|run| json!({
            "id": run.id,
            "status": cohort_status(run.status),
            "report": run.report,
        })).collect::<Vec<_>>(),
    });
    if let Some(baseline) = &stamp.baseline_run_id {
        document["baseline_run_id"] = Value::String(baseline.clone());
    }
    state
        .scoring()
        .insert_run(&id, &document, SYSTEM)
        .await
        .map_err(|error| store_error(&error))?;
    Ok(json!({
        "run_id": id,
        "config_version": version,
        "schema_version": 2,
    }))
}

fn preset_people(state: &AppState, titles: &[(String, String, String)]) -> Vec<PreviewPerson> {
    let Some(readings) = state.preset_scores() else {
        return Vec::new();
    };
    readings
        .now
        .iter()
        .map(|person| PreviewPerson {
            person_id: person.id.clone(),
            titles: titles
                .iter()
                .filter(|title| title.0 == person.id)
                .map(|title| SourceTitle {
                    source_type: title.1.clone(),
                    job_title: title.2.clone(),
                })
                .collect(),
        })
        .collect()
}

fn source_names(people: &[PreviewPerson]) -> Vec<String> {
    let mut names = Vec::new();
    for person in people {
        for title in &person.titles {
            if !names.contains(&title.source_type) {
                names.push(title.source_type.clone());
            }
        }
    }
    names
}

fn in_cohort(
    people: Vec<crate::domain::scoring::InputPerson>,
    cohort: &str,
    assigned: &HashMap<String, String>,
) -> Vec<PlanPerson> {
    people
        .into_iter()
        .filter(|person| assigned.get(&person.id).map(String::as_str) == Some(cohort))
        .map(|person| PlanPerson {
            cohort_id: Some(cohort.to_owned()),
            person,
        })
        .collect()
}

fn cohort_status(status: CohortRunStatus) -> &'static str {
    match status {
        CohortRunStatus::Scored => "scored",
        CohortRunStatus::TooSmall => "too_small",
        CohortRunStatus::Empty => "empty",
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::nightly_request;

    fn day(raw: &str) -> NaiveDate {
        NaiveDate::parse_from_str(raw, "%Y-%m-%d").unwrap_or_else(|error| panic!("{raw}: {error}"))
    }

    #[test]
    fn a_published_baseline_wins_over_a_newer_snapshot() {
        let runs = [
            super::BaselineRun {
                id: "snapshot",
                compat_id: Some("compat"),
                kind: super::BaselineKind::Snapshot,
            },
            super::BaselineRun {
                id: "published",
                compat_id: Some("compat"),
                kind: super::BaselineKind::Published,
            },
        ];

        assert_eq!(super::choose_baseline(&runs, "compat"), Some("published"));
    }

    #[test]
    fn a_snapshot_is_the_baseline_when_no_published_run_matches() {
        let runs = [
            super::BaselineRun {
                id: "other",
                compat_id: Some("other"),
                kind: super::BaselineKind::Published,
            },
            super::BaselineRun {
                id: "snapshot",
                compat_id: Some("compat"),
                kind: super::BaselineKind::Snapshot,
            },
        ];

        assert_eq!(super::choose_baseline(&runs, "compat"), Some("snapshot"));
        assert_eq!(super::choose_baseline(&runs, "missing"), None);
    }

    #[test]
    fn the_nightly_window_is_90_full_days_against_the_90_before() {
        let request = nightly_request(day("2026-12-03"));

        assert_eq!(request.from, "2026-09-04");
        assert_eq!(request.to, "2026-12-03");
        assert_eq!(request.compare_from.as_deref(), Some("2026-06-06"));
        assert_eq!(request.compare_to.as_deref(), Some("2026-09-04"));
        assert_eq!(request.config_version, None);
        assert_eq!(request.scoring_version, None);
        assert!(!request.dry_run);
    }
}
