use std::collections::BTreeMap;

use chrono::{DateTime, NaiveTime, TimeZone as _, Utc, Weekday};

use super::*;

fn utc(year: i32, month: u32, day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, 0, 0)
        .single()
        .unwrap_or_else(|| panic!("{year}-{month}-{day}T{hour} is one instant"))
}

fn range(token: &str) -> RequestedRange {
    RequestedRange::parse(token).unwrap_or_else(|error| panic!("`{token}` parses: {error}"))
}

fn resolve(token: &str, now: DateTime<Utc>) -> Window {
    range(token)
        .resolve(now)
        .unwrap_or_else(|error| panic!("`{token}` resolves: {error}"))
}

fn bounds(window: &Window) -> Bounds {
    match window {
        Window::Unwindowed => Bounds::Unbounded,
        Window::Requested { bounds, .. } => *bounds,
    }
}

fn cap(token: &str) -> MaximumRange {
    MaximumRange::parse(token).unwrap_or_else(|error| panic!("`{token}` parses: {error}"))
}

#[test]
fn supported_tokens_choose_their_distinct_window_and_grain() {
    let now = utc(2026, 9, 10, 15);
    let cases = [
        ("PDC", utc(2026, 9, 9, 0), utc(2026, 9, 10, 0), Grain::Hour),
        ("P7D", utc(2026, 9, 3, 15), now, Grain::Day),
        ("P30D", utc(2026, 8, 11, 15), now, Grain::Day),
        ("PMC", utc(2026, 8, 1, 0), utc(2026, 9, 1, 0), Grain::Day),
        ("PQC", utc(2026, 4, 1, 0), utc(2026, 7, 1, 0), Grain::Week),
        ("P1Y", utc(2025, 9, 10, 15), now, Grain::Month),
    ];

    for (token, from, to, grain) in cases {
        let resolved = resolve(token, now);

        assert_eq!(bounds(&resolved), Bounds::Finite { from, to }, "{token}");
        assert_eq!(resolved.grain(), Some(grain), "{token}");
    }
}

#[test]
fn a_previous_day_window_is_yesterday_by_the_clock_not_by_the_newest_row() {
    let resolved = resolve("PDC", utc(2026, 9, 14, 9));

    assert_eq!(
        bounds(&resolved),
        Bounds::Finite {
            from: utc(2026, 9, 13, 0),
            to: utc(2026, 9, 14, 0),
        }
    );
}

#[test]
fn a_rolling_window_ends_now_rather_than_at_the_newest_row() {
    let now = utc(2026, 9, 14, 9);

    let resolved = resolve("P7D", now);

    assert_eq!(
        bounds(&resolved),
        Bounds::Finite {
            from: utc(2026, 9, 7, 9),
            to: now,
        }
    );
}

#[test]
fn a_window_past_the_end_of_the_data_stays_empty_rather_than_sliding_back() {
    let newest_row = utc(2026, 9, 11, 5);

    let resolved = resolve("PDC", utc(2026, 9, 14, 9));

    let Bounds::Finite { from, .. } = bounds(&resolved) else {
        panic!("a previous-day window is finite");
    };
    assert!(
        from > newest_row,
        "the window starts after the newest row, so it selects nothing"
    );
}

#[test]
fn all_time_is_unbounded_but_month_bucketed() {
    let resolved = resolve("inf", utc(2026, 9, 10, 15));

    assert_eq!(bounds(&resolved), Bounds::Unbounded);
    assert_eq!(resolved.grain(), Some(Grain::Month));
}

#[test]
fn explicit_intervals_are_canonical_increasing_dates_with_span_grains() {
    let now = utc(2026, 9, 10, 15);
    let cases = [
        ("2026-09-01/2026-09-02", Grain::Hour),
        ("2026-08-01/2026-09-01", Grain::Day),
        ("2026-06-01/2026-09-01", Grain::Week),
        ("2026-01-01/2026-09-01", Grain::Month),
    ];

    for (token, grain) in cases {
        let resolved = resolve(token, now);
        assert_eq!(resolved.grain(), Some(grain), "{token}");
    }

    for invalid in [
        "P14D",
        "2026-09-01",
        "2026-09-01/2026-09-01",
        "2026-09-02/2026-09-01",
        "2026-02-30/2026-03-01",
        "2026-9-1/2026-09-02",
        "2026-09-01/2026-09-02/2026-09-03",
    ] {
        assert!(
            RequestedRange::parse(invalid).is_err(),
            "should reject {invalid}"
        );
    }
}

#[test]
fn maximum_ranges_accept_positive_days_months_and_years_only() {
    for valid in ["P1D", "P31D", "P1M", "P12M", "P1Y"] {
        assert!(MaximumRange::parse(valid).is_ok(), "should accept {valid}");
    }
    for invalid in [
        "",
        "P0D",
        "P-1D",
        "PT24H",
        "P1W",
        "P1.5D",
        "P999999999999999999999D",
    ] {
        assert!(
            MaximumRange::parse(invalid).is_err(),
            "should reject {invalid}"
        );
    }
}

#[test]
fn maximum_range_accepts_its_exact_boundary_and_rejects_wider_or_unbounded() {
    let now = utc(2026, 9, 10, 15);
    let month = cap("P1M");
    let exact = resolve("2026-02-01/2026-03-01", now);
    let wider = resolve("2026-01-31/2026-03-01", now);
    let unbounded = resolve("inf", now);

    assert!(month.allows(&exact));
    assert!(!month.allows(&wider));
    assert!(!month.allows(&unbounded));
}

#[test]
fn a_request_naming_no_range_asks_for_the_legacy_window() {
    let requested = WindowRequest::parse(None, None)
        .unwrap_or_else(|error| panic!("an empty request parses: {error}"));

    let window = requested
        .resolve(utc(2026, 9, 10, 15))
        .unwrap_or_else(|error| panic!("an empty request resolves: {error}"));

    assert_eq!(window, Window::legacy());
    assert!(matches!(window, Window::Unwindowed));
}

#[test]
fn a_request_that_wants_a_total_keeps_the_window_and_drops_the_bucket() {
    let now = utc(2026, 9, 10, 15);
    let requested = WindowRequest::parse(Some("P7D"), Some(false))
        .unwrap_or_else(|error| panic!("the request parses: {error}"));

    let window = requested
        .resolve(now)
        .unwrap_or_else(|error| panic!("the request resolves: {error}"));

    assert_eq!(
        bounds(&window),
        Bounds::Finite {
            from: utc(2026, 9, 3, 15),
            to: now,
        }
    );
    assert_eq!(window.grain(), None);
    assert!(matches!(window, Window::Requested { .. }));
}

#[test]
fn a_request_refuses_a_range_nobody_offers() {
    assert_eq!(
        WindowRequest::parse(Some("P14D"), None),
        Err(WindowError::Range("P14D".to_owned()))
    );
}

fn previous(token: Option<&str>, bucketed: Option<bool>) -> Result<WindowRequest, WindowError> {
    WindowRequest::parse(token, bucketed)
        .unwrap_or_else(|error| panic!("`{token:?}` parses: {error}"))
        .previous()
}

#[test]
fn a_previous_period_is_as_long_as_the_window_and_ends_where_it_begins() {
    let now = utc(2026, 9, 10, 15);
    let cases = [
        ("PDC", utc(2026, 9, 8, 0), utc(2026, 9, 9, 0)),
        ("P7D", utc(2026, 8, 27, 15), utc(2026, 9, 3, 15)),
        ("PMC", utc(2026, 7, 1, 0), utc(2026, 8, 1, 0)),
        (
            "2026-09-01/2026-09-04",
            utc(2026, 8, 29, 0),
            utc(2026, 9, 1, 0),
        ),
    ];

    for (token, from, to) in cases {
        let window = previous(Some(token), None)
            .and_then(|requested| requested.resolve(now))
            .unwrap_or_else(|error| panic!("`{token}` has a previous period: {error}"));

        assert_eq!(bounds(&window), Bounds::Finite { from, to }, "{token}");
        assert_eq!(window.grain(), resolve(token, now).grain(), "{token}");
    }
}

#[test]
fn a_previous_period_keeps_the_choice_to_answer_one_total() {
    let window = previous(Some("P7D"), Some(false))
        .and_then(|requested| requested.resolve(utc(2026, 9, 10, 15)))
        .unwrap_or_else(|error| panic!("the request resolves: {error}"));

    assert_eq!(window.grain(), None);
}

#[test]
fn a_previous_period_needs_a_bounded_range_to_move_back() {
    for token in [None, Some("inf")] {
        assert_eq!(
            previous(token, None),
            Err(WindowError::NoPreviousPeriod),
            "should refuse: {token:?}"
        );
    }
}

const RANGE_GRAINS: &str =
    include_str!("../../../../../../../frontend/src/lib/custom/range-grains.json");

const PINNED_NOW: &str = "2026-11-18T15:30:00Z";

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

#[derive(Debug, Deserialize)]
struct RangeGrains {
    presets: BTreeMap<String, String>,
    interval_days: Vec<IntervalGrain>,
}

#[derive(Debug, Deserialize)]
struct IntervalGrain {
    days: i64,
    grain: String,
}

fn grain_name(grain: Grain) -> &'static str {
    match grain {
        Grain::Hour => "hour",
        Grain::Day => "day",
        Grain::Week => "week",
        Grain::Month => "month",
    }
}

#[test]
fn the_browser_reads_the_grain_the_service_buckets_each_range_by() {
    let grains: RangeGrains = serde_json::from_str(RANGE_GRAINS)
        .unwrap_or_else(|error| panic!("range-grains.json parses: {error}"));

    for (token, grain) in &grains.presets {
        assert_eq!(grain_name(range(token).grain()), grain, "{token}");
    }

    let Some(widest) = grains.interval_days.last() else {
        panic!("range-grains.json lists interval grains");
    };
    for days in 1..=400 {
        let read = grains
            .interval_days
            .iter()
            .find(|edge| days <= edge.days)
            .unwrap_or(widest);
        assert_eq!(grain_name(grain_for_days(days)), read.grain, "{days} days");
    }
}
