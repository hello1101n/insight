use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use chrono::{TimeZone as _, Utc};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::api::AppState;
use crate::api::dashboard_widgets::register_routes;
use crate::chat::ChatClient;
use crate::domain::definition::{DefinitionId, DefinitionKind};
use crate::domain::query::metric_query::{MetricRunner, People};
use crate::store::definitions::memory::MemoryDefinitions;
use crate::store::identity::IdentityClient;

type Seen = Arc<Mutex<Vec<String>>>;

const BOARD: &str = "board";

struct Harness {
    router: Router,
    definitions: Arc<MemoryDefinitions>,
    seen: Seen,
}

async fn warehouse() -> (String, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| panic!("the warehouse must bind: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("the warehouse must have an address: {error}"));
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = seen.clone();
    let router = Router::new().route(
        "/",
        post(move |sql: String| {
            let recorded = recorded.clone();
            async move {
                if let Ok(mut recorded) = recorded.lock() {
                    recorded.push(sql);
                }
                let row = |team: &str| {
                    json!({
                        "team": team, "outcome": "pass", "total": "3",
                        "__drilldown_flag": 0, "__drilldown_key": team,
                        "__drilldown_tie0": team, "__drilldown_tie1": "pass", "__drilldown_tie2": "3"
                    })
                };
                Json(json!({ "meta": [], "data": [row("core"), row("web")] }))
            }
        }),
    );
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    (format!("http://{address}"), seen)
}

fn commits() -> Value {
    json!({
        "title": "Commits",
        "fields": [
            { "name": "team", "path": "team", "type": "string" },
            { "name": "outcome", "path": "outcome", "type": "string" },
            { "name": "lines", "path": "lines", "type": "int" },
            { "name": "occurred_at", "path": "occurred_at", "type": "datetime" }
        ]
    })
}

fn metrics() -> [(&'static str, Value); 4] {
    let count = json!({ "agg": "count", "type": "int", "as_name": "total" });
    let team = json!({ "field": "team", "type": "string", "as_name": "team" });
    let outcome = json!({ "field": "outcome", "type": "string", "as_name": "outcome" });
    [
        (
            "per-outcome",
            json!({
                "dataset": "commits",
                "fields": [team, outcome, count],
                "group_by": ["team", "outcome"]
            }),
        ),
        (
            "per-team",
            json!({ "dataset": "commits", "fields": [team, count], "group_by": ["team"] }),
        ),
        (
            "per-lines",
            json!({
                "dataset": "commits",
                "fields": [{ "field": "lines", "type": "int", "as_name": "lines" }, count],
                "group_by": ["lines"]
            }),
        ),
        (
            "per-day",
            json!({ "dataset": "commits", "time": { "field": "occurred_at" }, "fields": [count] }),
        ),
    ]
}

fn widgets() -> [(&'static str, Value); 5] {
    [
        (
            "by-team",
            json!({ "type": "bar", "metric": "per-outcome", "x": "team", "y": "total" }),
        ),
        (
            "stacked",
            json!({
                "type": "bar", "metric": "per-outcome", "x": "team", "y": "total", "series": "outcome"
            }),
        ),
        (
            "detailed",
            json!({
                "type": "bar", "metric": "per-outcome", "x": "team", "y": "total",
                "series": "outcome", "detail": "per-team"
            }),
        ),
        (
            "by-lines",
            json!({ "type": "bar", "metric": "per-lines", "x": "lines", "y": "total" }),
        ),
        (
            "daily",
            json!({ "type": "bar", "metric": "per-day", "x": "bucket", "y": "total" }),
        ),
    ]
}

impl Harness {
    async fn new(administrator: bool) -> Self {
        let (url, seen) = warehouse().await;
        let definitions = Arc::new(MemoryDefinitions::new());
        let state = Arc::new(AppState::new(
            MetricRunner::new(
                insight_clickhouse::Client::new(insight_clickhouse::Config::new(&url, "insight")),
                People::new("identity"),
            ),
            definitions.clone(),
            ChatClient::keyless(),
            IdentityClient::fixed(administrator),
            crate::api::Datasets::holding(&url, &[("commits", commits())]),
            crate::store::catalog::Catalog::fixed(Vec::new()),
        ));
        let openapi = toolkit::api::OpenApiRegistryImpl::new();
        let harness = Self {
            router: register_routes(Router::new(), &openapi, &state),
            definitions,
            seen,
        };
        harness.board().await;

        harness
    }

    async fn stored(&self, kind: DefinitionKind, id: &str, body: &Value) {
        let parsed =
            DefinitionId::parse(id).unwrap_or_else(|error| panic!("test id must parse: {error}"));
        self.definitions
            .seed(kind, &parsed, body)
            .await
            .unwrap_or_else(|error| panic!("the store must accept {id}: {error}"));
    }

    async fn board(&self) {
        for (id, body) in metrics() {
            self.stored(DefinitionKind::Metric, id, &body).await;
        }
        let mut items = Vec::new();
        for (id, body) in widgets() {
            self.stored(DefinitionKind::Widget, id, &body).await;
            items.push(json!({ "widget": id }));
        }
        self.stored(
            DefinitionKind::Dashboard,
            BOARD,
            &json!({ "title": "Board", "items": items }),
        )
        .await;
    }

    async fn drill(&self, widget: &str, asked: &Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method("POST")
            .uri(format!("/v1/dashboards/{BOARD}/widgets/{widget}/drilldown"))
            .header("content-type", "application/json")
            .body(Body::from(asked.to_string()))
            .unwrap_or_else(|error| panic!("test request must be valid: {error}"));
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .unwrap_or_else(|error| panic!("router must respond: {error}"));
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap_or_else(|error| panic!("response body must be readable: {error}"));

        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn reads(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap_or_else(|error| panic!("the recording must be readable: {error}"))
            .clone()
    }

    fn last_read(&self) -> String {
        self.reads().last().cloned().unwrap_or_default()
    }
}

fn narrowed(sql: &str) -> &str {
    let from = sql.rfind(") AS __m").unwrap_or_default();
    let to = sql.rfind(" ORDER BY ").unwrap_or(sql.len());
    &sql[from..to]
}

fn field_of(body: &Value) -> &str {
    body["context"]["field_violations"][0]["field"]
        .as_str()
        .unwrap_or_default()
}

fn millis(year: i32, month: u32, day: u32) -> i64 {
    Utc.with_ymd_and_hms(year, month, day, 0, 0, 0)
        .single()
        .unwrap_or_else(|| panic!("{year}-{month}-{day} is one instant"))
        .timestamp_millis()
}

#[tokio::test]
async fn a_point_narrows_the_rows_by_the_columns_its_widget_maps_each_role_to() {
    let harness = Harness::new(true).await;
    let cases = [
        (
            "a bar by its x",
            "by-team",
            json!({ "x": "core" }),
            ") AS __m WHERE toString(__m.`team`) = 'core'",
        ),
        (
            "a stacked segment by its x and its series",
            "stacked",
            json!({ "x": "core", "series": "pass" }),
            ") AS __m WHERE toString(__m.`team`) = 'core' AND toString(__m.`outcome`) = 'pass'",
        ),
        (
            "a bar for rows that hold no x",
            "by-team",
            json!({ "x": null }),
            ") AS __m WHERE isNull(__m.`team`)",
        ),
        (
            "a bar over a whole number",
            "by-lines",
            json!({ "x": 4 }),
            ") AS __m WHERE toInt64OrNull(toString(__m.`lines`)) = 4",
        ),
    ];

    for (case, widget, point, expected) in cases {
        let (status, body) = harness.drill(widget, &json!({ "point": point })).await;

        assert_eq!(status, StatusCode::OK, "{case}: {body}");
        assert_eq!(body["selection"]["point"], point, "{case}: {body}");
        assert_eq!(narrowed(&harness.last_read()), expected, "{case}");
    }
}

#[tokio::test]
async fn a_read_without_a_point_is_not_narrowed_and_names_no_point() {
    let harness = Harness::new(true).await;

    let (status, body) = harness.drill("stacked", &json!({})).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["selection"].get("point").is_none(), "{body}");
    assert_eq!(narrowed(&harness.last_read()), ") AS __m");
}

#[tokio::test]
async fn a_role_the_detail_metric_does_not_carry_is_dropped_and_left_out_of_the_answer() {
    let harness = Harness::new(true).await;

    let (status, body) = harness
        .drill(
            "detailed",
            &json!({ "point": { "x": "core", "series": "pass" } }),
        )
        .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["selection"]["point"], json!({ "x": "core" }), "{body}");
    assert_eq!(
        narrowed(&harness.last_read()),
        ") AS __m WHERE toString(__m.`team`) = 'core'"
    );
}

#[tokio::test]
async fn a_bucket_point_reads_one_bucket_of_the_board_range_and_no_more() {
    let harness = Harness::new(true).await;
    let cases = [
        (
            "a day of a two-week range",
            "2026-09-01/2026-09-15",
            "2026-09-03 00:00:00",
            millis(2026, 9, 3),
            millis(2026, 9, 4),
        ),
        (
            "a week that starts before the range",
            "2026-09-02/2026-11-01",
            "2026-08-31",
            millis(2026, 9, 2),
            millis(2026, 9, 7),
        ),
        (
            "a month of all time",
            "inf",
            "2026-09-01",
            millis(2026, 9, 1),
            millis(2026, 10, 1),
        ),
    ];

    for (case, range, bucket, from, to) in cases {
        let asked = json!({ "range": range, "bucket": true, "point": { "x": bucket } });

        let (status, body) = harness.drill("daily", &asked).await;

        assert_eq!(status, StatusCode::OK, "{case}: {body}");
        assert_eq!(body["selection"]["point"], json!({ "x": bucket }), "{case}");
        let sql = harness.last_read();
        assert!(
            sql.contains(&format!(">= fromUnixTimestamp64Milli({from}, 'UTC')")),
            "{case}: {sql}"
        );
        assert!(
            sql.contains(&format!("< fromUnixTimestamp64Milli({to}, 'UTC')")),
            "{case}: {sql}"
        );
    }
}

#[tokio::test]
async fn a_point_that_cannot_be_read_is_refused_by_its_role_before_any_read() {
    let harness = Harness::new(true).await;
    let cases = [
        (
            "text for a whole number",
            "by-lines",
            json!({ "point": { "x": "many" } }),
            "point.x",
        ),
        (
            "a fraction for a whole number",
            "by-lines",
            json!({ "point": { "x": 2.5 } }),
            "point.x",
        ),
        (
            "an object for text",
            "by-team",
            json!({ "point": { "x": { "column": "author", "value": "core" } } }),
            "point.x",
        ),
        (
            "a role the widget does not map",
            "by-team",
            json!({ "point": { "series": "pass" } }),
            "point.series",
        ),
        (
            "a column name in place of a role",
            "by-team",
            json!({ "point": { "author": "core" } }),
            "body",
        ),
        (
            "a bucket that is not a date",
            "daily",
            json!({ "range": "2026-09-01/2026-09-15", "bucket": true, "point": { "x": "soon" } }),
            "point.x",
        ),
        (
            "a bucket that starts no week",
            "daily",
            json!({ "range": "2026-09-02/2026-11-01", "bucket": true, "point": { "x": "2026-09-03" } }),
            "point.x",
        ),
        (
            "a bucket past the board range",
            "daily",
            json!({ "range": "2026-09-02/2026-11-01", "bucket": true, "point": { "x": "2026-11-02" } }),
            "point.x",
        ),
    ];

    for (case, widget, asked, field) in cases {
        let (status, body) = harness.drill(widget, &asked).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{case}: {body}");
        assert_eq!(field_of(&body), field, "{case}: {body}");
    }
    let reads = harness.reads();
    assert!(
        reads.iter().all(|sql| !sql.contains("__drilldown_flag")),
        "a refused point reads no rows: {reads:?}"
    );
}

#[tokio::test]
async fn the_next_page_keeps_the_point_and_its_cursor_refuses_a_wider_read() {
    let harness = Harness::new(true).await;
    let point = json!({ "x": "core", "series": "pass" });
    let (status, first) = harness
        .drill("stacked", &json!({ "limit": 1, "point": point }))
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let cursor = first["next_cursor"].clone();
    assert!(cursor.is_string(), "{first}");

    let (status, second) = harness
        .drill(
            "stacked",
            &json!({ "limit": 1, "point": point, "cursor": cursor }),
        )
        .await;

    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["selection"]["point"], point, "{second}");
    let sql = harness.last_read();
    assert!(
        narrowed(&sql).starts_with(
            ") AS __m WHERE toString(__m.`team`) = 'core' AND toString(__m.`outcome`) = 'pass' AND tuple("
        ),
        "{sql}"
    );

    for wider in [
        json!({ "limit": 1, "cursor": cursor }),
        json!({ "limit": 1, "cursor": cursor, "point": { "x": "core" } }),
    ] {
        let (status, body) = harness.drill("stacked", &wider).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{wider}: {body}");
        assert_eq!(field_of(&body), "cursor", "{wider}: {body}");
    }
}

#[tokio::test]
async fn a_point_does_not_change_who_may_read_the_rows_behind_a_widget() {
    for administrator in [true, false] {
        let harness = Harness::new(administrator).await;

        let (plain, _) = harness.drill("by-team", &json!({})).await;
        let (pointed, body) = harness
            .drill("by-team", &json!({ "point": { "x": "core" } }))
            .await;

        assert_eq!(pointed, plain, "administrator {administrator}: {body}");
    }
}
