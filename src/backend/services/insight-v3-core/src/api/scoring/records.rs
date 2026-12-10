use std::sync::Arc;

use authenticator_sdk::Bearer;
use axum::Json;
use axum::extract::{Extension, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use toolkit_canonical_errors::CanonicalError;

use super::{
    ANALYTICS_TIMEOUT, Internal as _, RecordsTarget, ScoringApiError, asked_person, caller,
    inclusive_end, optional_role, published_run, records_target, require_visible, score_window,
    share_error, visible_people,
};
use crate::api::AppState;
use crate::api::errors::ApiErrors as _;
use crate::api::metric_drilldown::REBUILT;
use crate::domain::access::PersonId;
use crate::domain::definition::DefinitionId;
use crate::domain::drilldown::{DrilldownError, Records};
use crate::domain::scoring::MetricSource;
use crate::domain::scoring::records::{RecordQuery, ScoreRecord, Search, from_fields};

const DEFAULT_PAGE_ROWS: usize = 50;
const MAX_PAGE_ROWS: usize = 100;

#[derive(Debug, Deserialize)]
pub(super) struct RecordsQuery {
    person: String,
    metric: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Debug)]
struct SourcePage {
    records: Vec<ScoreRecord>,
    next_cursor: Option<String>,
}

#[derive(Debug)]
struct PageRead<'a> {
    person: &'a PersonId,
    search: &'a Search,
    cursor: Option<String>,
    limit: usize,
}

pub(super) async fn read_metric_records(
    Extension(state): Extension<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<RecordsQuery>,
) -> Result<Response, CanonicalError> {
    let (person, target) = visible_target(&state, &headers, &query).await?;
    let person_id = person.to_string();
    let search = Search::parse(query.q.as_deref())
        .map_err(|error| ScoringApiError::invalid_field("q", error.to_string()))?;
    let asked = RecordQuery {
        person: &person_id,
        metric: &query.metric,
        role: Some(target.role),
        from: target.from,
        to: target.to,
        search: &search,
    };
    let read = PageRead {
        person: &person,
        search: &search,
        cursor: asked
            .source_cursor(query.cursor.as_deref())
            .map_err(|error| ScoringApiError::invalid_field("cursor", error.to_string()))?,
        limit: query
            .limit
            .unwrap_or(DEFAULT_PAGE_ROWS)
            .clamp(1, MAX_PAGE_ROWS),
    };

    let page = source_page(&state, &headers, &target, &read).await?;
    let next_cursor = asked.next_cursor(page.next_cursor);

    Ok(Json(records_body(&page.records, next_cursor.as_deref())).into_response())
}

async fn visible_target(
    state: &AppState,
    headers: &HeaderMap,
    query: &RecordsQuery,
) -> Result<(PersonId, RecordsTarget), CanonicalError> {
    let _caller = caller(state, headers).await?;
    let (_, prepared) = published_run(state).await?;
    let person = asked_person(&query.person)?;
    let selected = optional_role(query.role.as_deref())?;
    let visible = visible_people(state, headers, std::slice::from_ref(&person.to_string())).await?;
    require_visible(&person, &visible, &prepared.roster)?;
    let target = records_target(state, prepared, &person, selected, &query.metric).await?;

    Ok((person, target))
}

fn records_body(records: &[ScoreRecord], next_cursor: Option<&str>) -> Value {
    let records: Vec<Value> = records
        .iter()
        .map(|record| {
            json!({
                "ref": record.reference,
                "title": record.title,
                "date": record.date.format("%Y-%m-%d").to_string(),
            })
        })
        .collect();

    json!({
        "records": records,
        "next_cursor": next_cursor,
    })
}

async fn source_page(
    state: &AppState,
    headers: &HeaderMap,
    target: &RecordsTarget,
    read: &PageRead<'_>,
) -> Result<SourcePage, CanonicalError> {
    match &target.source {
        MetricSource::Builtin { metric_key } => {
            builtin_page(state, headers, metric_key, target, read).await
        }
        MetricSource::Personal { metric_id } => {
            personal_page(state, headers, metric_id, target, read).await
        }
    }
}

fn drilldown_request(
    metric_key: &str,
    target: &RecordsTarget,
    read: &PageRead<'_>,
) -> Result<Value, CanonicalError> {
    let last_day = inclusive_end(&target.to.format("%Y-%m-%d").to_string())?;
    let mut body = json!({
        "metric_key": metric_key,
        "entity": { "type": "person", "id": read.person.to_string() },
        "period": { "from": target.from.format("%Y-%m-%d").to_string(), "to": last_day },
        "sort": { "key": "date", "direction": "desc" },
        "limit": read.limit,
    });
    if let Some(search) = read.search.text() {
        body["search"] = json!(search);
    }
    if let Some(cursor) = &read.cursor {
        body["cursor"] = json!(cursor);
    }

    Ok(body)
}

async fn builtin_page(
    state: &AppState,
    headers: &HeaderMap,
    metric_key: &str,
    target: &RecordsTarget,
    read: &PageRead<'_>,
) -> Result<SourcePage, CanonicalError> {
    let base = state.analytics_url();
    if base.is_empty() {
        tracing::error!("analytics_url is empty, so the metric records cannot be read");
        return Err(CanonicalError::internal(
            "analytics_url is empty, so the metric records cannot be read",
        )
        .create());
    }
    let bearer = Bearer::forwarded(headers)?;
    let client_failed = |error: &dyn std::fmt::Display| {
        tracing::error!(%error, "The analytics client build failed. The read stops.");
        ScoringApiError::internal()
    };
    let http = insight_http_client::client_builder()
        .map_err(|error| client_failed(&error))?
        .timeout(ANALYTICS_TIMEOUT)
        .build()
        .map_err(|error| client_failed(&error))?;

    let response = http
        .post(format!("{base}/v1/metric-drilldown"))
        .header(axum::http::header::AUTHORIZATION, bearer.header_value())
        .json(&drilldown_request(metric_key, target, read)?)
        .send()
        .await
        .map_err(|error| {
            tracing::error!(%error, "The analytics drilldown did not connect. The read stops.");
            ScoringApiError::internal()
        })?;
    if response.status() == StatusCode::BAD_REQUEST && read.cursor.is_some() {
        return Err(ScoringApiError::invalid_field(
            "cursor",
            "the cursor does not continue these records".to_owned(),
        ));
    }
    if !response.status().is_success() {
        tracing::error!(status = %response.status(), "Analytics refused the metric records. The read stops.");
        return Err(ScoringApiError::internal());
    }
    let answer: Value = response.json().await.map_err(|error| {
        tracing::error!(%error, "The analytics drilldown was not JSON. The read stops.");
        ScoringApiError::internal()
    })?;

    Ok(SourcePage {
        records: answer["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| from_fields(row["values"].as_object()?))
            .collect(),
        next_cursor: answer["next_cursor"].as_str().map(str::to_owned),
    })
}

async fn personal_page(
    state: &AppState,
    headers: &HeaderMap,
    metric_id: &str,
    target: &RecordsTarget,
    read: &PageRead<'_>,
) -> Result<SourcePage, CanonicalError> {
    let not_in_formula =
        || ScoringApiError::missing("metric", "that metric is not in the formula".to_owned());
    let caller = caller(state, headers).await?;
    let id = DefinitionId::parse(metric_id).map_err(|_| not_in_formula())?;
    let stored = state
        .personal_metrics(caller)
        .scoring_metrics(std::slice::from_ref(&id))
        .await
        .map_err(|error| share_error(&error))?
        .into_iter()
        .next()
        .ok_or_else(not_in_formula)?;
    let asked = personal_request(target, read)?;

    let page = state
        .drilldowns()
        .records(&stored, &asked)
        .await
        .map_err(|error| personal_page_error(&error))?;

    Ok(SourcePage {
        records: page
            .rows
            .iter()
            .filter_map(|row| from_fields(&row.values))
            .collect(),
        next_cursor: page.next_cursor,
    })
}

fn personal_request(
    target: &RecordsTarget,
    read: &PageRead<'_>,
) -> Result<Records, CanonicalError> {
    Ok(Records {
        person: *read.person,
        window: score_window(
            &target.from.format("%Y-%m-%d").to_string(),
            &target.to.format("%Y-%m-%d").to_string(),
        )?,
        search: read.search.text().map(str::to_owned),
        cursor: read.cursor.clone(),
        limit: read.limit,
    })
}

fn personal_page_error(error: &DrilldownError) -> CanonicalError {
    let said = error.to_string();

    match error {
        DrilldownError::Cursor(_) => ScoringApiError::invalid_field("cursor", said),
        DrilldownError::Rebuilt => ScoringApiError::failed_precondition()
            .with_precondition_violation("metric source", REBUILT, "SOURCE_REBUILT")
            .create(),
        DrilldownError::Custom(_)
        | DrilldownError::Sort(_)
        | DrilldownError::PageSize
        | DrilldownError::Reserved(_)
        | DrilldownError::Point(_) => {
            tracing::error!(
                said,
                "The personal metric record read failed. The read stops."
            );
            ScoringApiError::internal()
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use uuid::Uuid;

    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .unwrap_or_else(|error| panic!("`{text}` is a day: {error}"))
    }

    #[test]
    fn a_personal_records_page_asks_for_the_search_the_cursor_and_the_run_window() {
        let person = PersonId::parse("00000000-0000-4000-8000-000000000001")
            .unwrap_or_else(|| panic!("the id parses"));
        let search =
            Search::parse(Some(" First ")).unwrap_or_else(|error| panic!("it parses: {error}"));
        let target = RecordsTarget {
            role: Uuid::nil(),
            source: MetricSource::Personal {
                metric_id: "lines_merged".to_owned(),
            },
            from: day("2026-09-01"),
            to: day("2026-09-08"),
        };
        let read = PageRead {
            person: &person,
            search: &search,
            cursor: Some("after-1".to_owned()),
            limit: 25,
        };

        let asked =
            personal_request(&target, &read).unwrap_or_else(|error| panic!("it builds: {error:?}"));

        assert_eq!(asked.person, person);
        assert_eq!(asked.search.as_deref(), Some("First"));
        assert_eq!(asked.cursor.as_deref(), Some("after-1"));
        assert_eq!(asked.limit, 25);
        assert_eq!(
            asked.window,
            score_window("2026-09-01", "2026-09-08")
                .unwrap_or_else(|error| panic!("the window resolves: {error:?}"))
        );
    }
}
