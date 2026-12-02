use serde_json::{Value, json};

use crate::domain::query::metric_query::{
    CompiledQuery, FilterBind, MetricQuery, MetricQueryError, People, TableEngine,
};
use crate::domain::query::time_window::Window;

fn query(body: Value) -> MetricQuery {
    serde_json::from_value(body).unwrap_or_else(|error| panic!("the metric parses: {error}"))
}

fn compile(metric: &MetricQuery) -> Result<CompiledQuery, MetricQueryError> {
    metric.compile_window(
        &People::new("identity"),
        &Window::legacy(),
        TableEngine::MergeTree,
        None,
    )
}

fn per_repo(extra_fields: &[Value], top: &Value) -> MetricQuery {
    let mut fields = vec![
        json!({ "column": "repo", "type": "string", "as_name": "repo" }),
        json!({ "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }),
    ];
    fields.extend(extra_fields.iter().cloned());

    query(json!({
        "table": "commits",
        "fields": fields,
        "group_by": ["repo"],
        "top": top
    }))
}

#[test]
fn a_field_that_does_not_fold_is_refused_only_when_the_rest_folds_into_one_group() {
    let unfolding = [
        json!({ "column": "hours", "type": "float", "agg": "avg", "as_name": "hours" }),
        json!({
            "column": "author", "type": "string", "agg": "count_distinct", "as_name": "authors"
        }),
        json!({
            "column": "hours", "type": "float", "agg": "percentile", "p": 0.5,
            "as_name": "median_hours"
        }),
    ];

    for field in unfolding {
        let name = field["as_name"].as_str().unwrap_or_default().to_owned();

        let folded = compile(&per_repo(
            std::slice::from_ref(&field),
            &json!({ "by": "lines", "n": 3, "other": true }),
        ));
        let dropped = compile(&per_repo(
            &[field],
            &json!({ "by": "lines", "n": 3, "other": false }),
        ));

        assert!(
            matches!(&folded, Err(MetricQueryError::TopUnfolded(refused)) if *refused == name),
            "the rest of `{name}` is not calculated from the values of its groups: {folded:?}"
        );
        assert!(
            dropped.is_ok(),
            "`{name}` without the rest group: {dropped:?}"
        );
    }
}

#[test]
fn every_field_that_folds_is_accepted_beside_the_rest_group() {
    let folding = [
        json!({ "agg": "count", "type": "int", "as_name": "commits" }),
        json!({ "column": "hours", "type": "float", "agg": "min", "as_name": "fastest" }),
        json!({ "column": "hours", "type": "float", "agg": "max", "as_name": "slowest" }),
        json!({ "type": "float", "as_name": "lines_per_commit", "divide": ["lines", "commits"] }),
    ];

    let compiled = compile(&per_repo(
        &folding,
        &json!({ "by": "lines", "n": 3, "other": true }),
    ));

    assert!(compiled.is_ok(), "{compiled:?}");
}

#[test]
fn only_a_count_or_a_sum_ranks_the_groups() {
    let unranking = [
        json!({ "column": "hours", "type": "float", "agg": "avg", "as_name": "hours" }),
        json!({
            "column": "author", "type": "string", "agg": "count_distinct", "as_name": "authors"
        }),
        json!({
            "column": "hours", "type": "float", "agg": "percentile", "p": 0.5,
            "as_name": "median_hours"
        }),
    ];

    for by in ["hours", "authors", "median_hours", "repo", "missing"] {
        let compiled = compile(&per_repo(&unranking, &json!({ "by": by, "n": 3 })));

        assert!(
            matches!(&compiled, Err(MetricQueryError::TopBy(name)) if name == by),
            "should refuse to rank by `{by}`: {compiled:?}"
        );
    }
}

#[test]
fn a_metric_needs_a_group_other_than_the_bucket_to_rank() {
    for group_by in [json!([]), json!(["bucket"])] {
        let metric = query(json!({
            "table": "commits",
            "time": { "column": "committed_at" },
            "fields": [{ "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }],
            "group_by": group_by,
            "top": { "by": "lines", "n": 3 }
        }));

        let compiled = compile(&metric);

        assert!(
            matches!(compiled, Err(MetricQueryError::TopUngrouped)),
            "should refuse group_by {group_by}: {compiled:?}"
        );
    }
}

#[test]
fn a_numeric_group_cannot_fold_into_a_named_group() {
    let by_year = |other: bool| {
        query(json!({
            "table": "commits",
            "fields": [
                { "column": "year", "type": "int", "as_name": "year" },
                { "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }
            ],
            "group_by": ["year"],
            "top": { "by": "lines", "n": 3, "other": other }
        }))
    };

    let folded = compile(&by_year(true));
    let dropped = compile(&by_year(false));

    assert!(
        matches!(&folded, Err(MetricQueryError::TopOtherOfNonText(name)) if name == "year"),
        "{folded:?}"
    );
    assert!(dropped.is_ok(), "{dropped:?}");
}

#[test]
fn the_name_of_the_folded_group_is_bound_and_never_spliced_into_the_sql() {
    let label = "Rest' OR 1 = 1 --";
    let compiled = compile(&per_repo(
        &[],
        &json!({ "by": "lines", "n": 3, "other": label }),
    ))
    .unwrap_or_else(|error| panic!("the metric compiles: {error}"));

    assert!(!compiled.sql().contains("Rest"), "{}", compiled.sql());
    assert!(
        matches!(compiled.binds().first(), Some(FilterBind::Str(bound)) if bound == label),
        "the first placeholder of the text takes the name: {:?}",
        compiled.binds()
    );
}

#[test]
fn an_authored_limit_still_cuts_the_ranked_rows() {
    let limited = query(json!({
        "table": "commits",
        "fields": [
            { "column": "repo", "type": "string", "as_name": "repo" },
            { "column": "lines", "type": "int", "agg": "sum", "as_name": "lines" }
        ],
        "group_by": ["repo"],
        "limit": 2,
        "top": { "by": "lines", "n": 3, "other": true }
    }));
    let unlimited = per_repo(&[], &json!({ "by": "lines", "n": 3, "other": true }));

    let limited_sql = compile(&limited)
        .unwrap_or_else(|error| panic!("the metric compiles: {error}"))
        .sql()
        .to_owned();
    let unlimited_sql = compile(&unlimited)
        .unwrap_or_else(|error| panic!("the metric compiles: {error}"))
        .sql()
        .to_owned();

    assert!(limited_sql.ends_with(" LIMIT 2"), "{limited_sql}");
    assert!(unlimited_sql.ends_with(" LIMIT 1000"), "{unlimited_sql}");
}

#[test]
fn top_takes_a_positive_count_and_a_short_name_and_nothing_else() {
    let refused = [
        json!({ "by": "lines", "n": 0 }),
        json!({ "by": "lines", "n": -1 }),
        json!({ "by": "lines", "n": 3, "other": "" }),
        json!({ "by": "lines", "n": 3, "other": "  " }),
        json!({ "by": "lines", "n": 3, "other": "x".repeat(65) }),
        json!({ "by": "lines", "n": 3, "other": 1 }),
        json!({ "by": "lines", "n": 3, "rest": true }),
        json!({ "n": 3 }),
    ];

    for top in refused {
        let parsed = serde_json::from_value::<MetricQuery>(json!({
            "table": "commits",
            "fields": [{ "column": "repo", "type": "string", "as_name": "repo" }],
            "group_by": ["repo"],
            "top": top
        }));

        assert!(parsed.is_err(), "should refuse: {top}");
    }
}
