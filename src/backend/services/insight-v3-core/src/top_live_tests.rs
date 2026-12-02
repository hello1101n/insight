use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::domain::query::metric_query::{MetricQuery, MetricRunner, People, TableEngine};
use crate::domain::query::time_window::{Window, WindowRequest};
use crate::window_live_tests::{execute, live_client};

const SCHEMA: &str = "(committed_at DateTime, repo String, author String, lines UInt32) \
                      ENGINE = MergeTree ORDER BY committed_at";
const COLUMNS: &str = "committed_at, repo, author, lines";

struct Stand {
    runner: MetricRunner,
    client: insight_clickhouse::Client,
    table: String,
}

async fn stand_or_skip(rows: &[(&str, &str, &str, u32)]) -> Option<Stand> {
    let client = live_client()?;
    let table = format!("top_{}", Uuid::now_v7().simple());
    execute(&client, &format!("CREATE TABLE {table} {SCHEMA}")).await;

    let values: Vec<String> = rows
        .iter()
        .map(|(day, repo, author, lines)| {
            format!("('{day} 12:00:00', '{repo}', '{author}', {lines})")
        })
        .collect();
    execute(
        &client,
        &format!(
            "INSERT INTO {table} ({COLUMNS}) VALUES {}",
            values.join(", ")
        ),
    )
    .await;

    Some(Stand {
        runner: MetricRunner::new(
            insight_clickhouse::Client::new(client.config().clone()),
            People::new("identity"),
        ),
        client,
        table,
    })
}

impl Stand {
    async fn rows(&self, body: &Value, window: &Window) -> Vec<Vec<String>> {
        let mut body = body.clone();
        body["table"] = Value::String(self.table.clone());
        body["time"] = json!({ "column": "committed_at" });
        let metric: MetricQuery = serde_json::from_value(body)
            .unwrap_or_else(|error| panic!("the fixture metric parses: {error}"));

        let compiled = metric
            .compile_window(self.runner.people(), window, TableEngine::MergeTree, None)
            .unwrap_or_else(|error| panic!("the metric compiles: {error}"));
        let result = self
            .runner
            .run(&compiled)
            .await
            .unwrap_or_else(|error| panic!("the metric runs: {error}"));

        result
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| match cell {
                        Value::String(text) => text.clone(),
                        Value::Null => "null".to_owned(),
                        value => value.to_string(),
                    })
                    .collect()
            })
            .collect()
    }

    async fn drop_table(&self) {
        execute(
            &self.client,
            &format!("DROP TABLE IF EXISTS {}", self.table),
        )
        .await;
    }
}

fn whole() -> Window {
    Window::legacy()
}

fn daily(range: &str) -> Window {
    WindowRequest::parse(Some(range), Some(true))
        .unwrap_or_else(|error| panic!("`{range}` parses: {error}"))
        .resolve(Utc::now())
        .unwrap_or_else(|error| panic!("`{range}` resolves: {error}"))
}

fn table(expected: &[&[&str]]) -> Vec<Vec<String>> {
    expected
        .iter()
        .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
        .collect()
}

fn lines_per_repo(top: &Value) -> Value {
    json!({
        "fields": [
            { "column": "repo", "type": "string", "as_name": "repo" },
            { "column": "lines", "type": "int", "agg": "sum", "as_name": "total" },
            { "agg": "count", "type": "int", "as_name": "commits" },
            { "column": "lines", "type": "int", "agg": "max", "as_name": "largest" },
            { "type": "float", "as_name": "per_commit", "divide": ["total", "commits"] }
        ],
        "group_by": ["repo"],
        "top": top
    })
}

#[tokio::test]
async fn the_top_three_and_the_rest_add_up_to_the_total() {
    let Some(stand) = stand_or_skip(&[
        ("2026-09-01", "alpha", "ann", 50),
        ("2026-09-01", "alpha", "ann", 30),
        ("2026-09-01", "beta", "ann", 60),
        ("2026-09-01", "gamma", "ann", 40),
        ("2026-09-01", "delta", "ann", 20),
        ("2026-09-01", "delta", "ann", 4),
        ("2026-09-01", "epsilon", "ann", 6),
    ])
    .await
    else {
        return;
    };

    let rows = stand
        .rows(
            &lines_per_repo(&json!({ "by": "total", "n": 3, "other": true })),
            &whole(),
        )
        .await;

    assert_eq!(
        rows,
        table(&[
            &["alpha", "80", "2", "50", "40"],
            &["beta", "60", "1", "60", "60"],
            &["gamma", "40", "1", "40", "40"],
            &["Other", "30", "3", "20", "10"],
        ]),
        "the rest is one row whose count and sum add up, whose max is the largest, and whose \
         divide is taken again from the folded parts"
    );

    stand.drop_table().await;
}

#[tokio::test]
async fn groups_with_the_same_total_rank_by_their_name() {
    let Some(stand) = stand_or_skip(&[
        ("2026-09-01", "cedar", "ann", 10),
        ("2026-09-01", "birch", "ann", 10),
        ("2026-09-01", "aspen", "ann", 10),
        ("2026-09-01", "dogwood", "ann", 10),
    ])
    .await
    else {
        return;
    };
    let metric = json!({
        "fields": [
            { "column": "repo", "type": "string", "as_name": "repo" },
            { "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }
        ],
        "group_by": ["repo"],
        "top": { "by": "lines", "n": 2, "other": "Rest" }
    });

    let rows = stand.rows(&metric, &whole()).await;

    assert_eq!(
        rows,
        table(&[&["aspen", "10"], &["birch", "10"], &["Rest", "20"]])
    );

    stand.drop_table().await;
}

#[tokio::test]
async fn every_series_keeps_the_groups_that_rank_highest_across_all_series() {
    let Some(stand) = stand_or_skip(&[
        ("2026-09-01", "alpha", "ann", 100),
        ("2026-09-01", "alpha", "bob", 1),
        ("2026-09-01", "beta", "ann", 40),
        ("2026-09-01", "beta", "bob", 40),
        ("2026-09-01", "gamma", "bob", 60),
    ])
    .await
    else {
        return;
    };
    let metric = json!({
        "fields": [
            { "column": "repo", "type": "string", "as_name": "repo" },
            { "column": "author", "type": "string", "as_name": "author" },
            { "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }
        ],
        "group_by": ["repo", "author"],
        "top": { "by": "lines", "n": 2, "other": true }
    });

    let rows = stand.rows(&metric, &whole()).await;

    assert_eq!(
        rows,
        table(&[
            &["alpha", "ann", "100"],
            &["alpha", "bob", "1"],
            &["beta", "ann", "40"],
            &["beta", "bob", "40"],
            &["Other", "bob", "60"],
        ]),
        "gamma leads bob's series but not the total, so it folds in every series"
    );

    stand.drop_table().await;
}

#[tokio::test]
async fn every_bucket_keeps_the_groups_that_rank_highest_over_the_whole_window() {
    let Some(stand) = stand_or_skip(&[
        ("2026-09-01", "alpha", "ann", 90),
        ("2026-09-01", "beta", "ann", 25),
        ("2026-09-01", "gamma", "ann", 5),
        ("2026-09-02", "alpha", "ann", 10),
        ("2026-09-02", "beta", "ann", 5),
        ("2026-09-02", "gamma", "ann", 30),
    ])
    .await
    else {
        return;
    };
    let metric = json!({
        "fields": [
            { "column": "repo", "type": "string", "as_name": "repo" },
            { "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }
        ],
        "group_by": ["repo"],
        "top": { "by": "lines", "n": 2, "other": true }
    });

    let rows = stand.rows(&metric, &daily("2026-09-01/2026-09-03")).await;

    assert_eq!(
        rows,
        table(&[
            &["2026-09-01 00:00:00", "alpha", "90"],
            &["2026-09-01 00:00:00", "gamma", "5"],
            &["2026-09-01 00:00:00", "Other", "25"],
            &["2026-09-02 00:00:00", "alpha", "10"],
            &["2026-09-02 00:00:00", "gamma", "30"],
            &["2026-09-02 00:00:00", "Other", "5"],
        ]),
        "gamma ranks second over the window, so beta folds on both days although it beats \
         gamma on the first"
    );

    stand.drop_table().await;
}

#[tokio::test]
async fn no_rest_group_appears_when_the_top_holds_every_group() {
    let Some(stand) = stand_or_skip(&[
        ("2026-09-01", "alpha", "ann", 5),
        ("2026-09-01", "beta", "ann", 7),
    ])
    .await
    else {
        return;
    };

    let rows = stand
        .rows(
            &lines_per_repo(&json!({ "by": "total", "n": 2, "other": true })),
            &whole(),
        )
        .await;

    assert_eq!(
        rows,
        table(&[
            &["beta", "7", "1", "7", "7"],
            &["alpha", "5", "1", "5", "5"],
        ])
    );

    stand.drop_table().await;
}

#[tokio::test]
async fn without_a_rest_group_the_groups_after_the_top_are_left_out() {
    let Some(stand) = stand_or_skip(&[
        ("2026-09-01", "alpha", "ann", 100),
        ("2026-09-01", "alpha", "bob", 1),
        ("2026-09-01", "beta", "ann", 40),
        ("2026-09-01", "beta", "bob", 40),
        ("2026-09-01", "gamma", "bob", 60),
    ])
    .await
    else {
        return;
    };
    let metric = json!({
        "fields": [
            { "column": "repo", "type": "string", "as_name": "repo" },
            { "column": "author", "type": "string", "as_name": "author" },
            { "column": "lines", "type": "int", "agg": "sum", "as_name": "total" },
            { "column": "lines", "type": "int", "agg": "avg", "as_name": "average" }
        ],
        "group_by": ["repo", "author"],
        "top": { "by": "total", "n": 2 }
    });

    let rows = stand.rows(&metric, &whole()).await;

    assert_eq!(
        rows,
        table(&[
            &["alpha", "ann", "100", "100"],
            &["alpha", "bob", "1", "1"],
            &["beta", "ann", "40", "40"],
            &["beta", "bob", "40", "40"],
        ])
    );

    stand.drop_table().await;
}
