use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use authenticator_sdk::Bearer;
use axum::Json;
use axum::Router;
use axum::extract::{Extension, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use toolkit::api::{OpenApiRegistry, OperationBuilder, ParamSpec};
use toolkit_canonical_errors::{CanonicalError, Http, resource_error};
use uuid::Uuid;

use super::AppState;
use super::errors::ApiErrors;
use super::scoring_cohorts::person_visible;
use crate::domain::access::{Caller, PersonId};
use crate::domain::definition::DefinitionId;
use crate::domain::personal::values::ShareError;
use crate::domain::personal::values::{Asked, Team};
use crate::domain::query::time_window::{Window, WindowRequest, canonical_date};
use crate::domain::scoring::assemble::{RawValue, RosterPerson, assemble};
use crate::domain::scoring::calculate::{
    Ahead, PersonReport, Report, empty_reason, fill_sources, score, view_for,
};
use crate::domain::scoring::{
    ConfigError, DEFAULT_SCORING_VERSION, FactorSource, PresetReadings, ScoringConfig,
    UNLABELLED_SCORING_VERSION, default_config, referenced_metrics,
};
use crate::domain::surfaces::CustomError;
use crate::store::identity::IdentityError;
use crate::store::scoring::StoreError;

const MAX_WINDOW_DAYS: i64 = 400;
const ANALYTICS_TIMEOUT: Duration = Duration::from_secs(30);
const PEOPLE_BATCH: usize = 1000;
const METRICS_BATCH: usize = 50;
pub(crate) const MAX_CONCURRENT_RUNS: usize = 1;

pub(crate) struct ScoringService {
    client: authenticator_sdk::ServiceTokenClient,
    context: toolkit_security::SecurityContext,
}

impl std::fmt::Debug for ScoringService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ScoringService")
            .field("tenant_id", &self.context.subject_tenant_id())
            .finish_non_exhaustive()
    }
}

impl ScoringService {
    pub(crate) fn open(
        name: &str,
        key_path: &std::path::Path,
        endpoint: &str,
        tenant_id: &str,
    ) -> Result<Self, CanonicalError> {
        let client =
            authenticator_sdk::ServiceTokenClient::from_key_file(name, key_path, endpoint)?;
        let tenant = Uuid::parse_str(tenant_id).map_err(|error| {
            CanonicalError::internal(format!("the scoring tenant is not a UUID: {error}")).create()
        })?;
        let context = toolkit_security::SecurityContext::builder()
            .subject_id(Uuid::now_v7())
            .subject_tenant_id(tenant)
            .build()
            .map_err(|error| CanonicalError::internal(error.to_string()).create())?;

        Ok(Self { client, context })
    }

    async fn bearer(&self) -> Result<Bearer, CanonicalError> {
        Bearer::service(&self.client, &self.context).await
    }
}

#[resource_error("gts.cf.insight.insight_v3_core.scoring.v1~")]
pub(crate) struct ScoringApiError;

impl ApiErrors for ScoringApiError {
    fn invalid_field(field: &str, detail: String) -> CanonicalError {
        Self::invalid_argument()
            .with_field_violation(field, detail, "INVALID")
            .create()
    }

    fn timed_out(detail: &str) -> CanonicalError {
        Self::deadline_exceeded(detail).create()
    }

    fn name_taken(name: &str) -> CanonicalError {
        Self::already_exists(format!("`{name}` is already taken"))
            .with_resource(name)
            .create()
    }

    fn missing(resource: &str, detail: String) -> CanonicalError {
        Self::not_found(detail).with_resource(resource).create()
    }

    fn oversized(field: &str, detail: &str) -> CanonicalError {
        Self::invalid_argument()
            .with_field_violation(field, detail, "TOO_LARGE")
            .create()
    }
}

impl toolkit::api::api_dto::RequestApiDto for ScoringConfig {}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecalculateRequest {
    pub(crate) from: String,
    pub(crate) to: String,
    #[serde(default)]
    pub(crate) compare_from: Option<String>,
    #[serde(default)]
    pub(crate) compare_to: Option<String>,
    #[serde(default)]
    pub(crate) config_version: Option<u64>,
    /// A new scoring version for this run. A value that differs from the config's saves a copy of the config with it.
    #[serde(default)]
    pub(crate) scoring_version: Option<String>,
    /// Calculate and return a summary. Do not store a run.
    #[serde(default)]
    pub(crate) dry_run: bool,
}

#[derive(Debug, Deserialize)]
struct SaveQuery {
    #[serde(default)]
    expected_version: Option<u64>,
}

impl toolkit::api::api_dto::RequestApiDto for RecalculateRequest {}

#[derive(Debug, Deserialize)]
struct PersonQuery {
    person: Option<String>,
    #[serde(default)]
    cohort_id: Option<String>,
    #[serde(default)]
    schema: Option<String>,
}

pub(crate) fn register_routes(
    router: Router,
    openapi: &dyn OpenApiRegistry,
    state: &Arc<AppState>,
) -> Router {
    let read = OperationBuilder::get("/v1/scoring")
        .operation_id("insight_v3_core.scoring.read")
        .summary("Read the latest scoring run for the people the caller can see")
        .anonymous()
        .exposed()
        .param(
            ParamSpec::query("person")
                .description("One person id. Omit it for the list of everyone the caller can see."),
        )
        .param(
            ParamSpec::query("schema")
                .description("v1 keeps one cohort. Omit it to read every cohort."),
        )
        .param(ParamSpec::query("cohort_id").description(
            "The cohort for a v1 read. Omit it when the run has one cohort or schema is not v1.",
        ))
        .json_response(
            StatusCode::OK,
            "The latest run: a list, or one person's score when `person` is set",
        )
        .error_401(openapi)
        .error_403(openapi)
        .error_404(openapi)
        .error_500(openapi)
        .handler(read_scores)
        .register(Router::new(), openapi)
        .layer(Extension(state.clone()));

    let config = OperationBuilder::get("/v1/scoring/config")
        .operation_id("insight_v3_core.scoring.config")
        .summary("Read the latest scoring config, or the built-in default when none is saved")
        .anonymous()
        .exposed()
        .json_response(StatusCode::OK, "The config and its version")
        .error_401(openapi)
        .error_403(openapi)
        .error_500(openapi)
        .handler(read_config)
        .register(Router::new(), openapi)
        .layer(Extension(state.clone()));

    let save = OperationBuilder::put("/v1/scoring/config")
        .operation_id("insight_v3_core.scoring.config.put")
        .summary("Save a new scoring config version. Older versions stay as they were")
        .anonymous()
        .exposed()
        .json_request::<ScoringConfig>(openapi, "The scoring config")
        .json_response(StatusCode::OK, "The new version number")
        .error_400(openapi)
        .error_401(openapi)
        .error_403(openapi)
        .error_500(openapi)
        .handler(save_config)
        .register(Router::new(), openapi)
        .layer(Extension(state.clone()));

    let run = OperationBuilder::post("/v1/scoring/runs")
        .operation_id("insight_v3_core.scoring.runs")
        .summary("Calculate a new scoring run for a window. Earlier runs stay as they were")
        .anonymous()
        .exposed()
        .json_request::<RecalculateRequest>(openapi, "The window and an optional config version")
        .json_response(
            StatusCode::OK,
            "The new run id and how many people were scored",
        )
        .error_400(openapi)
        .error_401(openapi)
        .error_403(openapi)
        .error_404(openapi)
        .error_429(openapi)
        .error_500(openapi)
        .handler(recalculate)
        .register(Router::new(), openapi)
        .layer(Extension(state.clone()));

    router.merge(read).merge(config).merge(save).merge(run)
}

async fn read_config(
    Extension(state): Extension<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, CanonicalError> {
    let _caller = caller(&state, &headers).await?;
    let stored = state
        .scoring()
        .latest_config()
        .await
        .map_err(|error| store_error(&error))?;
    let (version, document, saved) = match stored {
        Some(config) => (Some(config.version), config.document, true),
        None => (
            None,
            serde_json::to_value(default_config()).unwrap_or(Value::Null),
            false,
        ),
    };
    Ok(Json(json!({
        "version": version,
        "saved": saved,
        "config": document,
    }))
    .into_response())
}

async fn save_config(
    Extension(state): Extension<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<SaveQuery>,
    Json(config): Json<ScoringConfig>,
) -> Result<Response, CanonicalError> {
    let caller = admin(&state, &headers).await?;
    let version = store_config(&state, &caller, config, query.expected_version).await?;
    Ok(Json(json!({ "version": version })).into_response())
}

pub(crate) async fn store_plan(
    state: &AppState,
    caller: &Caller,
    mut document: Value,
    expected_version: Option<u64>,
) -> Result<(u64, crate::domain::scoring::plan::ScoringPlan), CanonicalError> {
    let mut plan = crate::domain::scoring::plan::ScoringPlan::parse(document.clone())
        .map_err(|error| config_error(&error))?;
    if let Some(previous) = state
        .scoring()
        .latest_any()
        .await
        .map_err(|error| store_error(&error))?
        && crate::domain::scoring::plan::is_v2_document(&previous.document)
    {
        let previous = crate::domain::scoring::plan::ScoringPlan::parse(previous.document)
            .map_err(|error| config_error(&error))?;
        crate::domain::scoring::plan::carry_forward(&previous, &mut plan)
            .map_err(|error| config_error(&error))?;
    }
    write_saved_plan(&mut document, &plan);
    for cohort in &plan.cohorts {
        require_shared_factors(state, caller, &cohort.formula).await?;
    }
    let version = state
        .scoring()
        .insert_config(&document, &caller.person.to_string(), expected_version)
        .await
        .map_err(|error| store_error(&error))?;
    Ok((version, plan))
}

pub(crate) async fn store_config(
    state: &AppState,
    caller: &Caller,
    config: ScoringConfig,
    expected_version: Option<u64>,
) -> Result<u64, CanonicalError> {
    let mut config = ScoringConfig::parse(serde_json::to_value(&config).unwrap_or(Value::Null))
        .map_err(|error| config_error(&error))?;
    if config.scoring_version.is_none() {
        let latest = state
            .scoring()
            .latest_config()
            .await
            .map_err(|error| store_error(&error))?;
        let kept = latest
            .as_ref()
            .and_then(|stored| stored.document.get("scoring_version"))
            .and_then(Value::as_str)
            .unwrap_or(UNLABELLED_SCORING_VERSION);
        config.scoring_version = Some(kept.to_owned());
    }
    if let Some((_version, plan)) = active_v2_plan(state).await?
        && !plan.safe_v1_projection()
    {
        return Err(ScoringApiError::invalid_field(
            "config",
            "a v1 config cannot replace a cohort plan".to_owned(),
        ));
    }
    require_shared_factors(state, caller, &config).await?;
    let document = serde_json::to_value(&config).map_err(|error| {
        tracing::error!(%error, "a scoring config could not be encoded");
        ScoringApiError::internal()
    })?;
    let by = caller.person.to_string();
    let version = state
        .scoring()
        .insert_config(&document, &by, expected_version)
        .await
        .map_err(|error| store_error(&error))?;
    state
        .scoring()
        .activate(version, &by)
        .await
        .map_err(|error| store_error(&error))?;
    Ok(version)
}

async fn require_shared_factors(
    state: &AppState,
    caller: &Caller,
    config: &ScoringConfig,
) -> Result<(), CanonicalError> {
    let (_, personal) = referenced_metrics(config);
    let ids = personal
        .iter()
        .map(|id| {
            DefinitionId::parse(id).map_err(|_| {
                ScoringApiError::invalid_field(
                    "config",
                    format!("personal metric `{id}` is not an id"),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    state
        .personal_metrics(*caller)
        .scoring_metrics(&ids)
        .await
        .map(|_| ())
        .map_err(|error| share_error(&error))
}

async fn recalculate(
    Extension(state): Extension<Arc<AppState>>,
    headers: HeaderMap,
    Json(request): Json<RecalculateRequest>,
) -> Result<Response, CanonicalError> {
    let caller = admin(&state, &headers).await?;
    let body = run_calculation(&state, caller, request).await?;
    Ok(Json(body).into_response())
}

pub(crate) async fn run_calculation(
    state: &AppState,
    caller: Caller,
    request: RecalculateRequest,
) -> Result<Value, CanonicalError> {
    let by = caller.person.to_string();
    run_calculation_by(state, caller, &by, request).await
}

pub(crate) async fn run_calculation_by(
    state: &AppState,
    caller: Caller,
    by: &str,
    request: RecalculateRequest,
) -> Result<Value, CanonicalError> {
    check_run_windows(&request)?;
    let chosen = match published_cohort_run(state, &caller, by, &request).await? {
        Publish::Answered(body) => return Ok(body),
        Publish::V1DryRun { version } => version,
    };
    check_window(&request.from, &request.to).map_err(field("from"))?;
    let compare = match (&request.compare_from, &request.compare_to) {
        (None, None) => None,
        (Some(from), Some(to)) => {
            check_window(from, to).map_err(field("compare_from"))?;
            Some((from.clone(), to.clone()))
        }
        _ => {
            return Err(ScoringApiError::invalid_field(
                "compare_from",
                "compare_from and compare_to are set together".to_owned(),
            ));
        }
    };
    if let Some((from, to)) = &compare
        && window_days(&request.from, &request.to) != window_days(from, to)
    {
        return Err(ScoringApiError::invalid_field(
            "compare_from",
            "the comparison window has the same length as the scored window".to_owned(),
        ));
    }
    // INVARIANT: the permit lives until the run answers; it is what caps
    // concurrent scoring runs at MAX_CONCURRENT_RUNS.
    let _permit = Arc::clone(state.scoring_slots())
        .try_acquire_owned()
        .map_err(|_| {
            ScoringApiError::resource_exhausted(
                "a scoring run is in progress; try again when it ends",
            )
            .with_quota_violation("scoring runs", "concurrency limit reached")
            .create()
        })?;
    let (version, config) = load_config(state, chosen).await?;
    let (config, relabelled) = relabel(config, request.scoring_version.as_deref())?;
    let (now, prior) = readings(
        state,
        &caller,
        &config,
        &request.from,
        &request.to,
        compare.as_ref(),
    )
    .await?;
    let report = score(&config, &now, &prior);
    let roster_size = now.len();
    if report.scored == 0 {
        let reason = empty_reason(&config, &now);
        if request.dry_run {
            return Ok(json!({
                "dry_run": true,
                "published": false,
                "config_version": version,
                "scoring_version": config.label(),
                "roster_size": roster_size,
                "scored": 0,
                "reason": reason,
            }));
        }
        return Err(ScoringApiError::invalid_field("config", reason));
    }
    if request.dry_run {
        return Ok(dry_summary(&report, version, roster_size));
    }
    let version = if relabelled {
        Some(store_config(state, &caller, config, Some(version.unwrap_or(0))).await?)
    } else {
        version
    };
    let scored = report.scored;
    let id = Uuid::now_v7().to_string();
    let document = json!({
        "run_id": &id,
        "from": request.from,
        "to": request.to,
        "compare_from": compare.as_ref().map(|window| &window.0),
        "compare_to": compare.as_ref().map(|window| &window.1),
        "config_version": version,
        "roster_size": roster_size,
        "report": report,
    });
    state
        .scoring()
        .insert_run(&id, &document, by)
        .await
        .map_err(|error| store_error(&error))?;
    Ok(json!({
        "run_id": id,
        "config_version": version,
        "scoring_version": report.scoring_version,
        "roster_size": roster_size,
        "scored": scored,
    }))
}

fn relabel(
    config: ScoringConfig,
    requested: Option<&str>,
) -> Result<(ScoringConfig, bool), CanonicalError> {
    let Some(requested) = requested else {
        return Ok((config, false));
    };
    let mut wanted = config.clone();
    wanted.scoring_version = Some(requested.to_owned());
    let wanted = ScoringConfig::parse(serde_json::to_value(&wanted).unwrap_or(Value::Null))
        .map_err(|error| ScoringApiError::invalid_field("scoring_version", error.to_string()))?;
    let changed = wanted.label() != config.label();
    Ok((wanted, changed))
}

fn dry_summary(report: &Report, version: Option<u64>, roster_size: usize) -> Value {
    let mut counts = std::collections::BTreeMap::<String, u32>::new();
    for person in &report.people {
        let Some(id) = person.band_id.as_deref() else {
            continue;
        };
        *counts.entry(id.to_owned()).or_default() += 1;
    }
    json!({
        "dry_run": true,
        "published": false,
        "config_version": version,
        "scoring_version": report.scoring_version,
        "roster_size": roster_size,
        "scored": report.scored,
        "median": report.median,
        "bands": counts.into_iter().map(|(id, count)| json!({
            "id": id,
            "count": count,
        })).collect::<Vec<_>>(),
    })
}

fn check_run_windows(request: &RecalculateRequest) -> Result<(), CanonicalError> {
    check_window(&request.from, &request.to).map_err(field("from"))?;
    if let (Some(from), Some(to)) = (&request.compare_from, &request.compare_to) {
        check_window(from, to).map_err(field("compare_from"))?;
        if window_days(&request.from, &request.to) != window_days(from, to) {
            return Err(ScoringApiError::invalid_field(
                "compare_from",
                "the comparison window has the same length as the scored window".to_owned(),
            ));
        }
        return Ok(());
    }
    if request.compare_from.is_some() || request.compare_to.is_some() {
        return Err(ScoringApiError::invalid_field(
            "compare_from",
            "compare_from and compare_to are set together".to_owned(),
        ));
    }
    Ok(())
}

fn window_days(from: &str, to: &str) -> Option<i64> {
    Some(days(canonical_date(from)?, canonical_date(to)?))
}

async fn read_scores(
    Extension(state): Extension<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<PersonQuery>,
) -> Result<Response, CanonicalError> {
    let _caller = caller(&state, &headers).await?;
    if query.schema.as_deref() == Some("v1")
        && let Some(plan) = active_v2_plan(&state).await?.map(|(_version, plan)| plan)
        && crate::domain::scoring::plan::v1_list_needs_cohort(
            query.schema.as_deref(),
            query.cohort_id.as_deref(),
            &plan,
        )
    {
        return Err(cohort_selection_required());
    }
    let stored = state
        .scoring()
        .latest_run()
        .await
        .map_err(|error| store_error(&error))?
        .ok_or_else(|| {
            ScoringApiError::missing("scoring", "no scoring run is published".to_owned())
        })?;
    let document: Value = stored.document;
    if super::scoring_cohorts::is_cohort_document(&document) {
        return read_cohort_run(&state, &headers, &query, &document).await;
    }
    let mut report: Report =
        serde_json::from_value(document["report"].clone()).map_err(|error| {
            tracing::error!(%error, "a stored scoring run could not be read");
            ScoringApiError::internal()
        })?;
    if let Some(config) = run_config(&state, &document).await {
        fill_sources(&mut report, &config);
    }
    let visible = visible_ids(&state, &headers, &report).await?;
    let shown: HashSet<String> = report
        .people
        .iter()
        .filter(|person| person_visible(&person.id, &visible))
        .map(|person| person.id.clone())
        .collect();
    let report = view_for(&report, &shown);
    if let Some(person) = query.person.as_deref() {
        let person = PersonId::parse(person).ok_or_else(|| {
            ScoringApiError::invalid_field("person", "person is a person id".to_owned())
        })?;
        let in_run = report
            .people
            .iter()
            .any(|item| item.id == person.to_string());
        if !in_run {
            let bearer = Bearer::forwarded(&headers)?;
            let allowed = state
                .identity()
                .visible(&bearer, &[person])
                .await
                .map_err(|error| identity_error(&error))?;
            if !allowed.contains(&person) {
                return Err(ScoringApiError::forbidden(
                    "the caller cannot see this person",
                ));
            }
            return Err(ScoringApiError::missing(
                "person",
                "this person is not in the run".to_owned(),
            ));
        }
        if !visible.contains(&person) {
            return Err(ScoringApiError::forbidden(
                "the caller cannot see this person",
            ));
        }
        let found = report
            .people
            .iter()
            .find(|item| item.id == person.to_string())
            .ok_or_else(|| {
                ScoringApiError::missing("person", "this person is not in the run".to_owned())
            })?;
        return Ok(Json(detail_json(&document, &report, found, &visible)).into_response());
    }
    let titles = job_titles(&state).await;
    Ok(Json(list_json(&document, &report, &visible, &titles)).into_response())
}

async fn published_cohort_run(
    state: &AppState,
    caller: &Caller,
    by: &str,
    request: &RecalculateRequest,
) -> Result<Publish, CanonicalError> {
    match plan_for_publish(state, request).await? {
        PublishPlan::NoActivePlan => Ok(Publish::Answered(json!({
            "published": false,
            "skipped": true,
            "reason": "no_active_plan",
            "scored": 0,
            "dry_run": request.dry_run,
        }))),
        PublishPlan::Ready {
            version,
            plan,
            v2,
            relabel,
        } => {
            if request.dry_run && !v2 {
                return Ok(Publish::V1DryRun { version });
            }
            super::scoring_cohorts::ensure_baseline(state, caller, by, version, &plan, request)
                .await?;
            let scored = super::scoring_cohorts::score_cohort_run(
                state,
                caller,
                &plan,
                request,
                "published",
            )
            .await?;
            let version = match relabel {
                Some(config) => Some(store_relabel(state, caller, *config, version).await?),
                None => version,
            };
            let mut body = scored.store(state, by, version).await?;
            if request.dry_run {
                body["dry_run"] = json!(true);
                body["published"] = json!(false);
            }
            Ok(Publish::Answered(body))
        }
    }
}

enum Publish {
    Answered(Value),
    V1DryRun { version: Option<u64> },
}

enum PublishPlan {
    Ready {
        version: Option<u64>,
        plan: Box<crate::domain::scoring::plan::ScoringPlan>,
        v2: bool,
        relabel: Option<Box<ScoringConfig>>,
    },
    NoActivePlan,
}

async fn plan_for_publish(
    state: &AppState,
    request: &RecalculateRequest,
) -> Result<PublishPlan, CanonicalError> {
    let stored = match request.config_version {
        Some(version) => Some(
            state
                .scoring()
                .config(version)
                .await
                .map_err(|error| store_error(&error))?
                .ok_or_else(|| {
                    ScoringApiError::missing(
                        "config",
                        "that scoring config version was not found".to_owned(),
                    )
                })?,
        ),
        None => match choose_saved_plan(state).await? {
            SavedChoice::Inactive => return Ok(PublishPlan::NoActivePlan),
            SavedChoice::Missing => None,
            SavedChoice::Config(config) => Some(config),
        },
    };
    let Some(stored) = stored else {
        return v1_ready(state, default_config(), None, request).await;
    };
    if crate::domain::scoring::plan::is_v2_document(&stored.document) {
        let plan = crate::domain::scoring::plan::ScoringPlan::parse(stored.document)
            .map_err(|error| config_error(&error))?;
        return Ok(PublishPlan::Ready {
            version: Some(stored.version),
            plan: Box::new(plan),
            v2: true,
            relabel: None,
        });
    }
    let config = ScoringConfig::parse(stored.document).map_err(|error| config_error(&error))?;
    v1_ready(state, config, Some(stored.version), request).await
}

async fn v1_ready(
    state: &AppState,
    config: ScoringConfig,
    version: Option<u64>,
    request: &RecalculateRequest,
) -> Result<PublishPlan, CanonicalError> {
    let (config, relabelled) = relabel(config, request.scoring_version.as_deref())?;
    let relabel = (relabelled && !request.dry_run).then(|| Box::new(config.clone()));
    if relabel.is_some() {
        require_chosen(state, version).await?;
    }
    let label = config.label().to_owned();
    Ok(PublishPlan::Ready {
        version,
        plan: Box::new(with_label(
            crate::domain::scoring::plan::from_v1(config),
            &label,
        )),
        v2: false,
        relabel,
    })
}

async fn require_chosen(state: &AppState, version: Option<u64>) -> Result<(), CanonicalError> {
    let chosen = match choose_saved_plan(state).await? {
        SavedChoice::Config(config) => Some(config.version),
        SavedChoice::Missing => None,
        SavedChoice::Inactive => return Err(store_error(&StoreError::Conflict)),
    };
    if chosen == version {
        Ok(())
    } else {
        Err(store_error(&StoreError::Conflict))
    }
}

async fn store_relabel(
    state: &AppState,
    caller: &Caller,
    config: ScoringConfig,
    version: Option<u64>,
) -> Result<u64, CanonicalError> {
    require_chosen(state, version).await?;
    let latest = state
        .scoring()
        .latest_any()
        .await
        .map_err(|error| store_error(&error))?
        .map_or(0, |stored| stored.version);
    store_config(state, caller, config, Some(latest)).await
}

enum SavedChoice {
    Missing,
    Inactive,
    Config(crate::store::scoring::StoredConfig),
}

async fn choose_saved_plan(state: &AppState) -> Result<SavedChoice, CanonicalError> {
    let scoring = state.scoring();
    if let Some(version) = scoring
        .active_version()
        .await
        .map_err(|error| store_error(&error))?
    {
        let stored = scoring
            .config(version)
            .await
            .map_err(|error| store_error(&error))?;
        return Ok(stored.map_or(SavedChoice::Inactive, SavedChoice::Config));
    }
    if let Some(config) = scoring
        .latest_config()
        .await
        .map_err(|error| store_error(&error))?
    {
        return Ok(SavedChoice::Config(config));
    }
    let any = scoring
        .latest_any()
        .await
        .map_err(|error| store_error(&error))?;
    Ok(if any.is_some() {
        SavedChoice::Inactive
    } else {
        SavedChoice::Missing
    })
}

fn write_saved_plan(document: &mut Value, plan: &crate::domain::scoring::plan::ScoringPlan) {
    let Some(object) = document.as_object_mut() else {
        return;
    };
    object.insert("schema_version".to_owned(), Value::from(2));
    object.insert(
        "scoring_compat_id".to_owned(),
        Value::String(plan.scoring_compat_id.clone()),
    );
    object.insert(
        "retired_cohort_ids".to_owned(),
        serde_json::to_value(&plan.retired_cohort_ids).unwrap_or(Value::Null),
    );
    let Some(cohorts) = object.get_mut("cohorts").and_then(Value::as_array_mut) else {
        return;
    };
    for cohort in cohorts {
        let Some(id) = cohort.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(found) = plan.cohorts.iter().find(|item| item.id == id) else {
            continue;
        };
        cohort["formula_revision"] = Value::from(found.formula_revision);
    }
}

fn with_label(
    mut plan: crate::domain::scoring::plan::ScoringPlan,
    label: &str,
) -> crate::domain::scoring::plan::ScoringPlan {
    for cohort in &mut plan.cohorts {
        cohort.formula.scoring_version = Some(label.to_owned());
    }
    plan
}

async fn active_v2_plan(
    state: &AppState,
) -> Result<Option<(u64, crate::domain::scoring::plan::ScoringPlan)>, CanonicalError> {
    let Some(version) = state
        .scoring()
        .active_version()
        .await
        .map_err(|error| store_error(&error))?
    else {
        return Ok(None);
    };
    let Some(stored) = state
        .scoring()
        .config(version)
        .await
        .map_err(|error| store_error(&error))?
    else {
        return Ok(None);
    };
    if !crate::domain::scoring::plan::is_v2_document(&stored.document) {
        return Ok(None);
    }
    let plan = crate::domain::scoring::plan::ScoringPlan::parse(stored.document)
        .map_err(|error| ScoringApiError::invalid_field("config", error.to_string()))?;
    Ok(Some((version, plan)))
}

async fn read_cohort_run(
    state: &AppState,
    headers: &HeaderMap,
    query: &PersonQuery,
    document: &Value,
) -> Result<Response, CanonicalError> {
    if query.schema.as_deref() == Some("v1") {
        let cohort_id = match query.cohort_id.as_deref() {
            Some(cohort_id) => cohort_id,
            None => sole_cohort(document).ok_or_else(cohort_selection_required)?,
        };
        return v1_cohort_list(state, headers, document, cohort_id, query.person.as_deref()).await;
    }
    let mut ids = Vec::new();
    if let Some(members) = document["members"].as_array() {
        for member in members {
            if let Some(id) = member["person_id"].as_str() {
                ids.push(id.to_owned());
            }
        }
    }
    let visible = visible_people(state, headers, &ids).await?;
    if let Some(person) = query.person.as_deref() {
        let in_run = document["members"]
            .as_array()
            .is_some_and(|members| members.iter().any(|member| member["person_id"] == person));
        guard_person(state, headers, person, &visible, in_run).await?;
        let Some(detail) = super::scoring_cohorts::cohort_detail(document, person, &visible) else {
            return Err(ScoringApiError::missing(
                "person",
                "this person is not in the run".to_owned(),
            ));
        };
        return Ok(Json(detail).into_response());
    }
    Ok(Json(super::scoring_cohorts::cohort_list(document, &visible)).into_response())
}

fn sole_cohort(document: &Value) -> Option<&str> {
    match document["cohorts"].as_array()?.as_slice() {
        [only] => only["id"].as_str(),
        _ => None,
    }
}

fn cohort_selection_required() -> CanonicalError {
    ScoringApiError::failed_precondition()
        .with_precondition_violation(
            "cohort_id",
            "Choose one scoring cohort.".to_owned(),
            "cohort_selection_required",
        )
        .with_override(Http::status_code(StatusCode::CONFLICT.as_u16()))
        .create()
}

async fn v1_cohort_list(
    state: &AppState,
    headers: &HeaderMap,
    document: &Value,
    cohort_id: &str,
    person: Option<&str>,
) -> Result<Response, CanonicalError> {
    let report = document["cohorts"]
        .as_array()
        .and_then(|cohorts| cohorts.iter().find(|cohort| cohort["id"] == cohort_id))
        .and_then(|cohort| cohort.get("report"))
        .cloned()
        .and_then(|value| serde_json::from_value::<Report>(value).ok())
        .ok_or_else(|| {
            ScoringApiError::missing("cohort_id", "that scoring cohort was not found".to_owned())
        })?;
    let visible = visible_ids(state, headers, &report).await?;
    let shown: HashSet<String> = report
        .people
        .iter()
        .filter(|item| person_visible(&item.id, &visible))
        .map(|item| item.id.clone())
        .collect();
    let mut report = view_for(&report, &shown);
    report.show_ranks = report.show_ranks
        && document["show_ranks"].as_bool().unwrap_or(true)
        && u64::from(report.scored) >= document["min_visible_stats"].as_u64().unwrap_or(0);
    if let Some(person) = person {
        let in_run = report.people.iter().any(|item| item.id == person);
        guard_person(state, headers, person, &visible, in_run).await?;
        let found = report
            .people
            .iter()
            .find(|item| item.id == person)
            .ok_or_else(|| {
                ScoringApiError::missing("person", "this person is not in the run".to_owned())
            })?;
        return Ok(Json(detail_json(document, &report, found, &visible)).into_response());
    }
    let titles = job_titles(state).await;
    Ok(Json(list_json(document, &report, &visible, &titles)).into_response())
}

async fn visible_people(
    state: &AppState,
    headers: &HeaderMap,
    ids: &[String],
) -> Result<HashSet<PersonId>, CanonicalError> {
    let mut parsed = Vec::new();
    for id in ids {
        if let Some(person) = PersonId::parse(id) {
            parsed.push(person);
        }
    }
    parsed.sort_unstable();
    parsed.dedup();
    let bearer = Bearer::forwarded(headers)?;
    state
        .identity()
        .visible(&bearer, &parsed)
        .await
        .map_err(|error| identity_error(&error))
}

async fn run_config(state: &AppState, document: &Value) -> Option<ScoringConfig> {
    let Some(version) = document["config_version"].as_u64() else {
        let label = document["report"]["scoring_version"]
            .as_str()
            .unwrap_or(UNLABELLED_SCORING_VERSION);
        return (label == DEFAULT_SCORING_VERSION).then(default_config);
    };
    match state.scoring().config(version).await {
        Ok(Some(stored)) => ScoringConfig::parse(stored.document).ok(),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%error, version, "the config of a scoring run could not be read");
            None
        }
    }
}

async fn load_config(
    state: &AppState,
    version: Option<u64>,
) -> Result<(Option<u64>, ScoringConfig), CanonicalError> {
    let stored = match version {
        Some(version) => state
            .scoring()
            .config(version)
            .await
            .map_err(|error| store_error(&error))?,
        None => state
            .scoring()
            .latest_config()
            .await
            .map_err(|error| store_error(&error))?,
    };
    let Some(stored) = stored else {
        if version.is_some() {
            return Err(ScoringApiError::missing(
                "config",
                "that scoring config version was not found".to_owned(),
            ));
        }
        return Ok((None, default_config()));
    };
    let config = ScoringConfig::parse(stored.document).map_err(|error| config_error(&error))?;
    Ok((Some(stored.version), config))
}

pub(crate) async fn readings(
    state: &AppState,
    caller: &Caller,
    config: &ScoringConfig,
    from: &str,
    to: &str,
    compare: Option<&(String, String)>,
) -> Result<
    (
        Vec<crate::domain::scoring::InputPerson>,
        Vec<crate::domain::scoring::InputPerson>,
    ),
    CanonicalError,
> {
    if let Some(PresetReadings { now, prior }) = state.preset_scores() {
        return Ok((now, prior));
    }
    let bearer = service_bearer(state).await?;
    let roster = state
        .identity()
        .tenant_people(&bearer)
        .await
        .map_err(|error| identity_error(&error))?;
    let people: Vec<RosterPerson> = roster
        .iter()
        .map(|member| RosterPerson {
            id: member.person.to_string(),
            name: member.name.clone(),
        })
        .collect();
    let ids: Vec<PersonId> = roster.iter().map(|member| member.person).collect();
    let now = read_window(
        state,
        caller,
        config,
        WindowRead {
            bearer: &bearer,
            roster: &people,
            ids: &ids,
            from,
            to,
        },
    )
    .await?;
    let prior = match compare {
        Some((from, to)) => {
            read_window(
                state,
                caller,
                config,
                WindowRead {
                    bearer: &bearer,
                    roster: &people,
                    ids: &ids,
                    from,
                    to,
                },
            )
            .await?
        }
        None => Vec::new(),
    };
    Ok((now, prior))
}

struct WindowRead<'a> {
    bearer: &'a Bearer,
    roster: &'a [RosterPerson],
    ids: &'a [PersonId],
    from: &'a str,
    to: &'a str,
}

async fn read_window(
    state: &AppState,
    caller: &Caller,
    config: &ScoringConfig,
    window: WindowRead<'_>,
) -> Result<Vec<crate::domain::scoring::InputPerson>, CanonicalError> {
    let (builtin, personal) = referenced_metrics(config);
    let mut values = read_builtin(
        state,
        window.bearer,
        &builtin,
        &scored_builtin_keys(config),
        window.ids,
        window.from,
        window.to,
    )
    .await?;
    values
        .extend(read_personal(state, caller, &personal, window.ids, window.from, window.to).await?);
    Ok(assemble(config, window.roster, &values))
}

fn scored_builtin_keys(config: &ScoringConfig) -> HashSet<String> {
    config
        .pillars
        .iter()
        .flat_map(|pillar| &pillar.factors)
        .filter_map(|factor| match &factor.source {
            FactorSource::Builtin { metric_key } => Some(metric_key.clone()),
            FactorSource::Personal { .. } => None,
        })
        .collect()
}

async fn read_builtin(
    state: &AppState,
    bearer: &Bearer,
    keys: &[String],
    scored: &HashSet<String>,
    people: &[PersonId],
    from: &str,
    to: &str,
) -> Result<Vec<RawValue>, CanonicalError> {
    if keys.is_empty() || people.is_empty() {
        return Ok(Vec::new());
    }
    let base = state.analytics_url();
    if base.is_empty() {
        tracing::error!("analytics_url is empty, so a built-in factor cannot be read");
        return Err(CanonicalError::internal(
            "analytics_url is empty, so a built-in factor cannot be read",
        )
        .create());
    }
    let http = match insight_http_client::client_builder() {
        Ok(builder) => builder
            .timeout(ANALYTICS_TIMEOUT)
            .build()
            .map_err(|error| {
                tracing::error!(%error, "the analytics client could not be built");
                ScoringApiError::internal()
            })?,
        Err(error) => {
            tracing::error!(%error, "the analytics client could not be built");
            return Err(ScoringApiError::internal());
        }
    };
    let mut values = Vec::new();
    let inclusive_to = inclusive_end(to)?;
    for body in factor_requests(keys, people, from, &inclusive_to) {
        let response = http
            .post(format!("{base}/v1/metric-results"))
            .header(axum::http::header::AUTHORIZATION, bearer.header_value())
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                tracing::error!(%error, "the analytics factor read did not connect");
                ScoringApiError::internal()
            })?;
        if !response.status().is_success() {
            let status = response.status();
            if status.is_client_error() {
                let body = response.text().await.unwrap_or_default();
                let detail = analytics_detail(status.as_u16(), &body);
                tracing::error!(status = %status, detail, "analytics refused the factor read");
                return Err(ScoringApiError::invalid_field("config", detail));
            }
            tracing::error!(status = %status, "analytics refused the factor read");
            return Err(ScoringApiError::internal());
        }
        let answer: Value = response.json().await.map_err(|error| {
            tracing::error!(%error, "the analytics factor read was not json");
            ScoringApiError::internal()
        })?;
        let rows = builtin_rows(&answer, scored).map_err(|failure| {
            tracing::error!(
                metric_key = failure.metric_key,
                code = failure.code,
                message = failure.message,
                "analytics could not compute a built-in factor"
            );
            CanonicalError::internal(format!(
                "analytics could not compute the built-in factor `{}`, so the run was not stored",
                failure.metric_key
            ))
            .create()
        })?;
        values.extend(rows);
    }
    Ok(values)
}

fn factor_requests(keys: &[String], people: &[PersonId], from: &str, to: &str) -> Vec<Value> {
    let mut bodies = Vec::new();
    for batch in people.chunks(PEOPLE_BATCH) {
        let ids: Vec<String> = batch.iter().map(ToString::to_string).collect();
        for metrics in keys.chunks(METRICS_BATCH) {
            bodies.push(json!({
                "entity": { "type": "person", "ids": ids },
                "period": { "from": from, "to": to },
                "metrics": metrics.iter().map(|key| json!({
                    "metric_key": key,
                    "views": [{ "view": "period" }],
                })).collect::<Vec<_>>(),
            }));
        }
    }
    bodies
}

#[derive(Debug)]
struct ViewFailure {
    metric_key: String,
    code: String,
    message: String,
}

fn builtin_rows(answer: &Value, scored: &HashSet<String>) -> Result<Vec<RawValue>, ViewFailure> {
    let mut values = Vec::new();
    let Some(metrics) = answer.get("metrics").and_then(Value::as_array) else {
        return Ok(values);
    };
    for metric in metrics {
        let Some(key) = metric.get("metric_key").and_then(Value::as_str) else {
            continue;
        };
        let Some(views) = metric.get("views").and_then(Value::as_array) else {
            continue;
        };
        for view in views {
            let kind = view.get("view").and_then(Value::as_str);
            if kind == Some("error") {
                let text = |field: &str| {
                    view.get(field)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                let failure = ViewFailure {
                    metric_key: key.to_owned(),
                    code: text("code"),
                    message: text("message"),
                };
                if scored.contains(key) {
                    return Err(failure);
                }
                tracing::warn!(
                    metric_key = failure.metric_key,
                    code = failure.code,
                    message = failure.message,
                    "analytics could not compute a context metric, so it stays empty"
                );
                continue;
            }
            if kind != Some("period") {
                continue;
            }
            let Some(rows) = view.get("values").and_then(Value::as_array) else {
                continue;
            };
            for row in rows {
                let Some(person) = row
                    .get("entity_id")
                    .and_then(Value::as_str)
                    .and_then(PersonId::parse)
                else {
                    continue;
                };
                let Some(value) = finite_number(row.get("value")) else {
                    continue;
                };
                values.push(RawValue {
                    person: person.to_string(),
                    key: format!("builtin:{key}"),
                    value,
                });
            }
        }
    }
    Ok(values)
}

async fn read_personal(
    state: &AppState,
    caller: &Caller,
    ids: &[String],
    people: &[PersonId],
    from: &str,
    to: &str,
) -> Result<Vec<RawValue>, CanonicalError> {
    if ids.is_empty() || people.is_empty() {
        return Ok(Vec::new());
    }
    let parsed: Vec<DefinitionId> = ids
        .iter()
        .map(|id| {
            DefinitionId::parse(id).map_err(|_| {
                ScoringApiError::invalid_field(
                    "config",
                    format!("personal metric `{id}` is not an id"),
                )
            })
        })
        .collect::<Result<_, _>>()?;
    let window = score_window(from, to)?;
    let personal = state.personal_metrics(*caller);
    let metrics = personal
        .scoring_metrics(&parsed)
        .await
        .map_err(|error| share_error(&error))?;
    let asked = Asked {
        persons: people.to_vec(),
        teams: Vec::<Team>::new(),
        window,
    };
    let mut values = Vec::new();
    for metric in &metrics {
        let read = personal
            .values(metric, &asked)
            .await
            .map_err(|error| personal_error(&error))?;
        for (person, number) in read.persons {
            let Some(number) = number.as_ref().and_then(number_f64) else {
                continue;
            };
            values.push(RawValue {
                person: person.to_string(),
                key: format!("personal:{}", metric.id),
                value: number,
            });
        }
    }
    Ok(values)
}

fn score_window(from: &str, to: &str) -> Result<Window, CanonicalError> {
    let spec = format!("{from}/{to}");
    let requested = WindowRequest::parse(Some(&spec), Some(false))
        .map_err(|error| ScoringApiError::invalid_field("from", error.to_string()))?;
    requested
        .resolve(chrono::Utc::now())
        .map_err(|error| ScoringApiError::invalid_field("from", error.to_string()))
}

fn number_f64(number: &serde_json::Number) -> Option<f64> {
    if let Some(value) = number.as_f64().filter(|value| value.is_finite()) {
        return Some(value);
    }
    number.as_i64().map(|value| {
        #[expect(clippy::cast_precision_loss)]
        {
            value as f64
        }
    })
}

fn check_window(from: &str, to: &str) -> Result<(), String> {
    let from = canonical_date(from).ok_or_else(|| "from is a date, YYYY-MM-DD".to_owned())?;
    let to = canonical_date(to).ok_or_else(|| "to is the day after the last day".to_owned())?;
    if from >= to {
        return Err("from is before to".to_owned());
    }
    if days(from, to) > MAX_WINDOW_DAYS {
        return Err("a window is at most 400 days".to_owned());
    }
    Ok(())
}

fn days(from: NaiveDate, to: NaiveDate) -> i64 {
    (to - from).num_days()
}

/// Analytics treats `period.to` as the last day. Personal metrics treat `to` as the day after it.
fn inclusive_end(exclusive: &str) -> Result<String, CanonicalError> {
    let date = canonical_date(exclusive).ok_or_else(|| {
        ScoringApiError::invalid_field("to", "to is the day after the last day".to_owned())
    })?;
    let last = date.pred_opt().ok_or_else(|| {
        ScoringApiError::invalid_field("to", "to is the day after the last day".to_owned())
    })?;
    Ok(last.format("%Y-%m-%d").to_string())
}

async fn visible_ids(
    state: &AppState,
    headers: &HeaderMap,
    report: &Report,
) -> Result<HashSet<PersonId>, CanonicalError> {
    let mut ids = Vec::new();
    for person in &report.people {
        if let Some(id) = PersonId::parse(&person.id) {
            ids.push(id);
        }
        if let Some(ahead) = &person.ahead
            && let Some(id) = PersonId::parse(&ahead.person_id)
        {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    let bearer = Bearer::forwarded(headers)?;
    state
        .identity()
        .visible(&bearer, &ids)
        .await
        .map_err(|error| identity_error(&error))
}

async fn job_titles(state: &AppState) -> HashMap<String, (Option<String>, Option<String>)> {
    let bearer = match service_bearer(state).await {
        Ok(bearer) => bearer,
        Err(error) => {
            tracing::warn!(%error, "Scoring service token issue failed. The score list omits job titles.");
            return HashMap::new();
        }
    };
    match state.identity().tenant_people(&bearer).await {
        Ok(roster) => roster
            .into_iter()
            .map(|member| {
                (
                    member.person.to_string(),
                    (member.job_title, member.job_title_source),
                )
            })
            .collect(),
        Err(error) => {
            tracing::warn!(%error, "Job title read from identity failed. The score list omits job titles.");
            HashMap::new()
        }
    }
}

fn list_json(
    document: &Value,
    report: &Report,
    visible: &HashSet<PersonId>,
    titles: &HashMap<String, (Option<String>, Option<String>)>,
) -> Value {
    let people: Vec<Value> = report
        .people
        .iter()
        .filter(|person| person_visible(&person.id, visible))
        .map(|person| {
            let title = titles.get(&person.id);
            json!({
                "person_id": person.id,
                "name": person.name,
                "scored": person.scored,
                "score": person.score,
                "band_id": person.band_id,
                "band_label": person.band_label,
                "rank": shown_rank(report, person.rank),
                "delta": person.change.as_ref().map(|change| change.total),
                "job_title": title.and_then(|item| item.0.clone()),
                "job_title_source": title.and_then(|item| item.1.clone()),
                "pillars": person.pillars.iter().map(|pillar| json!({
                    "id": pillar.id,
                    "points": pillar.points,
                    "level": pillar.level,
                    "band_id": pillar.band_id,
                    "band_label": pillar.band_label,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "run_id": document["run_id"].clone(),
        "from": document["from"],
        "to": document["to"],
        "compare_from": document["compare_from"],
        "compare_to": document["compare_to"],
        "scoring_version": report.scoring_version,
        "config_version": document["config_version"].clone(),
        "show_ranks": report.show_ranks,
        "scored": report.scored,
        "median": shown_rank(report, report.median),
        "pillars": report.pillars,
        "people": people,
    })
}

fn detail_json(
    document: &Value,
    report: &Report,
    person: &PersonReport,
    visible: &HashSet<PersonId>,
) -> Value {
    let ahead = person
        .ahead
        .as_ref()
        .filter(|item| item.person_id.is_empty() || person_visible(&item.person_id, visible));
    json!({
        "run_id": document["run_id"].clone(),
        "from": document["from"],
        "to": document["to"],
        "compare_from": document["compare_from"],
        "compare_to": document["compare_to"],
        "scoring_version": report.scoring_version,
        "config_version": document["config_version"].clone(),
        "show_ranks": report.show_ranks,
        "normalization": report.normalization,
        "winsor_low": report.winsor_low,
        "winsor_high": report.winsor_high,
        "scored": report.scored,
        "median": shown_optional(report.show_ranks, serde_json::to_value(report.median).unwrap_or(Value::Null)),
        "bands": report.bands,
        "person": person_body(person, ahead, report.show_ranks),
    })
}

fn person_body(person: &PersonReport, ahead: Option<&Ahead>, show_ranks: bool) -> Value {
    json!({
        "person_id": person.id,
        "name": person.name,
        "scored": person.scored,
        "score": person.score,
        "band_id": person.band_id,
        "band_label": person.band_label,
        "rank": show_ranks.then_some(person.rank).flatten(),
        "pillars": person.pillars.iter().map(|pillar| json!({
            "id": pillar.id,
            "label": pillar.label,
            "weight": pillar.weight,
            "points": pillar.points,
            "level": pillar.level,
            "band_id": pillar.band_id,
            "band_label": pillar.band_label,
            "factors": pillar.factors.iter().map(|factor| json!({
                "id": factor.id,
                "label": factor.label,
                "unit": factor.unit,
                "raw": factor.raw,
                "percentile": factor.percentile,
                "median": show_ranks.then_some(factor.median),
                "weight": factor.weight,
                "direction": factor.direction,
                "source": factor.source,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "change": person.change,
        "ahead": show_ranks.then_some(ahead).flatten(),
        "context": person.context,
    })
}

fn shown_rank<T: serde::Serialize>(report: &Report, value: T) -> Value {
    if report.show_ranks {
        serde_json::to_value(value).unwrap_or(Value::Null)
    } else {
        Value::Null
    }
}

fn shown_optional(show: bool, value: Value) -> Value {
    if show { value } else { Value::Null }
}

async fn guard_person(
    state: &AppState,
    headers: &HeaderMap,
    person: &str,
    visible: &HashSet<PersonId>,
    in_run: bool,
) -> Result<(), CanonicalError> {
    let parsed = PersonId::parse(person).ok_or_else(|| {
        ScoringApiError::invalid_field("person", "person is a person id".to_owned())
    })?;
    if visible.contains(&parsed) {
        return Ok(());
    }
    let bearer = Bearer::forwarded(headers)?;
    let allowed = state
        .identity()
        .visible(&bearer, &[parsed])
        .await
        .map_err(|error| identity_error(&error))?;
    if !allowed.contains(&parsed) {
        return Err(ScoringApiError::forbidden(
            "the caller cannot see this person",
        ));
    }
    if !in_run {
        return Err(ScoringApiError::missing(
            "person",
            "this person is not in the run".to_owned(),
        ));
    }
    Ok(())
}

fn finite_number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    if let Some(number) = value.as_f64().filter(|number| number.is_finite()) {
        return Some(number);
    }
    if let Some(text) = value.as_str() {
        return text.parse::<f64>().ok().filter(|number| number.is_finite());
    }
    value.as_i64().map(|number| {
        #[expect(clippy::cast_precision_loss)]
        {
            number as f64
        }
    })
}

fn analytics_detail(status: u16, body: &str) -> String {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| value.get("detail").and_then(Value::as_str))
                .map(|text| text.chars().take(180).collect::<String>())
        })
        .unwrap_or_default();
    if message.is_empty() {
        format!("analytics refused a built-in factor ({status})")
    } else {
        format!("analytics refused a built-in factor ({status}): {message}")
    }
}

pub(crate) async fn service_bearer(state: &AppState) -> Result<Bearer, CanonicalError> {
    let Some(service) = state.scoring_service() else {
        tracing::error!("scoring has no service credential, so it cannot read the tenant");
        return Err(CanonicalError::internal(
            "scoring has no service credential, so it cannot read the tenant",
        )
        .create());
    };
    service.bearer().await.map_err(|error| {
        tracing::error!(%error, "the scoring service token was not issued");
        ScoringApiError::internal()
    })
}

async fn caller(state: &AppState, headers: &HeaderMap) -> Result<Caller, CanonicalError> {
    super::caller(state, headers, || {
        ScoringApiError::forbidden("the caller could not be identified")
    })
    .await
}

async fn admin(state: &AppState, headers: &HeaderMap) -> Result<Caller, CanonicalError> {
    super::require_admin(state, headers, || {
        ScoringApiError::forbidden("admin role required for this operation")
    })
    .await
}

fn field(name: &'static str) -> impl Fn(String) -> CanonicalError {
    move |detail| ScoringApiError::invalid_field(name, detail)
}

fn config_error(error: &ConfigError) -> CanonicalError {
    ScoringApiError::invalid_field("config", error.to_string())
}

pub(crate) fn store_error(error: &StoreError) -> CanonicalError {
    if matches!(error, StoreError::Conflict) {
        return ScoringApiError::failed_precondition()
            .with_precondition_violation(
                "expected_version",
                "the scoring config version changed".to_owned(),
                "CONFLICT",
            )
            .with_override(Http::status_code(StatusCode::CONFLICT.as_u16()))
            .create();
    }
    tracing::error!(%error, "the scoring store failed");
    ScoringApiError::internal()
}

pub(crate) fn identity_error(error: &IdentityError) -> CanonicalError {
    if error.is_about_the_caller() {
        return ScoringApiError::forbidden("the caller could not be identified");
    }
    if matches!(error, IdentityError::Truncated) {
        return ScoringApiError::invalid_field(
            "roster",
            "the roster is larger than the scoring limit, so the run was not stored".to_owned(),
        );
    }
    tracing::error!(%error, "the identity service refused a scoring read");
    ScoringApiError::internal()
}

fn share_error(error: &ShareError) -> CanonicalError {
    match error {
        ShareError::Missing(_) | ShareError::NotEveryone(_) => {
            ScoringApiError::invalid_field("config", error.to_string())
        }
        ShareError::Store(error) => {
            tracing::error!(%error, "a personal factor grant could not be read");
            ScoringApiError::internal()
        }
    }
}

fn personal_error(error: &CustomError) -> CanonicalError {
    if error.is_about_the_caller() {
        return ScoringApiError::invalid_field("config", error.to_string());
    }
    tracing::error!(%error, "a personal factor could not be read");
    ScoringApiError::internal()
}

trait Internal {
    fn internal() -> CanonicalError;
    fn forbidden(detail: &str) -> CanonicalError;
}

impl Internal for ScoringApiError {
    fn internal() -> CanonicalError {
        CanonicalError::internal("the scoring request could not be completed").create()
    }

    fn forbidden(detail: &str) -> CanonicalError {
        Self::permission_denied().with_reason(detail).create()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use serde_json::Value;
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::{PublishPlan, RecalculateRequest, plan_for_publish, register_routes};
    use crate::api::AppState;
    use crate::chat::ChatClient;
    use crate::domain::query::metric_query::{MetricRunner, People};
    use crate::domain::scoring::{InputPerson, PresetReadings};
    use crate::store::catalog::Catalog;
    use crate::store::definitions::memory::MemoryDefinitions;
    use crate::store::identity::IdentityClient;
    use toolkit::api::OpenApiRegistryImpl;

    const MANAGER: &str = "00000000-0000-4000-8000-000000000001";
    const REPORT: &str = "00000000-0000-4000-8000-000000000002";
    const INDIRECT: &str = "00000000-0000-4000-8000-000000000003";
    const STRANGER: &str = "00000000-0000-4000-8000-000000000004";
    const HIDDEN: &str = "00000000-0000-4000-8000-000000000097";

    fn input(id: &str, value: f64) -> InputPerson {
        let mut factors = BTreeMap::new();
        factors.insert("friction".to_owned(), value);
        InputPerson {
            id: id.to_owned(),
            name: id.to_owned(),
            factors,
            context: BTreeMap::new(),
        }
    }

    fn state() -> AppState {
        let manager = Uuid::parse_str(MANAGER).unwrap_or(Uuid::nil());
        let stranger = Uuid::parse_str(STRANGER).unwrap_or(Uuid::nil());
        let hidden = Uuid::parse_str(HIDDEN).unwrap_or(Uuid::nil());
        AppState::new(
            MetricRunner::new(
                insight_clickhouse::Client::new(insight_clickhouse::Config::new(
                    "http://clickhouse.invalid",
                    "insight",
                )),
                People::new("identity"),
            ),
            Arc::new(MemoryDefinitions::new()),
            ChatClient::keyless(),
            IdentityClient::admin(manager).with_strangers(&[stranger, hidden]),
            crate::api::Datasets::offline("http://offline.invalid"),
            Catalog::fixed(Vec::new()),
        )
        .with_preset_scores(PresetReadings {
            now: vec![
                input(MANAGER, 1.0),
                input(REPORT, 2.0),
                input(INDIRECT, 3.0),
                input(STRANGER, 4.0),
            ],
            prior: vec![
                input(MANAGER, 1.0),
                input(REPORT, 2.0),
                input(INDIRECT, 3.0),
                input(STRANGER, 4.0),
            ],
        })
    }

    async fn send(
        app: axum::Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        send_as(app, method, uri, body, MANAGER).await
    }

    async fn send_as(
        app: axum::Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
        bearer: &str,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {bearer}"))
            .body(Body::from(
                body.map(|value| value.to_string()).unwrap_or_default(),
            ))
            .unwrap_or_else(|error| panic!("request builds: {error}"));
        let response = app
            .oneshot(request)
            .await
            .unwrap_or_else(|error| panic!("response: {error}"));
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap_or_else(|error| panic!("body: {error}"));
        let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, parsed)
    }

    #[tokio::test]
    async fn the_list_keeps_only_people_identity_marks_visible() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let config = sample(2, 100);
        let (status, _) = send(app.clone(), "PUT", "/v1/scoring/config", Some(config)).await;
        assert_eq!(status, StatusCode::OK);
        let (status, created) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(serde_json::json!({
                "from": "2026-06-06",
                "to": "2026-07-06",
                "compare_from": "2026-05-07",
                "compare_to": "2026-06-06",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        assert!(created["scored"].as_u64().unwrap_or(0) >= 1);

        let (status, list) = send(app.clone(), "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        let empty = Vec::new();
        let ids: Vec<&str> = list["people"]
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .filter_map(|person| person["person_id"].as_str())
            .collect();
        assert!(ids.contains(&REPORT), "{ids:?}");
        assert!(ids.contains(&INDIRECT), "{ids:?}");
        assert!(!ids.contains(&STRANGER), "{ids:?}");
        assert_eq!(list["scored"], 3, "the count is the visible roster: {list}");
        assert_eq!(list["people"].as_array().map(Vec::len), Some(3));

        let (hidden, _) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?person={STRANGER}"),
            None,
        )
        .await;
        assert_eq!(hidden, StatusCode::FORBIDDEN);
        let (shown, detail) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?person={REPORT}"),
            None,
        )
        .await;
        assert_eq!(shown, StatusCode::OK, "{detail}");
        assert_eq!(detail["person"]["person_id"], REPORT);
        assert_eq!(detail["scored"], 3, "{detail}");
        assert_eq!(detail["person"]["ahead"]["person_id"], INDIRECT);
        assert!(
            detail["person"]["ahead"]["gap"].as_i64().unwrap_or(0) > 0,
            "{detail}"
        );
        assert!(
            detail["person"]["change"]["from_team"].is_null(),
            "{detail}"
        );
        assert!(detail["person"]["change"]["from_you"].is_null(), "{detail}");

        let (shown, best) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?person={INDIRECT}"),
            None,
        )
        .await;
        assert_eq!(shown, StatusCode::OK, "{best}");
        assert_eq!(best["person"]["rank"], 1);
        assert!(best["person"]["ahead"].is_null(), "{best}");
        assert!(!best.to_string().contains(STRANGER), "{best}");
        let (missing, _) = send(
            app,
            "GET",
            "/v1/scoring?person=00000000-0000-4000-8000-000000000099",
            None,
        )
        .await;
        assert_eq!(missing, StatusCode::NOT_FOUND);
    }

    fn labelled(version: &str) -> Value {
        let mut config = sample(2, 100);
        config["scoring_version"] = Value::from(version);
        config
    }

    fn window(extra: Value) -> Value {
        let mut body = serde_json::json!({"from": "2026-06-06", "to": "2026-07-06"});
        if let (Some(body), Value::Object(extra)) = (body.as_object_mut(), extra) {
            body.extend(extra);
        }
        body
    }

    async fn current_config(app: axum::Router) -> Value {
        let (status, body) = send(app, "GET", "/v1/scoring/config", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    #[tokio::test]
    async fn a_save_without_a_scoring_version_keeps_the_last_one() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );

        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            current_config(app.clone()).await["config"]["scoring_version"],
            "1.0"
        );

        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(labelled("2.0")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let read = current_config(app).await;
        assert_eq!(read["version"], 3, "{read}");
        assert_eq!(read["config"]["scoring_version"], "2.0", "{read}");
    }

    #[tokio::test]
    async fn a_run_with_a_new_scoring_version_saves_a_new_config_version() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, run) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"scoring_version": " 2.1 "}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_eq!(run["config_version"], 2, "{run}");
        assert_eq!(run["scoring_version"], "2.1", "{run}");
        let read = current_config(app.clone()).await;
        assert_eq!(read["version"], 2, "{read}");
        assert_eq!(read["config"]["scoring_version"], "2.1", "{read}");
        assert_eq!(read["config"]["pillars"][0]["id"], "flow", "{read}");

        let (status, list) = send(app.clone(), "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["scoring_version"], "2.1", "{list}");
        assert_eq!(list["config_version"], 2, "{list}");
        let (status, detail) =
            send(app, "GET", &format!("/v1/scoring?person={REPORT}"), None).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["scoring_version"], "2.1", "{detail}");
        assert_eq!(detail["config_version"], 2, "{detail}");
        assert_eq!(detail["winsor_low"], 0, "{detail}");
        assert_eq!(detail["winsor_high"], 100, "{detail}");
        let factor = &detail["person"]["pillars"][0]["factors"][0];
        assert_eq!(factor["weight"], 100, "{detail}");
        assert_eq!(factor["direction"], "higher_is_better", "{detail}");
        assert_eq!(
            factor["source"],
            serde_json::json!({"kind": "builtin", "metric_key": "git.review_wait_share"}),
            "{detail}"
        );
    }

    #[tokio::test]
    async fn a_run_saved_without_metric_sources_takes_them_from_its_config() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, run) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({}))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{run}");

        let Ok(Some(stored)) = state.scoring().latest_run().await else {
            panic!("the run should be stored");
        };
        let mut old = stored.document.clone();
        if let Some(people) = old["report"]["people"].as_array_mut() {
            for person in people {
                for pillar in person["pillars"].as_array_mut().into_iter().flatten() {
                    for factor in pillar["factors"].as_array_mut().into_iter().flatten() {
                        if let Some(factor) = factor.as_object_mut() {
                            factor.remove("source");
                        }
                    }
                }
            }
        }
        let inserted = state.scoring().insert_run("old-run", &old, MANAGER).await;
        assert!(inserted.is_ok(), "{inserted:?}");

        let (status, detail) =
            send(app, "GET", &format!("/v1/scoring?person={REPORT}"), None).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(
            detail["person"]["pillars"][0]["factors"][0]["source"],
            serde_json::json!({"kind": "builtin", "metric_key": "git.review_wait_share"}),
            "{detail}"
        );
    }

    #[tokio::test]
    async fn a_run_with_the_same_scoring_version_saves_no_config() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(labelled("1.4")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, run) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"scoring_version": "1.4"}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_eq!(run["config_version"], 1, "{run}");
        assert_eq!(run["scoring_version"], "1.4", "{run}");
        assert_eq!(current_config(app).await["version"], 1);
    }

    #[tokio::test]
    async fn a_refused_run_saves_no_new_scoring_version() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(5, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, run) = send(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"scoring_version": "1.2"}))),
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{run}");
        let latest = state.scoring().latest_any().await.ok().flatten();
        assert_eq!(latest.map(|stored| stored.version), Some(1));
    }

    #[tokio::test]
    async fn a_dry_run_with_a_new_scoring_version_saves_nothing() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, preview) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(
                serde_json::json!({"scoring_version": "3.0", "dry_run": true}),
            )),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{preview}");
        assert_eq!(preview["scoring_version"], "3.0", "{preview}");
        let read = current_config(app).await;
        assert_eq!(read["version"], 1, "{read}");
        assert_eq!(read["config"]["scoring_version"], "1.0", "{read}");
    }

    #[tokio::test]
    async fn a_new_scoring_version_does_not_bury_a_newer_config() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(labelled("1.5")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, run) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(
                serde_json::json!({"config_version": 1, "scoring_version": "2.0"}),
            )),
        )
        .await;

        assert_eq!(status, StatusCode::CONFLICT, "{run}");
        let read = current_config(app.clone()).await;
        assert_eq!(read["version"], 2, "{read}");
        assert_eq!(read["config"]["scoring_version"], "1.5", "{read}");
        let (status, missing) = send(app, "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    }

    #[tokio::test]
    async fn a_new_scoring_version_is_saved_over_an_inactive_draft() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let draft = state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);

        let (status, run) = send(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"scoring_version": "2.0"}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_eq!(run["scoring_version"], "2.0", "{run}");
        assert_eq!(run["config_version"], draft + 1, "{run}");
        let active = state.scoring().active_version().await.ok().flatten();
        assert_eq!(active, Some(draft + 1));
    }

    #[tokio::test]
    async fn the_first_run_with_no_saved_config_keeps_the_requested_scoring_version() {
        let state = state();
        let request: RecalculateRequest =
            serde_json::from_value(window(serde_json::json!({"scoring_version": "1.7"})))
                .unwrap_or_else(|error| panic!("{error}"));

        let chosen = plan_for_publish(&state, &request).await;

        let Ok(PublishPlan::Ready { plan, relabel, .. }) = chosen else {
            panic!("no plan to publish");
        };
        assert_eq!(
            relabel.map(|config| config.label().to_owned()),
            Some("1.7".to_owned())
        );
        assert_eq!(
            plan.cohorts[0].formula.label(),
            "1.7",
            "{:?}",
            plan.cohorts[0].formula.scoring_version
        );
    }

    #[tokio::test]
    async fn a_run_with_a_blank_scoring_version_is_refused() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"scoring_version": "  "}))),
        )
        .await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(current_config(app).await["version"], 1);
    }

    fn sample(min_peers: u32, winsor_high: u8) -> Value {
        serde_json::json!({
            "notes": "",
            "show_ranks": true,
            "normalization": "org_relative",
            "decomposition": "shapley",
            "winsor_low": 0,
            "winsor_high": winsor_high,
            "min_factors": 1,
            "min_peers": min_peers,
            "bands": [
                {"id": "building", "label": "Building", "min": 0},
                {"id": "solid", "label": "Solid", "min": 50}
            ],
            "pillars": [{
                "id": "flow",
                "label": "Flow",
                "weight": 100,
                "factors": [{
                    "id": "friction",
                    "label": "Review wait",
                    "source": {"kind": "builtin", "metric_key": "git.review_wait_share"},
                    "direction": "higher_is_better",
                    "weight": 100
                }]
            }],
            "context": []
        })
    }

    #[tokio::test]
    async fn a_member_cannot_save_or_recalculate() {
        let report = Uuid::parse_str(REPORT).unwrap_or(Uuid::nil());
        let manager = Uuid::parse_str(MANAGER).unwrap_or(Uuid::nil());
        let stranger = Uuid::parse_str(STRANGER).unwrap_or(Uuid::nil());
        let identity = IdentityClient::admin(manager)
            .with_members(&[report])
            .with_strangers(&[stranger]);
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(member_state(identity)),
        );
        let (status, _) = send_as(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
            REPORT,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send_as(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(serde_json::json!({"from": "2026-06-06", "to": "2026-07-06"})),
            REPORT,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_private_personal_metric_is_refused_and_a_bad_winsor_is_refused() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, body) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 101)),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

        let mut personal = sample(2, 100);
        personal["pillars"][0]["factors"][0]["source"] = serde_json::json!({
            "kind": "personal",
            "metric_id": "personal-private"
        });
        let (status, body) = send(app, "PUT", "/v1/scoring/config", Some(personal)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(
            body.to_string().contains("not shared with everyone")
                || body.to_string().contains("was not found"),
            "{body}"
        );
    }

    #[tokio::test]
    async fn an_unexpected_config_version_is_a_conflict_and_a_dry_run_is_not_stored() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, saved) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (status, again) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config?expected_version=9",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{again}");

        let (status, preview) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(serde_json::json!({
                "from": "2026-06-06",
                "to": "2026-07-06",
                "dry_run": true,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert_eq!(preview["published"], false);
        assert!(
            preview["roster_size"].as_u64().unwrap_or(0) >= 1,
            "{preview}"
        );
        let (status, missing) = send(app, "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    }

    fn day(raw: &str) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .unwrap_or_else(|error| panic!("{raw}: {error}"))
    }

    fn engineer(id: &str, value: f64) -> InputPerson {
        let factors = [
            "closed",
            "bugs",
            "merged",
            "merge_rate",
            "stale",
            "reopened",
            "reviews",
            "comments",
            "logged_time",
            "ai_days",
        ]
        .into_iter()
        .map(|factor| (factor.to_owned(), value))
        .collect();
        InputPerson {
            id: id.to_owned(),
            name: id.to_owned(),
            factors,
            context: BTreeMap::new(),
        }
    }

    #[tokio::test]
    async fn a_v1_read_of_a_single_cohort_run_keeps_the_v1_shape() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, run) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({}))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{run}");

        let (status, list) = send(app.clone(), "GET", "/v1/scoring?schema=v1", None).await;
        let (detail_status, detail) = send(
            app,
            "GET",
            &format!("/v1/scoring?schema=v1&person={REPORT}"),
            None,
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["pillars"][0]["id"], "flow", "{list}");
        assert!(list["cohorts"].is_null(), "{list}");
        assert_eq!(detail_status, StatusCode::OK, "{detail}");
        assert!(detail["cohort"].is_null(), "{detail}");
        assert!(detail["bands"].is_array(), "{detail}");
        assert_eq!(detail["person"]["person_id"], REPORT, "{detail}");
    }

    async fn latest_run(state: &AppState) -> crate::store::scoring::StoredRun {
        state
            .scoring()
            .latest_run()
            .await
            .unwrap_or_else(|error| panic!("latest run: {error}"))
            .unwrap_or_else(|| panic!("a run is stored"))
    }

    async fn source_of_an_old_default_run(label: &str) -> Value {
        let readings = |value: f64| {
            vec![
                engineer(MANAGER, value),
                engineer(REPORT, value + 1.0),
                engineer(INDIRECT, value + 2.0),
                engineer(STRANGER, value + 3.0),
            ]
        };
        let state = Arc::new(state().with_preset_scores(PresetReadings {
            now: readings(2.0),
            prior: readings(1.0),
        }));
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let config = crate::domain::scoring::default_config();
        let report = super::score(&config, &readings(2.0), &readings(1.0));
        let mut old = serde_json::json!({
            "run_id": "made-run",
            "from": "2026-09-04",
            "to": "2026-12-03",
            "report": report,
        });
        old["report"]["scoring_version"] = Value::from(label);
        for person in old["report"]["people"].as_array_mut().into_iter().flatten() {
            for pillar in person["pillars"].as_array_mut().into_iter().flatten() {
                for factor in pillar["factors"].as_array_mut().into_iter().flatten() {
                    if let Some(factor) = factor.as_object_mut() {
                        factor.remove("source");
                    }
                }
            }
        }
        let inserted = state.scoring().insert_run("old-run", &old, MANAGER).await;
        assert!(inserted.is_ok(), "{inserted:?}");

        let (status, detail) =
            send(app, "GET", &format!("/v1/scoring?person={REPORT}"), None).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        detail["person"]["pillars"][0]["factors"][0]["source"].clone()
    }

    #[tokio::test]
    async fn a_run_of_the_current_default_takes_its_sources_from_the_default() {
        let source = source_of_an_old_default_run("2.0").await;

        assert_eq!(
            source,
            serde_json::json!({"kind": "builtin", "metric_key": "tasks.closed_task"})
        );
    }

    #[tokio::test]
    async fn a_run_of_an_older_default_takes_no_sources_from_the_current_default() {
        let source = source_of_an_old_default_run("1.0").await;

        assert!(source.is_null(), "{source}");
    }

    #[tokio::test]
    async fn a_nightly_run_is_stored_by_system() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(app, "PUT", "/v1/scoring/config", Some(sample(2, 100))).await;
        assert_eq!(status, StatusCode::OK);

        let ran = crate::api::scoring_nightly::run_nightly(&state, day("2026-12-03")).await;

        assert!(ran.is_ok(), "{ran:?}");
        let run = latest_run(&state).await;
        assert_eq!(run.created_by, "system");
        assert_eq!(run.document["from"], "2026-09-04");
        assert_eq!(run.document["to"], "2026-12-03");
        assert_eq!(run.document["compare_from"], "2026-06-06");
        assert_eq!(run.document["compare_to"], "2026-09-04");
    }

    #[tokio::test]
    async fn a_nightly_run_without_a_saved_config_uses_the_default() {
        let readings = |value: f64| {
            vec![
                engineer(MANAGER, value),
                engineer(REPORT, value + 1.0),
                engineer(INDIRECT, value + 2.0),
                engineer(STRANGER, value + 3.0),
            ]
        };
        let state = state().with_preset_scores(PresetReadings {
            now: readings(2.0),
            prior: readings(1.0),
        });

        let ran = crate::api::scoring_nightly::run_nightly(&state, day("2026-12-03")).await;

        assert!(ran.is_ok(), "{ran:?}");
        let run = latest_run(&state).await;
        assert_eq!(run.document["schema_version"], 2);
        assert_eq!(run.document["config_version"], Value::Null);
        assert_eq!(run.document["cohorts"][0]["id"], "general");
        assert_eq!(run.document["kind"], "published");
    }

    #[tokio::test]
    async fn the_first_nightly_run_of_a_v1_install_shows_a_change() {
        let now = [2.0, 3.0, 4.0, 5.0];
        let prior = [5.0, 4.0, 3.0, 2.0];
        let readings = |values: [f64; 4]| {
            [MANAGER, REPORT, INDIRECT, STRANGER]
                .into_iter()
                .zip(values)
                .map(|(id, value)| engineer(id, value))
                .collect()
        };
        let state = state().with_preset_scores(PresetReadings {
            now: readings(now),
            prior: readings(prior),
        });

        let ran = crate::api::scoring_nightly::run_nightly(&state, day("2026-12-03")).await;

        assert!(ran.is_ok(), "{ran:?}");
        let run = latest_run(&state).await;
        assert_eq!(run.document["kind"], "published");
        let people = run.document["cohorts"][0]["report"]["people"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            people.iter().any(|person| person["change"].is_object()),
            "{people:?}"
        );
    }

    #[tokio::test]
    async fn a_nightly_run_waits_while_another_run_holds_the_slot() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(app, "PUT", "/v1/scoring/config", Some(sample(2, 100))).await;
        assert_eq!(status, StatusCode::OK);
        let held = Arc::clone(state.scoring_slots()).try_acquire_owned();
        assert!(held.is_ok());

        let ran = crate::api::scoring_nightly::run_nightly(&state, day("2026-12-03")).await;

        let Err(error) = ran else {
            panic!("the run should wait for the slot");
        };
        let status = axum::response::IntoResponse::into_response(error).status();
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(
            state.scoring().latest_run().await.ok().flatten().is_none(),
            "no run is stored"
        );
    }

    #[tokio::test]
    async fn a_run_is_refused_while_another_run_holds_the_slot() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let run = serde_json::json!({"from": "2026-06-06", "to": "2026-07-06", "dry_run": true});
        let held = Arc::clone(state.scoring_slots()).try_acquire_owned();
        assert!(held.is_ok());

        let (status, body) = send(app.clone(), "POST", "/v1/scoring/runs", Some(run.clone())).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");

        drop(held);
        let (status, body) = send(app, "POST", "/v1/scoring/runs", Some(run)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    #[tokio::test]
    async fn an_empty_run_and_an_unequal_window_are_not_published() {
        let app = register_routes(
            axum::Router::new(),
            &OpenApiRegistryImpl::new(),
            &Arc::new(state()),
        );
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(5, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, unequal) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(serde_json::json!({
                "from": "2026-06-06",
                "to": "2026-07-06",
                "compare_from": "2026-06-01",
                "compare_to": "2026-06-06",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{unequal}");
        let (status, missing) = send(app, "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    }

    #[test]
    fn builtin_rows_accept_a_canonical_person_id_and_a_numeric_string() {
        let answer = serde_json::json!({
            "metrics": [{
                "metric_key": "git.commits",
                "views": [{
                    "view": "period",
                    "values": [
                        {"entity_id": "AAAAAAAA-0000-4000-8000-000000000001", "value": "3"},
                        {"entity_id": "not-a-person", "value": 1}
                    ]
                }]
            }]
        });
        let scored = std::collections::HashSet::from(["git.commits".to_owned()]);
        let rows = super::builtin_rows(&answer, &scored).unwrap_or_default();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].value.to_bits(), 3.0_f64.to_bits());
        assert_eq!(
            super::inclusive_end("2026-07-06").ok().as_deref(),
            Some("2026-07-05")
        );
        assert!(super::check_window("2026-06-06", "2026-07-06").is_ok());
        assert!(super::check_window("2026-01-01", "2027-03-01").is_err());
    }

    #[test]
    fn each_factor_read_asks_for_at_most_50_metrics_and_1000_people() {
        let keys: Vec<String> = (0..96).map(|index| format!("git.m{index}")).collect();
        let people: Vec<super::PersonId> = (0..1001_u128)
            .map(|index| super::PersonId::new(Uuid::from_u128(index + 1)))
            .collect();

        let bodies = super::factor_requests(&keys, &people, "2026-06-06", "2026-07-05");

        assert_eq!(bodies.len(), 4);
        let mut asked = Vec::new();
        for body in &bodies {
            let metrics = body["metrics"].as_array().map_or(0, Vec::len);
            let ids = body["entity"]["ids"].as_array().map_or(0, Vec::len);
            assert!((1..=50).contains(&metrics), "{metrics} metrics");
            assert!((1..=1000).contains(&ids), "{ids} people");
            asked.push((metrics, ids));
        }
        assert_eq!(
            asked
                .iter()
                .map(|(metrics, ids)| metrics * ids)
                .sum::<usize>(),
            96 * 1001
        );
    }

    #[test]
    fn an_error_view_refuses_the_factor_read_and_names_the_metric() {
        let answer = serde_json::json!({
            "metrics": [
                {
                    "metric_key": "git.commits",
                    "views": [{
                        "view": "period",
                        "values": [{"entity_id": MANAGER, "value": 3}]
                    }]
                },
                {
                    "metric_key": "git.review_wait_share",
                    "views": [{
                        "view": "error",
                        "code": "QUERY_TIMEOUT",
                        "message": "This metric needed too many resources to compute."
                    }]
                }
            ]
        });

        let scored = std::collections::HashSet::from([
            "git.commits".to_owned(),
            "git.review_wait_share".to_owned(),
        ]);

        let Err(failure) = super::builtin_rows(&answer, &scored) else {
            panic!("an error view should refuse the read");
        };

        assert_eq!(failure.metric_key, "git.review_wait_share");
        assert_eq!(failure.code, "QUERY_TIMEOUT");
    }

    #[test]
    fn an_error_view_on_a_context_metric_keeps_the_factor_rows() {
        let answer = serde_json::json!({
            "metrics": [
                {
                    "metric_key": "git.commits",
                    "views": [{
                        "view": "period",
                        "values": [{"entity_id": MANAGER, "value": 3}]
                    }]
                },
                {
                    "metric_key": "ai.prs_total",
                    "views": [{"view": "error", "code": "QUERY_FAILED", "message": ""}]
                }
            ]
        });
        let scored = std::collections::HashSet::from(["git.commits".to_owned()]);

        let rows = super::builtin_rows(&answer, &scored);

        assert_eq!(rows.map(|rows| rows.len()).ok(), Some(1));
    }

    fn member_state(identity: IdentityClient) -> AppState {
        AppState::new(
            MetricRunner::new(
                insight_clickhouse::Client::new(insight_clickhouse::Config::new(
                    "http://clickhouse.invalid",
                    "insight",
                )),
                People::new("identity"),
            ),
            Arc::new(MemoryDefinitions::new()),
            ChatClient::keyless(),
            identity,
            crate::api::Datasets::offline("http://offline.invalid"),
            Catalog::fixed(Vec::new()),
        )
        .with_preset_scores(PresetReadings {
            now: vec![input(MANAGER, 1.0), input(REPORT, 2.0)],
            prior: Vec::new(),
        })
    }

    #[tokio::test]
    async fn a_cohort_run_lists_every_cohort_and_an_unmapped_person() {
        let state = Arc::new(state());
        let version = state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);
        let activated = state.scoring().activate(version, "admin").await;
        assert!(activated.is_ok(), "{activated:?}");
        let plan = crate::domain::scoring::plan::ScoringPlan::parse(two_cohort_plan())
            .unwrap_or_else(|error| panic!("{error}"));
        let caller = crate::domain::access::Caller::administrator(
            crate::domain::access::PersonId::new(Uuid::nil()),
        );
        let request = crate::api::scoring_nightly::nightly_request(chrono::Utc::now().date_naive());
        let snap =
            crate::api::scoring_cohorts::store_activation_snapshot(&state, &caller, version, &plan)
                .await;
        assert!(snap.is_ok(), "{snap:?}");
        let published = crate::api::scoring_cohorts::publish_cohort_run(
            &state,
            &caller,
            "system",
            Some(version),
            &plan,
            &request,
            "published",
        )
        .await;
        assert!(published.is_ok(), "{published:?}");
        let latest = state.scoring().latest_run().await.ok().flatten();
        assert_eq!(
            latest
                .as_ref()
                .and_then(|run| run.document["kind"].as_str()),
            Some("published")
        );
        let today = crate::api::scoring_nightly::nightly_request(chrono::Utc::now().date_naive());
        let snapshot = state
            .scoring()
            .baseline_run(
                today.compare_from.as_deref().unwrap_or_default(),
                today.compare_to.as_deref().unwrap_or_default(),
                &plan.scoring_compat_id,
            )
            .await
            .ok()
            .flatten();
        assert_eq!(
            snapshot
                .as_ref()
                .and_then(|run| run.document["assignment_source"].as_str()),
            Some("as_of_snapshot")
        );
        assert!(
            snapshot
                .as_ref()
                .is_some_and(|run| run.document["snapshot_date"].is_string())
        );

        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, list) = send(app.clone(), "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["cohorts"].as_array().map(Vec::len), Some(2), "{list}");
        assert!(list["min_visible_stats"].is_number(), "{list}");
        assert!(list["baseline_as_of"].is_string(), "{list}");
        let people = list["people"].as_array().cloned().unwrap_or_default();
        let developer = people
            .iter()
            .filter(|person| person["cohort_id"] == "developer")
            .count();
        assert_eq!(developer, 2, "{people:?}");
        assert!(
            people.iter().any(
                |person| person["person_id"] == REPORT && person["status"] == "role_not_mapped"
            ),
            "{people:?}"
        );
        let (status, detail) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?person={MANAGER}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert!(detail["person"]["percentile"].is_number(), "{detail}");
        assert!(detail["person"]["rank"].is_number(), "{detail}");
        assert_eq!(detail["cohort"]["label"], "Developer", "{detail}");
        let (status, v1) = send(app.clone(), "GET", "/v1/scoring?schema=v1", None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{v1}");
        let (status, one) = send(
            app.clone(),
            "GET",
            "/v1/scoring?schema=v1&cohort_id=developer",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{one}");
        let document = latest.map_or(Value::Null, |run| run.document);
        check_saved_list(&state, app, &document).await;
    }

    async fn check_saved_list(state: &AppState, app: axum::Router, document: &Value) {
        let members = document["members"].as_array().cloned().unwrap_or_default();
        assert!(
            members.iter().any(|member| {
                member["person_id"] == MANAGER
                    && member["formula_revision"] == 1
                    && member["scoring_compat_id"].is_string()
            }),
            "{members:?}"
        );
        assert!(
            members
                .iter()
                .any(|member| member["person_id"] == REPORT && member["formula_revision"].is_null()),
            "{members:?}"
        );
        let mut hidden_ranks = document.clone();
        hidden_ranks["show_ranks"] = serde_json::json!(false);
        let mut visible = std::collections::HashSet::new();
        if let Some(person) = crate::domain::access::PersonId::parse(MANAGER) {
            visible.insert(person);
        }
        if let Some(person) = crate::domain::access::PersonId::parse(INDIRECT) {
            visible.insert(person);
        }
        let listed = crate::api::scoring_cohorts::cohort_list(&hidden_ranks, &visible);
        let rows = listed["people"].as_array().cloned().unwrap_or_default();
        assert!(
            rows.iter().all(|person| person["rank"].is_null()),
            "{rows:?}"
        );
        let mut stored = hidden_ranks.clone();
        let hidden_run = Uuid::now_v7().to_string();
        stored["run_id"] = Value::String(hidden_run.clone());
        let inserted = state
            .scoring()
            .insert_run(&hidden_run, &stored, "system")
            .await;
        assert!(inserted.is_ok(), "{inserted:?}");
        let (status, v1_list) = send(
            app.clone(),
            "GET",
            "/v1/scoring?schema=v1&cohort_id=developer",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{v1_list}");
        assert!(v1_list["median"].is_null(), "{v1_list}");
        let v1_rows = v1_list["people"].as_array().cloned().unwrap_or_default();
        assert!(
            !v1_rows.is_empty() && v1_rows.iter().all(|person| person["rank"].is_null()),
            "{v1_rows:?}"
        );
        let (status, v1_detail) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?schema=v1&cohort_id=developer&person={MANAGER}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{v1_detail}");
        assert!(v1_detail["person"]["rank"].is_null(), "{v1_detail}");
        assert!(v1_detail["person"]["ahead"].is_null(), "{v1_detail}");
        let (hidden_status, hidden_body) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?person={HIDDEN}"),
            None,
        )
        .await;
        assert_eq!(hidden_status, StatusCode::FORBIDDEN, "{hidden_body}");
        let (missing_status, missing_body) = send(
            app,
            "GET",
            "/v1/scoring?person=00000000-0000-4000-8000-000000000098",
            None,
        )
        .await;
        assert_eq!(missing_status, StatusCode::NOT_FOUND, "{missing_body}");
    }

    #[tokio::test]
    async fn a_manual_run_keeps_dry_run_the_chosen_plan_and_an_empty_result() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, second) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(labelled("1.2")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{second}");
        let _ = state.scoring().activate(1, "admin").await;
        let (status, dry) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(
                serde_json::json!({"dry_run": true, "config_version": 2}),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{dry}");
        assert_eq!(dry["dry_run"], true, "{dry}");
        assert_eq!(dry["scoring_version"], "1.2", "{dry}");
        let (status, missing) = send(app.clone(), "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
        let (status, chosen) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"config_version": 2}))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{chosen}");
        assert_eq!(chosen["config_version"], 2, "{chosen}");
        let thin = state
            .scoring()
            .insert_config(&sample(5, 100), "admin", None)
            .await
            .unwrap_or(0);
        let (status, empty) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"config_version": thin}))),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{empty}");
        state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);
        let (status, active) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({}))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{active}");
        assert_eq!(active["config_version"], 1, "{active}");
        let latest = state.scoring().latest_run().await.ok().flatten();
        assert_eq!(
            latest
                .as_ref()
                .and_then(|run| run.document["config_version"].as_u64()),
            Some(1),
            "{latest:?}"
        );
    }

    #[tokio::test]
    async fn a_saved_draft_keeps_the_active_plan_in_use() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, saved) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let draft = state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);

        let (status, run) = send(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_ne!(run["reason"], "no_active_plan", "{run}");
        assert_eq!(run["config_version"], saved["version"], "{run}");
        assert_ne!(run["config_version"], draft, "{run}");
    }

    #[tokio::test]
    async fn an_inactive_draft_does_not_block_a_v1_save_and_an_active_plan_does() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let draft = state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);

        let (draft_status, over_draft) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(labelled("1.2")),
        )
        .await;
        let _ = state.scoring().activate(draft, "admin").await;
        let (active_status, over_active) =
            send(app, "PUT", "/v1/scoring/config", Some(labelled("1.3"))).await;

        assert_eq!(draft_status, StatusCode::OK, "{over_draft}");
        assert_eq!(active_status, StatusCode::BAD_REQUEST, "{over_active}");
    }

    #[tokio::test]
    async fn a_v1_save_after_a_pinned_pointer_is_the_plan_in_use() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, _) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(sample(2, 100)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let _ = state.scoring().activate(1, "migration").await;
        let (status, saved) = send(
            app.clone(),
            "PUT",
            "/v1/scoring/config",
            Some(labelled("1.2")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);

        let (status, run) = send(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_eq!(run["config_version"], saved["version"], "{run}");
    }

    #[tokio::test]
    async fn a_v1_dry_run_uses_the_active_config() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        for body in [sample(2, 100), labelled("1.2")] {
            let (status, saved) = send(app.clone(), "PUT", "/v1/scoring/config", Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
        let activated = state.scoring().activate(1, "admin").await;
        assert!(activated.is_ok(), "{activated:?}");

        let (status, run) = send(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({"dry_run": true}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_eq!(run["config_version"], 1, "{run}");
    }

    #[tokio::test]
    async fn a_draft_with_no_active_plan_skips_the_run() {
        let state = Arc::new(state());
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        state
            .scoring()
            .insert_config(&two_cohort_plan(), "admin", None)
            .await
            .unwrap_or(0);

        let (status, run) = send(
            app,
            "POST",
            "/v1/scoring/runs",
            Some(window(serde_json::json!({}))),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{run}");
        assert_eq!(run["reason"], "no_active_plan", "{run}");
    }

    #[tokio::test]
    async fn a_later_night_still_uses_the_activation_snapshot() {
        let state = Arc::new(changed_prior());
        let plan = crate::domain::scoring::plan::ScoringPlan::parse(two_cohort_plan())
            .unwrap_or_else(|error| panic!("{error}"));
        let caller = crate::domain::access::Caller::administrator(
            crate::domain::access::PersonId::new(Uuid::nil()),
        );
        let activation = crate::api::scoring_nightly::nightly_request(day("2026-12-03"));
        let snapshot_id = "snapshot-activation";
        let inserted = state
            .scoring()
            .insert_run(
                snapshot_id,
                &serde_json::json!({
                    "run_id": snapshot_id,
                    "schema_version": 2,
                    "kind": "snapshot",
                    "snapshot_date": "2026-12-03",
                    "from": activation.compare_from,
                    "to": activation.compare_to,
                    "scoring_compat_id": plan.scoring_compat_id,
                    "members": [
                        {"person_id": MANAGER, "cohort_id": "developer"},
                        {"person_id": INDIRECT, "cohort_id": "developer"}
                    ]
                }),
                "system",
            )
            .await;
        assert!(inserted.is_ok(), "{inserted:?}");
        let next_night = crate::api::scoring_nightly::nightly_request(day("2026-12-04"));

        let published = crate::api::scoring_cohorts::publish_cohort_run(
            &state,
            &caller,
            "system",
            Some(1),
            &plan,
            &next_night,
            "published",
        )
        .await;

        assert!(published.is_ok(), "{published:?}");
        let latest = state.scoring().latest_run().await.ok().flatten();
        let document = latest.map_or(Value::Null, |run| run.document);
        assert_eq!(document["baseline_run_id"], snapshot_id, "{document}");
        assert_eq!(document["baseline_as_of"], "2026-12-03", "{document}");
        let people = developer_people(&document);
        assert!(
            people.iter().any(|person| person["change"].is_object()),
            "{people:?}"
        );
    }

    #[tokio::test]
    async fn a_day_one_delta_uses_the_snapshot_assignment() {
        let state = Arc::new(changed_prior());
        let mut body = two_cohort_plan();
        if let Some(overrides) = body["person_overrides"].as_array_mut() {
            overrides.push(serde_json::json!({
                "person_id": REPORT,
                "cohort_id": "developer",
                "reason": "example"
            }));
        }
        let plan = crate::domain::scoring::plan::ScoringPlan::parse(body)
            .unwrap_or_else(|error| panic!("{error}"));
        let caller = crate::domain::access::Caller::administrator(
            crate::domain::access::PersonId::new(Uuid::nil()),
        );
        let request = crate::api::scoring_nightly::nightly_request(day("2026-12-03"));
        let snapshot_id = "snapshot-day-1";
        let inserted = state
            .scoring()
            .insert_run(
                snapshot_id,
                &serde_json::json!({
                    "run_id": snapshot_id,
                    "schema_version": 2,
                    "kind": "snapshot",
                    "from": request.compare_from,
                    "to": request.compare_to,
                    "scoring_compat_id": plan.scoring_compat_id,
                    "members": [
                        {"person_id": MANAGER, "cohort_id": "sales"},
                        {"person_id": INDIRECT, "cohort_id": "developer"},
                        {"person_id": REPORT, "cohort_id": "developer"}
                    ]
                }),
                "system",
            )
            .await;
        assert!(inserted.is_ok(), "{inserted:?}");
        let published = crate::api::scoring_cohorts::publish_cohort_run(
            &state,
            &caller,
            "system",
            Some(1),
            &plan,
            &request,
            "published",
        )
        .await;
        assert!(published.is_ok(), "{published:?}");
        let latest = state.scoring().latest_run().await.ok().flatten();
        let document = latest
            .as_ref()
            .map_or(Value::Null, |run| run.document.clone());
        assert_eq!(document["baseline_run_id"], snapshot_id, "{document}");
        let people = developer_people(&document);
        let manager = people.iter().find(|person| person["id"] == MANAGER);
        assert!(
            manager.is_some_and(|person| person["change"].is_null()),
            "{people:?}"
        );
        let indirect = people.iter().find(|person| person["id"] == INDIRECT);
        assert!(
            indirect.is_some_and(|person| person["change"].is_object()),
            "{people:?}"
        );
        let mut moved = two_cohort_plan();
        moved["cohorts"][0]["formula"]["winsor_low"] = serde_json::json!(5);
        let other = crate::domain::scoring::plan::ScoringPlan::parse(moved)
            .unwrap_or_else(|error| panic!("{error}"));
        let again = crate::api::scoring_cohorts::publish_cohort_run(
            &state,
            &caller,
            "system",
            Some(1),
            &other,
            &request,
            "published",
        )
        .await;
        assert!(again.is_ok(), "{again:?}");
        let latest = state.scoring().latest_run().await.ok().flatten();
        let document = latest.map_or(Value::Null, |run| run.document);
        assert!(document.get("baseline_run_id").is_none(), "{document}");
        let app = register_routes(axum::Router::new(), &OpenApiRegistryImpl::new(), &state);
        let (status, list) = send(app, "GET", "/v1/scoring", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert!(list.get("baseline_as_of").is_none(), "{list}");
        let changes = developer_people(&document);
        assert!(
            changes.iter().all(|person| person["change"].is_null()),
            "{changes:?}"
        );
    }

    #[tokio::test]
    async fn a_night_with_nobody_in_a_cohort_stores_no_snapshot() {
        let state = Arc::new(changed_prior());
        let mut body = two_cohort_plan();
        body["person_overrides"] = serde_json::json!([]);
        body["cohorts"][0]["job_titles"] = serde_json::json!(["Nobody"]);
        body["cohorts"][1]["job_titles"] = serde_json::json!(["Nobody else"]);
        let version = state
            .scoring()
            .insert_config(&body, "admin", None)
            .await
            .unwrap_or(0);
        let activated = state.scoring().activate(version, "admin").await;
        assert!(activated.is_ok(), "{activated:?}");
        let plan = crate::domain::scoring::plan::ScoringPlan::parse(body)
            .unwrap_or_else(|error| panic!("{error}"));
        let night = crate::api::scoring_nightly::nightly_request(day("2026-12-03"));

        let ran = crate::api::scoring_nightly::run_nightly(&state, day("2026-12-03")).await;

        assert!(ran.is_err(), "{ran:?}");
        let snapshot = state
            .scoring()
            .baseline_run(
                night.compare_from.as_deref().unwrap_or_default(),
                night.compare_to.as_deref().unwrap_or_default(),
                &plan.scoring_compat_id,
            )
            .await;
        assert!(matches!(snapshot, Ok(None)), "{snapshot:?}");
    }

    fn changed_prior() -> AppState {
        let mut ready = state();
        ready = ready.with_preset_scores(PresetReadings {
            now: vec![
                input(MANAGER, 1.0),
                input(REPORT, 2.0),
                input(INDIRECT, 3.0),
                input(STRANGER, 4.0),
            ],
            prior: vec![
                input(MANAGER, 9.0),
                input(REPORT, 8.0),
                input(INDIRECT, 1.0),
                input(STRANGER, 7.0),
            ],
        });
        ready
    }

    fn developer_people(document: &Value) -> Vec<Value> {
        document["cohorts"]
            .as_array()
            .and_then(|cohorts| cohorts.iter().find(|cohort| cohort["id"] == "developer"))
            .and_then(|cohort| cohort["report"]["people"].as_array())
            .cloned()
            .unwrap_or_default()
    }

    fn two_cohort_plan() -> Value {
        serde_json::json!({
            "schema_version": 2,
            "notes": "",
            "experimental": true,
            "show_ranks": true,
            "hr_source": "bamboohr",
            "min_cohort_size": 2,
            "min_eligible": 2,
            "min_visible_stats": 2,
            "min_available_weight": 1,
            "person_overrides": [
                {"person_id": MANAGER, "cohort_id": "developer", "reason": "example"},
                {"person_id": INDIRECT, "cohort_id": "developer", "reason": "example"}
            ],
            "cohorts": [
                {
                    "id": "developer",
                    "label": "Developer",
                    "job_titles": ["Backend Developer"],
                    "formula": one_metric_formula()
                },
                {
                    "id": "sales",
                    "label": "Sales",
                    "job_titles": ["Account Executive"],
                    "formula": sales_formula()
                }
            ]
        })
    }

    fn one_metric_formula() -> Value {
        serde_json::json!({
            "normalization": "cohort_relative",
            "decomposition": "shapley",
            "winsor_low": 0,
            "winsor_high": 100,
            "min_metrics": 1,
            "min_peers": 2,
            "bands": [
                {"id": "building", "label": "Building", "min": 0},
                {"id": "strong", "label": "Strong", "min": 70}
            ],
            "pillars": [{
                "id": "flow",
                "label": "Flow",
                "weight": 100,
                "metrics": [{
                    "id": "friction",
                    "label": "Review wait",
                    "weight": 100,
                    "direction": "higher_is_better",
                    "source": {"kind": "builtin", "metric_key": "git.review_wait_share"}
                }]
            }],
            "context": []
        })
    }

    fn sales_formula() -> Value {
        let mut formula = one_metric_formula();
        formula["pillars"][0]["id"] = serde_json::json!("revenue");
        formula["pillars"][0]["label"] = serde_json::json!("Revenue");
        formula
    }
}
