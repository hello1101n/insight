use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use toolkit_canonical_errors::CanonicalError;
use uuid::Uuid;

use super::AppState;
use super::errors::ApiErrors;
use super::scoring::{
    RecalculateRequest, ScoringApiError, identity_error, readings, service_bearer, store_error,
};
use crate::domain::access::{Caller, PersonId};
use crate::domain::scoring::InputPerson;
use crate::domain::scoring::calculate::{
    CohortRun, CohortRunStatus, PlanPerson, Report, score_plan, view_for,
};
use crate::domain::scoring::plan::{
    Assignment, MatchedBy, PreviewPerson, ScoringPlan, SourceTitle, assign,
};

pub(crate) fn is_cohort_document(document: &Value) -> bool {
    document.get("schema_version").and_then(Value::as_u64) == Some(2)
        && document.get("cohorts").is_some()
}

pub(crate) fn percentile_rank(score: i32, scores: &[i32]) -> u32 {
    let total = u32::try_from(scores.len()).unwrap_or(0);
    if total == 0 {
        return 0;
    }
    let below = u32::try_from(scores.iter().filter(|item| **item < score).count()).unwrap_or(0);
    below.saturating_mul(100) / total
}

pub(crate) async fn store_activation_snapshot(
    state: &AppState,
    caller: &Caller,
    version: u64,
    plan: &ScoringPlan,
) -> Result<Value, CanonicalError> {
    let today = chrono::Utc::now().date_naive();
    let window = super::scoring_nightly::nightly_request(today);
    let (Some(from), Some(to)) = (window.compare_from, window.compare_to) else {
        return Ok(json!({ "snapshot": false }));
    };
    let by = caller.person.to_string();
    store_snapshot(state, caller, &by, Some(version), plan, (from, to)).await
}

pub(crate) async fn ensure_baseline(
    state: &AppState,
    caller: &Caller,
    by: &str,
    version: Option<u64>,
    plan: &ScoringPlan,
    request: &RecalculateRequest,
) -> Result<(), CanonicalError> {
    let Some(compare) = request.compare_from.clone().zip(request.compare_to.clone()) else {
        return Ok(());
    };
    if request.dry_run || baseline_for(state, plan, Some(&compare)).await?.is_some() {
        return Ok(());
    }
    store_snapshot(state, caller, by, version, plan, compare)
        .await
        .map(|_| ())
}

async fn store_snapshot(
    state: &AppState,
    caller: &Caller,
    by: &str,
    version: Option<u64>,
    plan: &ScoringPlan,
    (from, to): (String, String),
) -> Result<Value, CanonicalError> {
    let request = RecalculateRequest {
        from,
        to,
        compare_from: None,
        compare_to: None,
        config_version: version,
        scoring_version: None,
        dry_run: false,
    };
    publish_cohort_run(state, caller, by, version, plan, &request, "snapshot").await
}

pub(crate) async fn publish_cohort_run(
    state: &AppState,
    caller: &Caller,
    by: &str,
    version: Option<u64>,
    plan: &ScoringPlan,
    request: &RecalculateRequest,
    kind: &str,
) -> Result<Value, CanonicalError> {
    score_cohort_run(state, caller, plan, request, kind)
        .await?
        .store(state, by, version)
        .await
}

pub(crate) struct ScoredRun {
    _permit: tokio::sync::OwnedSemaphorePermit,
    id: String,
    document: Value,
    scoring_version: String,
    scored: u32,
    insert: bool,
}

pub(crate) async fn score_cohort_run(
    state: &AppState,
    caller: &Caller,
    plan: &ScoringPlan,
    request: &RecalculateRequest,
    kind: &str,
) -> Result<ScoredRun, CanonicalError> {
    // INVARIANT: the permit lives until the run answers; it is what caps
    // concurrent scoring runs at MAX_CONCURRENT_RUNS.
    let permit = std::sync::Arc::clone(state.scoring_slots())
        .try_acquire_owned()
        .map_err(|_| {
            ScoringApiError::resource_exhausted(
                "a scoring run is in progress; try again when it ends",
            )
            .with_quota_violation("scoring runs", "concurrency limit reached")
            .create()
        })?;
    let preview = preview_people(state).await?;
    let sources = source_names(&preview);
    let source_refs: Vec<&str> = sources.iter().map(String::as_str).collect();
    let assignments = assign(plan, &preview, &source_refs);
    let assigned = cohort_of(&assignments);
    let compare = request
        .compare_from
        .as_ref()
        .zip(request.compare_to.as_ref())
        .map(|(from, to)| (from.clone(), to.clone()));
    let baseline = baseline_for(state, plan, compare.as_ref()).await?;
    let (names, now, prior) = read_cohorts(
        state,
        caller,
        plan,
        request,
        &assigned,
        baseline.as_ref(),
        compare.as_ref(),
    )
    .await?;
    let mut runs = score_plan(plan, &now, &prior);
    clear_moved_deltas(&mut runs, &assigned, baseline.as_ref());
    let id = Uuid::now_v7().to_string();
    let mut document = run_document(&id, plan, request, &assignments, &names, &runs);
    document["kind"] = Value::String(kind.to_owned());
    if let Some(baseline) = &baseline {
        document["baseline_run_id"] = Value::String(baseline.run_id.clone());
        document["baseline_as_of"] = Value::String(baseline.as_of.clone());
    }
    if kind == "snapshot" {
        document["assignment_source"] = Value::String("as_of_snapshot".to_owned());
        document["snapshot_date"] = Value::String(
            chrono::Utc::now()
                .date_naive()
                .format("%Y-%m-%d")
                .to_string(),
        );
    }
    let scoring_version = plan.cohorts.first().map_or_else(
        || "2.0".to_owned(),
        |cohort| cohort.formula.label().to_owned(),
    );
    let scored: u32 = runs
        .iter()
        .filter_map(|run| run.report.as_ref())
        .map(|report| report.scored)
        .sum();
    if !request.dry_run && kind == "published" && scored == 0 {
        return Err(ScoringApiError::invalid_field(
            "config",
            "nobody has enough factors to score".to_owned(),
        ));
    }
    Ok(ScoredRun {
        _permit: permit,
        id,
        document,
        scoring_version,
        scored,
        insert: !request.dry_run && (kind != "snapshot" || !assigned.is_empty()),
    })
}

impl ScoredRun {
    pub(crate) async fn store(
        mut self,
        state: &AppState,
        by: &str,
        version: Option<u64>,
    ) -> Result<Value, CanonicalError> {
        self.document["config_version"] = version.map_or(Value::Null, Value::from);
        if self.insert {
            state
                .scoring()
                .insert_run(&self.id, &self.document, by)
                .await
                .map_err(|error| store_error(&error))?;
        }
        Ok(json!({
            "run_id": self.id,
            "config_version": version,
            "schema_version": 2,
            "scoring_version": self.scoring_version,
            "scored": self.scored,
        }))
    }
}

pub(crate) fn cohort_list(document: &Value, visible: &HashSet<PersonId>) -> Value {
    let min_visible = document["min_visible_stats"].as_u64().unwrap_or(0);
    let mut cohorts = Vec::new();
    let mut people = Vec::new();
    let members = document["members"].as_array();
    if let Some(stored) = document["cohorts"].as_array() {
        for cohort in stored {
            append_cohort(
                cohort,
                visible,
                members,
                min_visible,
                document,
                &mut cohorts,
                &mut people,
            );
        }
    }
    if let Some(members) = members {
        for member in members {
            let id = member["person_id"].as_str().unwrap_or_default();
            if people.iter().any(|person| person["person_id"] == id) {
                continue;
            }
            if !person_visible(id, visible) {
                continue;
            }
            people.push(json!({
                "person_id": id,
                "name": member["name"].as_str().unwrap_or(id),
                "scored": false,
                "score": Value::Null,
                "band_id": Value::Null,
                "band_label": Value::Null,
                "rank": Value::Null,
                "delta": Value::Null,
                "job_title": member["job_title"].clone(),
                "job_title_source": member["job_title_source"].clone(),
                "cohort_id": member["cohort_id"].clone(),
                "cohort_label": member["cohort_label"].clone(),
                "status": member["status"].as_str().unwrap_or("role_not_mapped"),
                "pillars": [],
            }));
        }
    }
    let mut body = json!({
        "run_id": document["run_id"].clone(),
        "from": document["from"].clone(),
        "to": document["to"].clone(),
        "compare_from": document["compare_from"].clone(),
        "compare_to": document["compare_to"].clone(),
        "scoring_version": cohorts.first().and_then(|cohort| cohort["scoring_version"].as_str()).unwrap_or("2.0"),
        "config_version": document["config_version"].clone(),
        "show_ranks": document["show_ranks"].as_bool().unwrap_or(true),
        "scored": people.iter().filter(|person| person["scored"] == true).count(),
        "median": Value::Null,
        "min_visible_stats": document["min_visible_stats"].clone(),
        "pillars": [],
        "cohorts": cohorts,
        "people": people,
    });
    if let Some(date) = document
        .get("baseline_as_of")
        .filter(|date| date.is_string())
    {
        body["baseline_as_of"] = date.clone();
    }
    body
}

pub(crate) fn cohort_detail(
    document: &Value,
    person_id: &str,
    visible: &HashSet<PersonId>,
) -> Option<Value> {
    let list = cohort_list(document, visible);
    let person = list["people"]
        .as_array()?
        .iter()
        .find(|item| item["person_id"] == person_id)?;
    let cohort_id = person["cohort_id"].as_str();
    let cohort = document["cohorts"].as_array().and_then(|cohorts| {
        cohorts
            .iter()
            .find(|cohort| cohort["id"].as_str() == cohort_id)
    });
    let report = cohort
        .and_then(|cohort| cohort.get("report"))
        .cloned()
        .and_then(|value| serde_json::from_value::<Report>(value).ok());
    let min_visible = document["min_visible_stats"].as_u64().unwrap_or(0);
    let viewed = report
        .as_ref()
        .map(|report| view_for(report, &visible_strings(visible)));
    let seen_scores: Vec<i32> = viewed
        .as_ref()
        .map(|item| {
            item.people
                .iter()
                .filter_map(|person| person.score)
                .collect()
        })
        .unwrap_or_default();
    let hide_rank = !ranks_shown(document, report.as_ref())
        || viewed
            .as_ref()
            .is_none_or(|item| u64::from(item.scored) < min_visible);
    let found = viewed
        .as_ref()
        .and_then(|item| item.people.iter().find(|item| item.id == person_id));
    let percentile = found
        .and_then(|item| item.score)
        .filter(|_| !hide_rank)
        .map(|score| percentile_rank(score, &seen_scores));
    let rank = found.and_then(|item| item.rank).filter(|_| !hide_rank);
    let mut detail = json!({
        "run_id": document["run_id"].clone(),
        "from": document["from"].clone(),
        "to": document["to"].clone(),
        "compare_from": document["compare_from"].clone(),
        "compare_to": document["compare_to"].clone(),
        "scoring_version": report.as_ref().map_or_else(|| "2.0".to_owned(), |item| item.scoring_version.clone()),
        "config_version": document["config_version"].clone(),
        "show_ranks": !hide_rank,
        "normalization": report.as_ref().map_or_else(|| "cohort_relative".to_owned(), |item| item.normalization.clone()),
        "winsor_low": report.as_ref().and_then(|item| item.winsor_low),
        "winsor_high": report.as_ref().and_then(|item| item.winsor_high),
        "scored": viewed.as_ref().map_or(0, |item| item.scored),
        "median": viewed.as_ref().and_then(|item| item.median).filter(|_| !hide_rank),
        "min_visible_stats": document["min_visible_stats"].clone(),
        "bands": report.as_ref().map(|item| item.bands.clone()).unwrap_or_default(),
        "cohort": cohort_id.map(|id| json!({
            "id": id,
            "label": person["cohort_label"].as_str().unwrap_or(id),
        })),
        "person": {
            "person_id": person_id,
            "name": person["name"].clone(),
            "scored": person["scored"].clone(),
            "score": person["score"].clone(),
            "band_id": person["band_id"].clone(),
            "band_label": person["band_label"].clone(),
            "rank": rank,
            "percentile": percentile,
            "job_title": person["job_title"].clone(),
            "status": person["status"].clone(),
            "pillars": found.map(|item| item.pillars.clone()).unwrap_or_default(),
            "change": found.and_then(|item| item.change.clone()),
            "ahead": found.and_then(|item| item.ahead.clone()).filter(|_| !hide_rank),
            "context": found.map(|item| item.context.clone()).unwrap_or_default(),
        },
    });
    if hide_rank && let Some(pillars) = detail["person"]["pillars"].as_array_mut() {
        for factor in pillars
            .iter_mut()
            .filter_map(|pillar| pillar["factors"].as_array_mut())
            .flatten()
        {
            factor["median"] = Value::Null;
        }
    }
    if let Some(date) = document
        .get("baseline_as_of")
        .filter(|date| date.is_string())
    {
        detail["baseline_as_of"] = date.clone();
    }
    Some(detail)
}

fn append_cohort(
    cohort: &Value,
    visible: &HashSet<PersonId>,
    members: Option<&Vec<Value>>,
    min_visible: u64,
    document: &Value,
    cohorts: &mut Vec<Value>,
    people: &mut Vec<Value>,
) {
    let id = cohort["id"].as_str().unwrap_or_default();
    let label = cohort["label"].as_str().unwrap_or(id);
    let report = cohort
        .get("report")
        .cloned()
        .and_then(|value| serde_json::from_value::<Report>(value).ok());
    let pillars = report
        .as_ref()
        .map(|item| item.pillars.clone())
        .unwrap_or_default();
    let version = cohort["scoring_version"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| report.as_ref().map(|item| item.scoring_version.clone()))
        .unwrap_or_else(|| "2.0".to_owned());
    let show_ranks = ranks_shown(document, report.as_ref());
    cohorts.push(json!({
        "id": id,
        "label": label,
        "scoring_version": version,
        "show_ranks": show_ranks,
        "pillars": pillars,
    }));
    let Some(report) = report else {
        return;
    };
    let viewed = view_for(&report, &visible_strings(visible));
    let hide_rank = !show_ranks || u64::from(viewed.scored) < min_visible;
    for person in viewed.people {
        if !person_visible(&person.id, visible) {
            continue;
        }
        let stored = member_status(members, &person.id).unwrap_or("scored");
        let status = if person.scored {
            "scored"
        } else if stored == "scored" {
            "insufficient_data"
        } else {
            stored
        };
        let mut row = person_row(&person, Some(id), Some(label), status, !hide_rank);
        if let Some(member) =
            members.and_then(|items| items.iter().find(|item| item["person_id"] == person.id))
        {
            row["job_title"] = member["job_title"].clone();
            row["job_title_source"] = member["job_title_source"].clone();
            row["cohort_label"] = member["cohort_label"].clone();
        }
        people.push(row);
    }
}

fn ranks_shown(document: &Value, report: Option<&Report>) -> bool {
    document["show_ranks"].as_bool().unwrap_or(true) && report.is_none_or(|item| item.show_ranks)
}

fn person_row(
    person: &crate::domain::scoring::calculate::PersonReport,
    cohort_id: Option<&str>,
    cohort_label: Option<&str>,
    status: &str,
    show_rank: bool,
) -> Value {
    json!({
        "person_id": person.id,
        "name": person.name,
        "scored": person.scored,
        "score": person.score,
        "band_id": person.band_id,
        "band_label": person.band_label,
        "rank": show_rank.then_some(person.rank).flatten(),
        "delta": person.change.as_ref().map(|change| change.total),
        "job_title": Value::Null,
        "job_title_source": Value::Null,
        "cohort_id": cohort_id,
        "cohort_label": cohort_label,
        "status": status,
        "pillars": person.pillars.iter().map(|pillar| json!({
            "id": pillar.id,
            "points": pillar.points,
            "level": pillar.level,
            "band_id": pillar.band_id,
            "band_label": pillar.band_label,
        })).collect::<Vec<_>>(),
    })
}

fn member_status(members: Option<&Vec<Value>>, id: &str) -> Option<&'static str> {
    let status = members?
        .iter()
        .find(|member| member["person_id"] == id)?
        .get("status")?
        .as_str()?;
    Some(match status {
        "role_not_mapped" => "role_not_mapped",
        "cohort_too_small" => "cohort_too_small",
        "insufficient_data" => "insufficient_data",
        _ => "scored",
    })
}

fn label_of(plan: &ScoringPlan, id: &str) -> String {
    plan.cohorts
        .iter()
        .find(|cohort| cohort.id == id)
        .map_or_else(|| id.to_owned(), |cohort| cohort.label.clone())
}

fn cohort_body(run: &CohortRun, label: &str, scoring_version: &str) -> Value {
    json!({
        "id": run.id,
        "label": label,
        "scoring_version": scoring_version,
        "status": match run.status {
            CohortRunStatus::Scored => "scored",
            CohortRunStatus::TooSmall => "too_small",
            CohortRunStatus::Empty => "empty",
        },
        "report": run.report,
    })
}

fn member_rows(
    assignments: &[Assignment],
    names: &HashMap<String, String>,
    runs: &[CohortRun],
    plan: &ScoringPlan,
) -> Vec<Value> {
    let too_small: HashSet<&str> = runs
        .iter()
        .filter(|run| run.status == CohortRunStatus::TooSmall)
        .map(|run| run.id.as_str())
        .collect();
    assignments
        .iter()
        .map(|assignment| {
            let status = match (&assignment.matched_by, assignment.cohort_id.as_deref()) {
                (MatchedBy::Unmapped, _) => "role_not_mapped",
                (_, Some(cohort)) if too_small.contains(cohort) => "cohort_too_small",
                (MatchedBy::Override | MatchedBy::JobTitle | MatchedBy::Default, _) => "scored",
            };
            let label = assignment
                .cohort_id
                .as_deref()
                .map(|id| label_of(plan, id));
            let cohort = plan.cohorts.iter().find(|cohort| {
                assignment.cohort_id.as_deref() == Some(cohort.id.as_str())
            });
            json!({
                "person_id": assignment.person_id,
                "name": names.get(&assignment.person_id).cloned().unwrap_or_else(|| assignment.person_id.clone()),
                "cohort_id": assignment.cohort_id,
                "cohort_label": label,
                "status": status,
                "job_title": assignment.job_title,
                "job_title_source": assignment.job_title_source,
                "formula_revision": cohort.map(|cohort| cohort.formula_revision),
                "scoring_compat_id": cohort.map(|_| plan.scoring_compat_id.clone()),
            })
        })
        .collect()
}

fn cohort_of(assignments: &[Assignment]) -> HashMap<String, String> {
    assignments
        .iter()
        .filter_map(|assignment| {
            assignment
                .cohort_id
                .clone()
                .map(|cohort| (assignment.person_id.clone(), cohort))
        })
        .collect()
}

async fn read_cohorts(
    state: &AppState,
    caller: &Caller,
    plan: &ScoringPlan,
    request: &RecalculateRequest,
    assigned: &HashMap<String, String>,
    baseline: Option<&Baseline>,
    compare: Option<&(String, String)>,
) -> Result<(HashMap<String, String>, Vec<PlanPerson>, Vec<PlanPerson>), CanonicalError> {
    let mut names = HashMap::new();
    let mut now = Vec::new();
    let mut prior = Vec::new();
    for cohort in &plan.cohorts {
        let (current, earlier) = readings(
            state,
            caller,
            &cohort.formula,
            &request.from,
            &request.to,
            compare,
        )
        .await?;
        for person in &current {
            names.insert(person.id.clone(), person.name.clone());
        }
        now.extend(placed(current, &cohort.id, assigned));
        if let Some(baseline) = baseline {
            prior.extend(placed(earlier, &cohort.id, &baseline.assignment));
        }
    }
    Ok((names, now, prior))
}

fn run_document(
    id: &str,
    plan: &ScoringPlan,
    request: &RecalculateRequest,
    assignments: &[Assignment],
    names: &HashMap<String, String>,
    runs: &[CohortRun],
) -> Value {
    json!({
        "run_id": id,
        "schema_version": 2,
        "from": request.from,
        "to": request.to,
        "compare_from": request.compare_from,
        "compare_to": request.compare_to,
        "scoring_compat_id": plan.scoring_compat_id,
        "min_visible_stats": plan.min_visible_stats,
        "show_ranks": plan.show_ranks,
        "cohorts": runs.iter().map(|run| {
            let label = label_of(plan, &run.id);
            let scoring_version = plan.cohorts.iter().find(|cohort| cohort.id == run.id).map_or_else(
                || "2.0".to_owned(),
                |cohort| cohort.formula.label().to_owned(),
            );
            cohort_body(run, &label, &scoring_version)
        }).collect::<Vec<_>>(),
        "members": member_rows(assignments, names, runs, plan),
    })
}

fn clear_moved_deltas(
    runs: &mut [CohortRun],
    current: &HashMap<String, String>,
    baseline: Option<&Baseline>,
) {
    let Some(Baseline {
        assignment: earlier,
        ..
    }) = baseline
    else {
        for run in runs {
            let Some(report) = run.report.as_mut() else {
                continue;
            };
            for person in &mut report.people {
                person.change = None;
            }
        }
        return;
    };
    for run in runs {
        let Some(report) = run.report.as_mut() else {
            continue;
        };
        for person in &mut report.people {
            if current.get(&person.id).map(String::as_str)
                != earlier.get(&person.id).map(String::as_str)
            {
                person.change = None;
            }
        }
    }
}

struct Baseline {
    run_id: String,
    assignment: HashMap<String, String>,
    as_of: String,
}

async fn baseline_for(
    state: &AppState,
    plan: &ScoringPlan,
    compare: Option<&(String, String)>,
) -> Result<Option<Baseline>, CanonicalError> {
    let Some((from, to)) = compare else {
        return Ok(None);
    };
    let found = state
        .scoring()
        .baseline_run(from, to, &plan.scoring_compat_id)
        .await
        .map_err(|error| store_error(&error))?;
    Ok(found.map(|run| Baseline {
        assignment: assignment_of(&run.document),
        as_of: run.document["snapshot_date"].as_str().map_or_else(
            || run.created_at.date().format("%Y-%m-%d").to_string(),
            str::to_owned,
        ),
        run_id: run.id,
    }))
}

fn assignment_of(document: &Value) -> HashMap<String, String> {
    let mut assigned = HashMap::new();
    let Some(members) = document["members"].as_array() else {
        return assigned;
    };
    for member in members {
        let Some(id) = member["person_id"].as_str() else {
            continue;
        };
        let Some(cohort) = member["cohort_id"].as_str() else {
            continue;
        };
        assigned.insert(id.to_owned(), cohort.to_owned());
    }
    assigned
}

fn placed(
    people: Vec<InputPerson>,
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

async fn preview_people(state: &AppState) -> Result<Vec<PreviewPerson>, CanonicalError> {
    if let Some(preset) = state.preset_scores() {
        return Ok(preset
            .now
            .iter()
            .map(|person| PreviewPerson {
                person_id: person.id.clone(),
                titles: Vec::new(),
            })
            .collect());
    }
    let bearer = service_bearer(state).await?;
    let roster = state
        .identity()
        .tenant_people(&bearer)
        .await
        .map_err(|error| identity_error(&error))?;
    Ok(roster
        .into_iter()
        .map(|member| PreviewPerson {
            person_id: member.person.to_string(),
            titles: member
                .claims
                .into_iter()
                .map(|(source_type, job_title)| SourceTitle {
                    source_type,
                    job_title,
                })
                .collect(),
        })
        .collect())
}

fn visible_strings(visible: &HashSet<PersonId>) -> HashSet<String> {
    visible.iter().map(ToString::to_string).collect()
}

pub(super) fn person_visible(id: &str, visible: &HashSet<PersonId>) -> bool {
    PersonId::parse(id).is_some_and(|person| visible.contains(&person))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;

    use super::{cohort_detail, cohort_list, percentile_rank};
    use crate::domain::access::PersonId;

    const SEEN: &str = "00000000-0000-4000-8000-000000000011";
    const HIDDEN: &str = "00000000-0000-4000-8000-000000000012";

    #[test]
    fn the_percentile_counts_only_the_people_the_caller_sees() {
        let document = json!({
            "run_id": "run",
            "show_ranks": true,
            "min_visible_stats": 1,
            "cohorts": [{
                "id": "developer",
                "label": "Developer",
                "report": {
                    "scoring_version": "2.0",
                    "show_ranks": true,
                    "normalization": "cohort_relative",
                    "winsor_low": 0,
                    "winsor_high": 100,
                    "scored": 2,
                    "median": 50,
                    "bands": [],
                    "pillars": [],
                    "people": [
                        {"id": SEEN, "name": "Seen", "scored": true, "score": 75, "rank": 1, "pillars": [], "context": []},
                        {"id": HIDDEN, "name": "Hidden", "scored": true, "score": 25, "rank": 2, "pillars": [], "context": []}
                    ]
                }
            }],
            "members": [
                {"person_id": SEEN, "cohort_id": "developer", "status": "scored"},
                {"person_id": HIDDEN, "cohort_id": "developer", "status": "scored"}
            ]
        });
        let visible: HashSet<PersonId> = PersonId::parse(SEEN).into_iter().collect();

        let detail = cohort_detail(&document, SEEN, &visible);

        let percentile = detail
            .as_ref()
            .map(|item| item["person"]["percentile"].clone());
        assert_eq!(percentile, Some(json!(0)), "{detail:?}");
    }

    #[test]
    fn a_hidden_rank_hides_the_factor_medians() {
        let pillar = json!({
            "id": "flow", "label": "Flow", "weight": 100, "points": 75, "level": 75,
            "band_id": "strong", "band_label": "Strong",
            "factors": [{
                "id": "prs", "label": "PRs", "unit": null, "raw": 4.0,
                "percentile": 75.0, "median": 3.0, "weight": 100,
                "direction": "higher_is_better", "source": null
            }]
        });
        let document = json!({
            "run_id": "run",
            "show_ranks": false,
            "min_visible_stats": 1,
            "cohorts": [{
                "id": "developer",
                "label": "Developer",
                "report": {
                    "scoring_version": "2.0",
                    "show_ranks": false,
                    "normalization": "cohort_relative",
                    "winsor_low": 0,
                    "winsor_high": 100,
                    "scored": 1,
                    "median": 75,
                    "bands": [],
                    "pillars": [],
                    "people": [
                        {"id": SEEN, "name": "Seen", "scored": true, "score": 75, "rank": 1, "pillars": [pillar], "context": []}
                    ]
                }
            }],
            "members": [
                {"person_id": SEEN, "cohort_id": "developer", "status": "scored"}
            ]
        });
        let visible: HashSet<PersonId> = PersonId::parse(SEEN).into_iter().collect();

        let detail = cohort_detail(&document, SEEN, &visible).unwrap_or_default();

        let factor = &detail["person"]["pillars"][0]["factors"][0];
        assert_eq!(factor["raw"], json!(4.0), "{detail}");
        assert!(factor["median"].is_null(), "{detail}");
    }

    fn ranked_by_plan_not_by_formula() -> serde_json::Value {
        json!({
            "run_id": "run",
            "show_ranks": true,
            "min_visible_stats": 1,
            "cohorts": [{
                "id": "developer",
                "label": "Developer",
                "report": {
                    "scoring_version": "2.0",
                    "show_ranks": false,
                    "normalization": "cohort_relative",
                    "winsor_low": 0,
                    "winsor_high": 100,
                    "scored": 1,
                    "median": 75,
                    "bands": [],
                    "pillars": [],
                    "people": [
                        {"id": SEEN, "name": "Seen", "scored": true, "score": 75, "rank": 1, "pillars": [], "context": []}
                    ]
                }
            }],
            "members": [
                {"person_id": SEEN, "cohort_id": "developer", "status": "scored"}
            ]
        })
    }

    #[test]
    fn a_cohort_formula_that_hides_ranks_hides_them_in_the_list() {
        let visible: HashSet<PersonId> = PersonId::parse(SEEN).into_iter().collect();

        let list = cohort_list(&ranked_by_plan_not_by_formula(), &visible);

        assert_eq!(list["cohorts"][0]["show_ranks"], json!(false), "{list}");
        assert!(list["people"][0]["rank"].is_null(), "{list}");
    }

    #[test]
    fn a_cohort_formula_that_hides_ranks_hides_them_in_the_detail() {
        let visible: HashSet<PersonId> = PersonId::parse(SEEN).into_iter().collect();

        let detail =
            cohort_detail(&ranked_by_plan_not_by_formula(), SEEN, &visible).unwrap_or_default();

        assert_eq!(detail["show_ranks"], json!(false), "{detail}");
        assert!(detail["person"]["rank"].is_null(), "{detail}");
        assert!(detail["person"]["percentile"].is_null(), "{detail}");
        assert!(detail["median"].is_null(), "{detail}");
    }

    #[test]
    fn a_higher_score_has_a_higher_percentile() {
        assert_eq!(percentile_rank(40, &[10, 20, 30, 40]), 75);
        assert_eq!(percentile_rank(10, &[10, 20, 30, 40]), 0);
    }
}
