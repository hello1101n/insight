use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::{Extension, Query};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use toolkit::api::{OpenApiRegistry, OperationBuilder, ParamSpec};
use toolkit_canonical_errors::{CanonicalError, resource_error};
use uuid::Uuid;

use super::AppState;
use super::errors::ApiErrors;
use crate::domain::access::{Caller, PersonId};
use crate::domain::definition::DefinitionId;
use crate::domain::personal::values::{Asked, Team};
use crate::domain::query::time_window::{Window, WindowRequest, canonical_date};
use crate::domain::scoring::assemble::{RawValue, RosterPerson, assemble};
use crate::domain::scoring::calculate::{Ahead, PersonReport, Report, score};
use crate::domain::scoring::{
    ConfigError, PresetReadings, ScoringConfig, default_config, referenced_metrics,
};
use crate::domain::surfaces::CustomError;
use crate::store::identity::IdentityError;
use crate::store::scoring::StoreError;

const MAX_WINDOW_DAYS: i64 = 400;
const ANALYTICS_TIMEOUT: Duration = Duration::from_secs(30);
const PEOPLE_BATCH: usize = 1000;

pub(crate) struct ScoringService {
    client: authenticator_sdk::ServiceTokenClient,
    tenant_id: String,
}

impl std::fmt::Debug for ScoringService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ScoringService")
            .field("tenant_id", &self.tenant_id)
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
        Ok(Self {
            client,
            tenant_id: tenant_id.to_owned(),
        })
    }

    async fn bearer(&self) -> Result<String, CanonicalError> {
        self.client.bearer(&self.tenant_id).await
    }
}

#[resource_error("gts.cf.insight.insight_v3_core.scoring.v1~")]
struct ScoringApiError;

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
}

impl toolkit::api::api_dto::RequestApiDto for RecalculateRequest {}

#[derive(Debug, Deserialize)]
struct PersonQuery {
    person: Option<String>,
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
        .json_response(
            StatusCode::OK,
            "The latest run: a list, or one person's score when `person` is set",
        )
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
        .error_403(openapi)
        .error_404(openapi)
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
    Json(config): Json<ScoringConfig>,
) -> Result<Response, CanonicalError> {
    let caller = admin(&state, &headers).await?;
    let config = ScoringConfig::parse(serde_json::to_value(&config).unwrap_or(Value::Null))
        .map_err(|error| config_error(&error))?;
    let document = serde_json::to_value(&config).map_err(|error| {
        tracing::error!(%error, "a scoring config could not be encoded");
        ScoringApiError::internal()
    })?;
    let version = state
        .scoring()
        .insert_config(&document, &caller.person.to_string())
        .await
        .map_err(|error| store_error(&error))?;
    Ok(Json(json!({ "version": version })).into_response())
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
    let (version, config) = load_config(state, request.config_version).await?;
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
    let scored = report.scored;
    let id = Uuid::now_v7().to_string();
    let document = json!({
        "run_id": &id,
        "from": request.from,
        "to": request.to,
        "compare_from": compare.as_ref().map(|window| &window.0),
        "compare_to": compare.as_ref().map(|window| &window.1),
        "config_version": version,
        "report": report,
    });
    state
        .scoring()
        .insert_run(&id, &document, &caller.person.to_string())
        .await
        .map_err(|error| store_error(&error))?;
    Ok(json!({
        "run_id": id,
        "config_version": version,
        "scored": scored,
    }))
}

async fn read_scores(
    Extension(state): Extension<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<PersonQuery>,
) -> Result<Response, CanonicalError> {
    let _caller = caller(&state, &headers).await?;
    let stored = state
        .scoring()
        .latest_run()
        .await
        .map_err(|error| store_error(&error))?
        .ok_or_else(|| {
            ScoringApiError::missing("scoring", "no scoring run is published".to_owned())
        })?;
    let document: Value = stored.document;
    let report: Report = serde_json::from_value(document["report"].clone()).map_err(|error| {
        tracing::error!(%error, "a stored scoring run could not be read");
        ScoringApiError::internal()
    })?;
    let visible = visible_ids(&state, &headers, &report).await?;
    if let Some(person) = query.person.as_deref() {
        let person = PersonId::parse(person).ok_or_else(|| {
            ScoringApiError::invalid_field("person", "person is a person id".to_owned())
        })?;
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
        return Ok(Json(detail_json(&document, found, &visible)).into_response());
    }
    Ok(Json(list_json(&document, &report, &visible)).into_response())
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

async fn readings(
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
    let authorization = service_authorization(state).await?;
    let roster = state
        .identity()
        .tenant_people(Some(&authorization))
        .await
        .map_err(|error| identity_error(&error))?;
    let people: Vec<RosterPerson> = roster
        .iter()
        .map(|(id, name)| RosterPerson {
            id: id.to_string(),
            name: name.clone(),
        })
        .collect();
    let ids: Vec<PersonId> = roster.iter().map(|(id, _)| *id).collect();
    let now = read_window(
        state,
        caller,
        config,
        WindowRead {
            authorization: &authorization,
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
                    authorization: &authorization,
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
    authorization: &'a str,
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
        window.authorization,
        &builtin,
        window.ids,
        window.from,
        window.to,
    )
    .await?;
    values
        .extend(read_personal(state, caller, &personal, window.ids, window.from, window.to).await?);
    Ok(assemble(config, window.roster, &values))
}

async fn read_builtin(
    state: &AppState,
    authorization: &str,
    keys: &[String],
    people: &[PersonId],
    from: &str,
    to: &str,
) -> Result<Vec<RawValue>, CanonicalError> {
    if keys.is_empty() || people.is_empty() {
        return Ok(Vec::new());
    }
    let base = state.analytics_url();
    if base.is_empty() {
        return Err(ScoringApiError::invalid_field(
            "analytics_url",
            "analytics_url is empty, so a built-in factor cannot be read".to_owned(),
        ));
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
    for batch in people.chunks(PEOPLE_BATCH) {
        let ids: Vec<String> = batch.iter().map(ToString::to_string).collect();
        let body = json!({
            "entity": { "type": "person", "ids": ids },
            "period": { "from": from, "to": inclusive_to },
            "metrics": keys.iter().map(|key| json!({
                "metric_key": key,
                "views": [{ "view": "period" }],
            })).collect::<Vec<_>>(),
        });
        let response = http
            .post(format!("{base}/v1/metric-results"))
            .header(axum::http::header::AUTHORIZATION, authorization)
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                tracing::error!(%error, "the analytics factor read did not connect");
                ScoringApiError::internal()
            })?;
        if !response.status().is_success() {
            tracing::error!(status = %response.status(), "analytics refused the factor read");
            return Err(ScoringApiError::internal());
        }
        let answer: Value = response.json().await.map_err(|error| {
            tracing::error!(%error, "the analytics factor read was not json");
            ScoringApiError::internal()
        })?;
        values.extend(builtin_rows(&answer));
    }
    Ok(values)
}

fn builtin_rows(answer: &Value) -> Vec<RawValue> {
    let mut values = Vec::new();
    let Some(metrics) = answer.get("metrics").and_then(Value::as_array) else {
        return values;
    };
    for metric in metrics {
        let Some(key) = metric.get("metric_key").and_then(Value::as_str) else {
            continue;
        };
        let Some(views) = metric.get("views").and_then(Value::as_array) else {
            continue;
        };
        for view in views {
            if view.get("view").and_then(Value::as_str) != Some("period") {
                continue;
            }
            let Some(rows) = view.get("values").and_then(Value::as_array) else {
                continue;
            };
            for row in rows {
                let Some(person) = row.get("entity_id").and_then(Value::as_str) else {
                    continue;
                };
                let Some(value) = row
                    .get("value")
                    .and_then(Value::as_f64)
                    .filter(|value| value.is_finite())
                else {
                    continue;
                };
                values.push(RawValue {
                    person: person.to_owned(),
                    key: format!("builtin:{key}"),
                    value,
                });
            }
        }
    }
    values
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
        .asked(&parsed)
        .await
        .map_err(|error| personal_error(&error))?;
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
    let header = HeaderValue::from_str(forwarded(headers)?)
        .map_err(|_| ScoringApiError::forbidden("the caller could not be identified"))?;
    state
        .identity()
        .visible(&header, &ids)
        .await
        .map_err(|error| identity_error(&error))
}

fn list_json(document: &Value, report: &Report, visible: &HashSet<PersonId>) -> Value {
    let people: Vec<Value> = report
        .people
        .iter()
        .filter(|person| person_visible(&person.id, visible))
        .map(|person| {
            json!({
                "person_id": person.id,
                "name": person.name,
                "scored": person.scored,
                "score": person.score,
                "band_id": person.band_id,
                "band_label": person.band_label,
                "rank": shown_rank(report, person.rank),
                "delta": person.change.as_ref().map(|change| change.total),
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
        "experimental": report.experimental,
        "show_ranks": report.show_ranks,
        "scored": report.scored,
        "median": shown_rank(report, report.median),
        "pillars": report.pillars,
        "people": people,
    })
}

fn detail_json(document: &Value, person: &PersonReport, visible: &HashSet<PersonId>) -> Value {
    let hidden_ahead = person
        .ahead
        .as_ref()
        .is_some_and(|item| !person_visible(&item.person_id, visible));
    let mut ahead = person.ahead.clone();
    if let Some(item) = ahead.as_mut()
        && hidden_ahead
    {
        "the next person".clone_into(&mut item.name);
        item.person_id.clear();
        item.them = None;
        item.you = None;
    }
    let mut body = json!({
        "run_id": document["run_id"].clone(),
        "from": document["from"],
        "to": document["to"],
        "compare_from": document["compare_from"],
        "compare_to": document["compare_to"],
        "experimental": document["report"]["experimental"],
        "show_ranks": document["report"]["show_ranks"],
        "normalization": document["report"]["normalization"],
        "scored": document["report"]["scored"],
        "median": shown_optional(document["report"]["show_ranks"].as_bool().unwrap_or(true), document["report"]["median"].clone()),
        "bands": document["report"]["bands"],
        "person": person_body(
            person,
            ahead.as_ref(),
            document["report"]["show_ranks"].as_bool().unwrap_or(true),
        ),
    });
    // SAFETY: gap is the hidden score minus this score, and rank is that person's place.
    if hidden_ahead && let Some(item) = body["person"]["ahead"].as_object_mut() {
        item.insert("gap".to_owned(), Value::Null);
        item.insert("rank".to_owned(), Value::Null);
    }
    body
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
        "pillars": person.pillars,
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

fn person_visible(id: &str, visible: &HashSet<PersonId>) -> bool {
    PersonId::parse(id).is_some_and(|person| visible.contains(&person))
}

async fn service_authorization(state: &AppState) -> Result<String, CanonicalError> {
    let Some(service) = state.scoring_service() else {
        return Err(ScoringApiError::invalid_field(
            "service_token",
            "scoring has no service credential, so it cannot read the tenant".to_owned(),
        ));
    };
    service.bearer().await.map_err(|error| {
        tracing::error!(%error, "the scoring service token was not issued");
        ScoringApiError::internal()
    })
}

fn forwarded(headers: &HeaderMap) -> Result<&str, CanonicalError> {
    super::forwarded_authorization(headers)
        .ok_or_else(|| ScoringApiError::forbidden("the caller could not be identified"))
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

fn store_error(error: &StoreError) -> CanonicalError {
    tracing::error!(%error, "the scoring store failed");
    ScoringApiError::internal()
}

fn identity_error(error: &IdentityError) -> CanonicalError {
    if error.is_about_the_caller() {
        return ScoringApiError::forbidden("the caller could not be identified");
    }
    tracing::error!(%error, "the identity service refused a scoring read");
    ScoringApiError::internal()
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

    use super::register_routes;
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
            IdentityClient::admin(manager).with_strangers(&[stranger]),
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
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {MANAGER}"))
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
        let config = serde_json::json!({
            "notes": "",
            "experimental": true,
            "show_ranks": true,
            "normalization": "org_relative",
            "decomposition": "shapley",
            "winsor_low": 0,
            "winsor_high": 100,
            "min_factors": 1,
            "min_peers": 2,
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
        });
        let (status, _) = send(app.clone(), "PUT", "/v1/scoring/config", Some(config)).await;
        assert_eq!(status, StatusCode::OK);
        let (status, created) = send(
            app.clone(),
            "POST",
            "/v1/scoring/runs",
            Some(serde_json::json!({
                "from": "2026-06-06",
                "to": "2026-07-06",
                "compare_from": "2026-05-06",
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
        assert!(detail["person"]["ahead"]["gap"].is_number(), "{detail}");

        let (shown, neighbor) = send(
            app.clone(),
            "GET",
            &format!("/v1/scoring?person={INDIRECT}"),
            None,
        )
        .await;
        assert_eq!(shown, StatusCode::OK, "{neighbor}");
        assert_eq!(neighbor["person"]["ahead"]["name"], "the next person");
        assert!(neighbor["person"]["ahead"]["rank"].is_null(), "{neighbor}");
        assert!(neighbor["person"]["ahead"]["gap"].is_null(), "{neighbor}");
        assert!(neighbor["person"]["ahead"]["them"].is_null(), "{neighbor}");
    }
}
