use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;

fn answered(rows: &[Value]) -> RunResult {
    RunResult {
        columns: vec![BUCKET_COLUMN.to_owned(), "runs".to_owned()],
        rows: rows
            .iter()
            .map(|row| row.as_array().cloned().unwrap_or_default())
            .collect(),
        percents: Vec::new(),
        units: BTreeMap::new(),
        undated: None,
        clock: None,
        periods: None,
        reached_limit: false,
    }
}

#[test]
fn an_answer_labels_a_bucket_that_starts_before_the_range_with_the_day_the_range_starts() {
    let now = DateTime::parse_from_rfc3339("2026-09-10T15:00:00Z")
        .unwrap_or_else(|error| panic!("the instant parses: {error}"))
        .to_utc();
    let cases = [
        (
            "P7D",
            Grain::Week,
            [json!(["2026-08-31 00:00:00", 1]), json!(["2026-09-07", 2])],
            [json!(["2026-09-03 00:00:00", 1]), json!(["2026-09-07", 2])],
        ),
        (
            "P30D",
            Grain::Month,
            [json!(["2026-08-01", 1]), json!(["2026-09-01 00:00:00", 2])],
            [json!(["2026-08-11", 1]), json!(["2026-09-01 00:00:00", 2])],
        ),
        (
            "P7D",
            Grain::Day,
            [
                json!(["2026-09-03 00:00:00", 1]),
                json!(["2026-09-04 00:00:00", 2]),
            ],
            [
                json!(["2026-09-03 00:00:00", 1]),
                json!(["2026-09-04 00:00:00", 2]),
            ],
        ),
    ];

    for (token, grain, rows, labelled) in cases {
        let window = WindowRequest::parse(Some(token), None)
            .and_then(|request| request.resolve(now))
            .unwrap_or_else(|error| panic!("`{token}` resolves: {error}"))
            .grained(Some(grain));
        let mut result = answered(&rows);

        label_opening_bucket(&window, &mut result);

        assert_eq!(
            result.rows,
            answered(&labelled).rows,
            "{token} by {grain:?}"
        );
    }
}
