use chrono::{DateTime, NaiveTime, Utc, Weekday};

use super::*;
use crate::domain::query::time_window::{RequestedRange, WindowRequest, moment};

const PINNED_NOW: &str = "2026-11-18T15:30:00Z";

fn resolve(token: &str, now: DateTime<Utc>) -> Window {
    RequestedRange::parse(token)
        .and_then(|range| range.resolve(now))
        .unwrap_or_else(|error| panic!("`{token}` resolves: {error}"))
}

fn at(text: &str) -> DateTime<Utc> {
    text.parse()
        .unwrap_or_else(|error| panic!("`{text}` is an instant: {error}"))
}

fn periods_at(window: &Window, now: DateTime<Utc>, buckets: &[&str]) -> Vec<Period> {
    let buckets: Vec<Option<DateTime<Utc>>> = buckets.iter().map(|bucket| moment(bucket)).collect();

    window
        .periods(now, &buckets)
        .unwrap_or_else(|| panic!("{window:?} lists its periods at {now}"))
}

fn starts_a_bucket(grain: Grain, instant: DateTime<Utc>) -> bool {
    let midnight = instant.time() == NaiveTime::MIN;
    match grain {
        Grain::Hour => instant.minute() == 0 && instant.second() == 0 && instant.nanosecond() == 0,
        Grain::Day => midnight,
        Grain::Week => midnight && instant.weekday() == Weekday::Mon,
        Grain::Month => midnight && instant.day() == 1,
    }
}

#[test]
fn a_period_is_complete_exactly_when_its_whole_bucket_is_inside_the_range() {
    let tokens = [
        "PDC",
        "P7D",
        "P30D",
        "PMC",
        "PQC",
        "P1Y",
        "2026-02-27/2026-02-28",
        "2026-09-01/2026-09-04",
        "2026-06-17/2026-09-01",
        "2025-11-15/2026-02-20",
    ];
    let nows = [
        PINNED_NOW,
        "2026-11-16T00:00:00Z",
        "2026-11-22T23:00:00Z",
        "2026-10-01T00:00:00Z",
        "2027-01-01T00:00:00Z",
        "2028-02-29T23:59:59.999Z",
        "2026-03-01T00:00:00.001Z",
    ];

    for token in tokens {
        for now in nows.map(at) {
            let window = resolve(token, now);
            let Window::Requested {
                bounds: Bounds::Finite { from, to },
                grain: Some(grain),
            } = window
            else {
                panic!("`{token}` resolves to a bounded, bucketed window");
            };
            let periods = periods_at(&window, now, &[]);
            let case = format!("{token} at {now}");

            let (Some(first), Some(last)) = (periods.first(), periods.last()) else {
                panic!("{case}: a bounded range has periods");
            };
            assert!(
                first.start <= from && from < first.end,
                "{case}: the first period holds the start"
            );
            assert!(
                last.start < to && to <= last.end,
                "{case}: the last period holds the end"
            );
            for pair in periods.windows(2) {
                assert_eq!(
                    pair[0].end, pair[1].start,
                    "{case}: the periods leave no gap"
                );
            }
            for period in &periods {
                assert!(
                    starts_a_bucket(grain, period.start) && starts_a_bucket(grain, period.end),
                    "{case}: {period:?} is one {grain:?} bucket"
                );
                assert_eq!(
                    period.complete,
                    from <= period.start && period.end <= to,
                    "{case}: {period:?}"
                );
            }
        }
    }
}

#[test]
fn each_range_has_its_complete_periods_at_a_pinned_now() {
    let now = at(PINNED_NOW);
    let cases = [
        (
            "PDC",
            24,
            "2026-11-17T00:00:00Z",
            "2026-11-18T00:00:00Z",
            24,
        ),
        ("P7D", 8, "2026-11-12T00:00:00Z", "2026-11-18T00:00:00Z", 6),
        (
            "P30D",
            31,
            "2026-10-20T00:00:00Z",
            "2026-11-18T00:00:00Z",
            29,
        ),
        (
            "PMC",
            31,
            "2026-10-01T00:00:00Z",
            "2026-11-01T00:00:00Z",
            31,
        ),
        (
            "PQC",
            14,
            "2026-07-06T00:00:00Z",
            "2026-09-28T00:00:00Z",
            12,
        ),
        (
            "P1Y",
            13,
            "2025-12-01T00:00:00Z",
            "2026-11-01T00:00:00Z",
            11,
        ),
        (
            "2026-10-01/2026-10-03",
            2,
            "2026-10-01T00:00:00Z",
            "2026-10-03T00:00:00Z",
            2,
        ),
    ];

    for (token, listed, first, last, complete) in cases {
        let periods = periods_at(&resolve(token, now), now, &[]);
        let whole: Vec<&Period> = periods.iter().filter(|period| period.complete).collect();

        assert_eq!(periods.len(), listed, "{token}");
        assert_eq!(whole.len(), complete, "{token}");
        assert_eq!(
            whole.first().map(|period| period.start),
            Some(at(first)),
            "{token}"
        );
        assert_eq!(
            whole.last().map(|period| period.end),
            Some(at(last)),
            "{token}"
        );
    }
}

#[test]
fn a_period_names_the_first_row_of_its_bucket() {
    let now = at(PINNED_NOW);
    let buckets = [
        "2026-11-12 00:00:00",
        "2026-11-12 00:00:00",
        "not a moment",
        "2026-11-17 00:00:00",
    ];

    let periods = periods_at(&resolve("P7D", now), now, &buckets);
    let rows: Vec<(DateTime<Utc>, usize)> = periods
        .iter()
        .filter_map(|period| Some((period.start, period.row?)))
        .collect();

    assert_eq!(
        rows,
        [
            (at("2026-11-12T00:00:00Z"), 0),
            (at("2026-11-17T00:00:00Z"), 3)
        ]
    );
}

#[test]
fn all_time_runs_from_the_bucket_of_the_earliest_row_up_to_now() {
    let now = at(PINNED_NOW);
    let all_time = resolve("inf", now);

    let periods = periods_at(&all_time, now, &["2026-10-01", "2026-08-01", "2026-11-01"]);
    let listed: Vec<(DateTime<Utc>, bool, Option<usize>)> = periods
        .iter()
        .map(|period| (period.start, period.complete, period.row))
        .collect();

    assert_eq!(
        listed,
        [
            (at("2026-08-01T00:00:00Z"), true, Some(1)),
            (at("2026-09-01T00:00:00Z"), true, None),
            (at("2026-10-01T00:00:00Z"), true, Some(0)),
            (at("2026-11-01T00:00:00Z"), false, Some(2)),
        ]
    );
    assert_eq!(periods_at(&all_time, now, &[]), [], "no rows, no periods");
}

#[test]
fn an_answer_with_more_periods_than_the_cap_lists_none() {
    let now = at(PINNED_NOW);
    let all_time = resolve("inf", now);
    let months = |count: usize| {
        let back = u32::try_from(count - 1).unwrap_or_else(|error| panic!("{count}: {error}"));
        let earliest = at("2026-11-01T00:00:00Z")
            .checked_sub_months(Months::new(back))
            .unwrap_or_else(|| panic!("{count} months back is a date"));
        all_time
            .periods(now, &[Some(earliest)])
            .map(|periods| periods.len())
    };

    assert_eq!(months(MAX_PERIODS), Some(MAX_PERIODS));
    assert_eq!(months(MAX_PERIODS + 1), None);
}

#[test]
fn a_total_and_a_run_without_a_range_list_no_periods() {
    let now = at(PINNED_NOW);
    let total = WindowRequest::parse(Some("P7D"), Some(false))
        .and_then(|requested| requested.resolve(now))
        .unwrap_or_else(|error| panic!("a total resolves: {error}"));

    assert_eq!(total.periods(now, &[]), None);
    assert_eq!(Window::legacy().periods(now, &[]), None);
}
