use std::collections::BTreeMap;

use serde_json::json;

use super::assemble::{RawValue, RosterPerson, assemble};
use super::calculate::{score, view_for};
use super::{
    Band, ContextMetric, ContextSource, Decomposition, Direction, Factor, FactorSource,
    InputPerson, Normalization, Pillar, ScoringConfig, ValueFormat,
};

fn person(id: &str, factors: &[(&str, f64)]) -> InputPerson {
    InputPerson {
        id: id.to_owned(),
        name: id.to_owned(),
        factors: factors
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value))
            .collect(),
        context: BTreeMap::new(),
    }
}

fn one_factor(min_peers: u32, winsor_high: u8) -> ScoringConfig {
    ScoringConfig {
        notes: String::new(),
        scoring_version: None,
        show_ranks: true,
        normalization: Normalization::OrgRelative,
        decomposition: Decomposition::Shapley,
        winsor_low: 0,
        winsor_high,
        min_factors: 1,
        min_peers,
        bands: vec![
            Band {
                id: "building".to_owned(),
                label: "Building".to_owned(),
                min: 0,
            },
            Band {
                id: "developing".to_owned(),
                label: "Developing".to_owned(),
                min: 30,
            },
            Band {
                id: "solid".to_owned(),
                label: "Solid".to_owned(),
                min: 50,
            },
            Band {
                id: "strong".to_owned(),
                label: "Strong".to_owned(),
                min: 70,
            },
        ],
        pillars: vec![Pillar {
            id: "only".to_owned(),
            label: "Only".to_owned(),
            weight: 100,
            factors: vec![Factor {
                id: "value".to_owned(),
                label: "Value".to_owned(),
                source: FactorSource::Builtin {
                    metric_key: "git.commits".to_owned(),
                },
                direction: Direction::HigherIsBetter,
                weight: 100,
                unit: None,
            }],
        }],
        context: Vec::new(),
    }
}

#[test]
fn the_default_config_is_saved_as_written() {
    let config = super::default_config();
    let weights: u32 = config
        .pillars
        .iter()
        .map(|pillar| u32::from(pillar.weight))
        .sum();

    assert_eq!(weights, 100, "pillar weights sum to 100");
    assert_eq!(
        config
            .pillars
            .iter()
            .map(|pillar| pillar.id.as_str())
            .collect::<Vec<_>>(),
        ["delivery", "quality", "engagement"]
    );
    assert!(super::ScoringConfig::parse(serde_json::to_value(&config).unwrap_or_default()).is_ok());
}

#[test]
fn the_default_config_weighs_its_pillars_equally() {
    let config = super::default_config();
    let weights: Vec<u16> = config.pillars.iter().map(|pillar| pillar.weight).collect();

    assert_eq!(weights, [34, 33, 33]);
}

#[test]
fn the_default_config_scores_the_engineer_metrics() {
    let config = super::default_config();
    let factors: Vec<(&str, &str, Direction, u16)> = config
        .pillars
        .iter()
        .flat_map(|pillar| {
            pillar.factors.iter().map(move |factor| {
                let FactorSource::Builtin { metric_key } = &factor.source else {
                    panic!("{} is a built-in metric", factor.id);
                };
                (
                    pillar.id.as_str(),
                    metric_key.as_str(),
                    factor.direction,
                    factor.weight,
                )
            })
        })
        .collect();

    assert_eq!(
        factors,
        [
            (
                "delivery",
                "tasks.closed_task",
                Direction::HigherIsBetter,
                34
            ),
            (
                "delivery",
                "tasks.bugs_fixed",
                Direction::HigherIsBetter,
                33
            ),
            (
                "delivery",
                "git.default_branch_prs_merged",
                Direction::HigherIsBetter,
                33
            ),
            (
                "quality",
                "git.default_branch_merge_rate",
                Direction::HigherIsBetter,
                25
            ),
            (
                "quality",
                "tasks.stale_in_progress",
                Direction::LowerIsBetter,
                25
            ),
            ("quality", "tasks.reopen_rate", Direction::LowerIsBetter, 50),
            (
                "engagement",
                "git.reviews_performed",
                Direction::HigherIsBetter,
                40
            ),
            (
                "engagement",
                "git.pr_comments_on_others",
                Direction::HigherIsBetter,
                50
            ),
            (
                "engagement",
                "tasks.logged_hours",
                Direction::HigherIsBetter,
                5
            ),
            ("engagement", "ai.active_days", Direction::HigherIsBetter, 5),
        ]
    );
}

#[test]
fn a_config_rejects_weights_that_do_not_sum_to_100() {
    let mut config = one_factor(2, 100);
    config.pillars[0].weight = 40;
    let value = serde_json::to_value(config).unwrap_or_default();

    let Err(error) = ScoringConfig::parse(value) else {
        panic!("the config should be refused");
    };

    assert!(
        error.to_string().contains("pillar weights"),
        "should name the weights: {error}"
    );
}

#[test]
fn a_missing_factor_is_not_stored_as_zero() {
    let config = one_factor(2, 100);
    let roster = vec![
        RosterPerson {
            id: "a".to_owned(),
            name: "Ada".to_owned(),
        },
        RosterPerson {
            id: "b".to_owned(),
            name: "  ".to_owned(),
        },
    ];
    let values = vec![RawValue {
        person: "a".to_owned(),
        key: "builtin:git.commits".to_owned(),
        value: 4.0,
    }];

    let people = assemble(&config, &roster, &values);

    assert_eq!(people[0].factors.get("value"), Some(&4.0));
    assert!(
        !people[1].factors.contains_key("value"),
        "a gap stays a gap"
    );
    assert_eq!(people[1].name, "b");
}

#[test]
fn a_personal_metric_is_a_factor() {
    let mut config = one_factor(2, 100);
    config.pillars[0].factors[0].source = FactorSource::Personal {
        metric_id: "lines".to_owned(),
    };
    let roster = vec![RosterPerson {
        id: "a".to_owned(),
        name: "Ada".to_owned(),
    }];
    let values = vec![RawValue {
        person: "a".to_owned(),
        key: "personal:lines".to_owned(),
        value: 12.0,
    }];

    let people = assemble(&config, &roster, &values);

    assert_eq!(people[0].factors.get("value"), Some(&12.0));
}

#[test]
fn the_default_config_shows_no_context_metric() {
    assert!(super::default_config().context.is_empty());
}

#[test]
fn the_default_config_labels_percent_factors_with_a_percent_sign() {
    let config = super::default_config();
    let units: BTreeMap<&str, Option<&str>> = config
        .pillars
        .iter()
        .flat_map(|pillar| &pillar.factors)
        .map(|factor| (factor.id.as_str(), factor.unit.as_deref()))
        .collect();

    for id in ["merge_rate", "reopened"] {
        assert_eq!(units.get(id), Some(&Some("%")), "{id}");
    }
}

#[test]
fn the_default_config_is_scoring_version_2_0() {
    let config = super::default_config();

    assert_eq!(config.scoring_version.as_deref(), Some("2.0"));
    assert_eq!(config.label(), "2.0");
}

#[test]
fn a_scoring_version_is_trimmed() {
    let mut config = one_factor(2, 100);
    config.scoring_version = Some("  2.1 ".to_owned());

    let Ok(parsed) = ScoringConfig::parse(serde_json::to_value(config).unwrap_or_default()) else {
        panic!("the config should be accepted");
    };

    assert_eq!(parsed.scoring_version.as_deref(), Some("2.1"));
}

#[test]
fn a_blank_scoring_version_is_refused() {
    let mut config = one_factor(2, 100);
    config.scoring_version = Some("   ".to_owned());

    let Err(error) = ScoringConfig::parse(serde_json::to_value(config).unwrap_or_default()) else {
        panic!("the config should be refused");
    };

    assert!(error.to_string().contains("scoring_version"), "{error}");
}

#[test]
fn a_scoring_version_over_24_characters_is_refused() {
    let mut config = one_factor(2, 100);
    config.scoring_version = Some("v".repeat(25));

    let Err(error) = ScoringConfig::parse(serde_json::to_value(config).unwrap_or_default()) else {
        panic!("the config should be refused");
    };

    assert!(error.to_string().contains("scoring_version"), "{error}");
}

#[test]
fn a_config_without_a_scoring_version_still_parses() {
    let mut value = serde_json::to_value(one_factor(2, 100)).unwrap_or_default();
    if let Some(object) = value.as_object_mut() {
        object.remove("scoring_version");
    }

    let Ok(parsed) = ScoringConfig::parse(value) else {
        panic!("an older config should still parse");
    };

    assert_eq!(parsed.scoring_version, None);
    assert_eq!(parsed.label(), "1.0");
}

fn two_people() -> Vec<InputPerson> {
    vec![
        person("a", &[("value", 1.0)]),
        person("b", &[("value", 2.0)]),
    ]
}

#[test]
fn a_report_carries_the_scoring_version_and_the_clip_limits() {
    let mut config = one_factor(2, 90);
    config.scoring_version = Some("2.0".to_owned());

    let report = score(&config, &two_people(), &[]);

    assert_eq!(report.scoring_version, "2.0");
    assert_eq!(report.winsor_low, Some(0));
    assert_eq!(report.winsor_high, Some(90));
}

#[test]
fn a_factor_score_carries_its_weight_and_direction() {
    let config = one_factor(2, 100);

    let report = score(&config, &two_people(), &[]);

    let factor = &report.people[0].pillars[0].factors[0];
    assert_eq!(factor.weight, Some(100));
    assert_eq!(factor.direction, Some(Direction::HigherIsBetter));
}

#[test]
fn a_stored_report_without_the_new_fields_still_reads() {
    let report = score(&one_factor(2, 100), &two_people(), &[]);
    let mut value = serde_json::to_value(&report).unwrap_or_default();
    if let Some(object) = value.as_object_mut() {
        object.remove("scoring_version");
        object.remove("winsor_low");
        object.remove("winsor_high");
    }
    if let Some(factor) = value["people"][0]["pillars"][0]["factors"][0].as_object_mut() {
        factor.remove("weight");
        factor.remove("direction");
    }

    let Ok(read) = serde_json::from_value::<super::calculate::Report>(value) else {
        panic!("an older run should still read");
    };

    assert_eq!(read.scoring_version, "1.0");
    assert_eq!(read.winsor_low, None);
    assert_eq!(read.people[0].pillars[0].factors[0].weight, None);
    assert_eq!(read.people[0].pillars[0].factors[0].direction, None);
}

#[test]
fn a_context_ratio_stays_out_of_the_factors() {
    let mut config = one_factor(2, 100);
    config.context.push(ContextMetric {
        id: "ai_leverage".to_owned(),
        label: "AI leverage".to_owned(),
        description: "Share of assisted pull requests.".to_owned(),
        format: ValueFormat::Percent,
        source: ContextSource::Ratio {
            numerator: FactorSource::Builtin {
                metric_key: "ai.prs_with_assistant".to_owned(),
            },
            denominator: FactorSource::Builtin {
                metric_key: "ai.prs_total".to_owned(),
            },
        },
    });
    let roster = vec![RosterPerson {
        id: "a".to_owned(),
        name: "Ada".to_owned(),
    }];
    let values = vec![
        RawValue {
            person: "a".to_owned(),
            key: "builtin:git.commits".to_owned(),
            value: 3.0,
        },
        RawValue {
            person: "a".to_owned(),
            key: "builtin:ai.prs_with_assistant".to_owned(),
            value: 1.0,
        },
        RawValue {
            person: "a".to_owned(),
            key: "builtin:ai.prs_total".to_owned(),
            value: 4.0,
        },
    ];

    let people = assemble(&config, &roster, &values);

    assert_eq!(people[0].context.get("ai_leverage"), Some(&25.0));
    assert!(!people[0].factors.contains_key("ai_leverage"));
}

#[test]
fn someone_below_the_sample_floor_is_not_ranked() {
    let config = one_factor(2, 100);
    let now = vec![
        person("a", &[("value", 10.0)]),
        person("b", &[("value", 30.0)]),
        person("thin", &[]),
    ];

    let report = score(&config, &now, &[]);
    let thin = report
        .people
        .iter()
        .find(|item| item.id == "thin")
        .unwrap_or_else(|| panic!("thin is listed"));

    assert!(!thin.scored, "a person with no factor is not scored");
    assert!(thin.rank.is_none());
    assert_eq!(report.scored, 2);
    assert!(report.median.is_some());
}

#[test]
fn an_outlier_does_not_outrank_the_next_person_once_winsorized() {
    let config = one_factor(2, 50);
    let now = vec![
        person("a", &[("value", 1.0)]),
        person("b", &[("value", 2.0)]),
        person("c", &[("value", 3.0)]),
        person("d", &[("value", 4.0)]),
        person("outlier", &[("value", 1000.0)]),
    ];

    let report = score(&config, &now, &[]);
    let score_of = |id: &str| {
        report
            .people
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.score)
            .unwrap_or_else(|| panic!("{id} is scored"))
    };

    assert_eq!(
        score_of("outlier"),
        score_of("d"),
        "winsor ties the extreme with the next value"
    );
}

#[test]
fn shapley_parts_sum_to_the_total_when_only_the_team_moves() {
    let config = one_factor(2, 100);
    let now = vec![
        person("a", &[("value", 15.0)]),
        person("b", &[("value", 10.0)]),
        person("c", &[("value", 20.0)]),
        person("d", &[("value", 100.0)]),
    ];
    let prior = vec![
        person("a", &[("value", 15.0)]),
        person("b", &[("value", 12.0)]),
        person("c", &[("value", 14.0)]),
        person("d", &[("value", 16.0)]),
    ];

    let report = score(&config, &now, &prior);
    let change = report
        .people
        .iter()
        .find(|item| item.id == "a")
        .and_then(|item| item.change.as_ref())
        .unwrap_or_else(|| panic!("a has a change"));

    assert_eq!(change.from_you, Some(0), "a did not move: {change:?}");
    assert_eq!(
        change.from_you.unwrap_or(0) + change.from_team.unwrap_or(0),
        change.total,
        "{change:?}"
    );
}

#[test]
fn shapley_parts_sum_to_the_total_when_one_person_moves() {
    let config = one_factor(2, 100);
    let now = vec![
        person("a", &[("value", 30.0)]),
        person("b", &[("value", 10.0)]),
        person("c", &[("value", 20.0)]),
        person("d", &[("value", 40.0)]),
    ];
    let prior = vec![
        person("a", &[("value", 10.0)]),
        person("b", &[("value", 10.0)]),
        person("c", &[("value", 20.0)]),
        person("d", &[("value", 40.0)]),
    ];

    let report = score(&config, &now, &prior);
    for item in &report.people {
        let Some(change) = &item.change else {
            continue;
        };
        assert_eq!(
            change.from_you.unwrap_or(0) + change.from_team.unwrap_or(0),
            change.total,
            "{} {change:?}",
            item.id
        );
    }
    let ada = report
        .people
        .iter()
        .find(|item| item.id == "a")
        .and_then(|item| item.change.as_ref())
        .unwrap_or_else(|| panic!("a changed"));
    assert_ne!(ada.from_you, Some(0), "a moved: {ada:?}");
}

#[test]
fn a_lower_is_better_factor_ranks_the_smaller_value_higher() {
    let mut config = one_factor(2, 100);
    config.pillars[0].factors[0].direction = Direction::LowerIsBetter;
    let now = vec![
        person("low", &[("value", 1.0)]),
        person("high", &[("value", 9.0)]),
    ];

    let report = score(&config, &now, &[]);
    let rank = |id: &str| {
        report
            .people
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.rank)
    };

    assert!(rank("low") < rank("high"), "{:?}", report.people);
}

#[test]
fn the_person_ahead_names_the_pillar_gap() {
    let config = one_factor(2, 100);
    let now = vec![
        person("low", &[("value", 1.0)]),
        person("high", &[("value", 9.0)]),
    ];

    let report = score(&config, &now, &[]);
    let behind = report
        .people
        .iter()
        .find(|item| item.id == "low")
        .and_then(|item| item.ahead.as_ref())
        .unwrap_or_else(|| panic!("low has someone ahead"));

    assert_eq!(behind.person_id, "high");
    assert!(behind.gap > 0);
    assert_eq!(behind.pillar_id, "only");
}

#[test]
fn unknown_config_fields_are_refused() {
    let Err(error) = ScoringConfig::parse(json!({"extra": true})) else {
        panic!("the config should be refused");
    };

    assert!(error.to_string().contains("not valid"), "{error}");
}

#[test]
fn a_band_starts_below_100() {
    for start in [100, 101, 255] {
        let mut config = one_factor(2, 100);
        config.bands[3].min = start;
        let Ok(encoded) = serde_json::to_value(&config) else {
            panic!("config encodes");
        };

        let Err(error) = ScoringConfig::parse(encoded) else {
            panic!("a band that starts at {start} should be refused");
        };

        assert!(
            error.to_string().contains("below 100"),
            "should name the bound: {error}"
        );
    }
}

#[test]
fn winsor_bounds_stay_inside_0_to_100_and_keep_a_span() {
    for (low, high) in [(0, 100), (5, 95), (0, 50)] {
        let mut config = one_factor(2, high);
        config.winsor_low = low;
        let Ok(encoded) = serde_json::to_value(&config) else {
            panic!("config encodes");
        };
        assert!(
            ScoringConfig::parse(encoded).is_ok(),
            "should accept: {low} {high}"
        );
    }
    for (low, high) in [(5, 101), (0, 255), (60, 100), (100, 100)] {
        let mut config = one_factor(2, high);
        config.winsor_low = low;
        let Ok(encoded) = serde_json::to_value(&config) else {
            panic!("config encodes");
        };
        assert!(
            ScoringConfig::parse(encoded).is_err(),
            "should reject: {low} {high}"
        );
    }
}

#[test]
fn tied_scores_share_a_rank_and_nobody_is_behind_by_zero() {
    let config = one_factor(2, 100);
    let now = vec![
        person("low", &[("value", 1.0)]),
        person("tie_a", &[("value", 5.0)]),
        person("tie_b", &[("value", 5.0)]),
    ];
    let report = score(&config, &now, &[]);
    let of = |id: &str| {
        report
            .people
            .iter()
            .find(|item| item.id == id)
            .unwrap_or_else(|| panic!("{id} is present"))
    };
    assert_eq!(of("tie_a").rank, of("tie_b").rank);
    assert_eq!(of("tie_a").rank, Some(1));
    assert!(of("tie_a").ahead.is_none());
    assert!(of("tie_b").ahead.is_none());
    let Some(behind) = of("low").ahead.as_ref() else {
        panic!("low has someone ahead");
    };
    assert!(behind.gap > 0, "{behind:?}");
}

#[test]
fn the_score_is_one_rounding_of_the_unrounded_pillars() {
    let config = ScoringConfig {
        pillars: (0..4)
            .map(|index| Pillar {
                id: format!("p{index}"),
                label: format!("P{index}"),
                weight: 25,
                factors: vec![Factor {
                    id: format!("f{index}"),
                    label: format!("F{index}"),
                    source: FactorSource::Builtin {
                        metric_key: format!("git.factor_{index}"),
                    },
                    direction: Direction::HigherIsBetter,
                    weight: 100,
                    unit: None,
                }],
            })
            .collect(),
        ..one_factor(2, 100)
    };
    let now = vec![
        person("low", &[("f0", 1.0), ("f1", 1.0), ("f2", 1.0), ("f3", 1.0)]),
        person(
            "high",
            &[("f0", 2.0), ("f1", 2.0), ("f2", 2.0), ("f3", 2.0)],
        ),
    ];
    let report = score(&config, &now, &[]);
    let Some(high) = report.people.iter().find(|item| item.id == "high") else {
        panic!("high is scored");
    };
    let points: i32 = high.pillars.iter().map(|pillar| pillar.points).sum();
    assert_eq!(high.score, Some(75), "{high:?}");
    assert_eq!(points, 75, "{high:?}");
    assert_eq!(high.band_id.as_deref(), Some("strong"));
}

#[test]
fn a_caller_who_cannot_see_everyone_does_not_get_the_org_split() {
    let config = one_factor(2, 100);
    let now = vec![
        person("a", &[("value", 1.0)]),
        person("b", &[("value", 2.0)]),
        person("c", &[("value", 3.0)]),
    ];
    let prior = vec![
        person("a", &[("value", 2.0)]),
        person("b", &[("value", 1.0)]),
        person("c", &[("value", 4.0)]),
    ];
    let report = score(&config, &now, &prior);
    let visible = ["a".to_owned(), "b".to_owned()].into_iter().collect();
    let viewed = view_for(&report, &visible);
    assert_eq!(viewed.scored, 2);
    assert_eq!(viewed.people.len(), 2);
    let Some(bee) = viewed.people.iter().find(|item| item.id == "b") else {
        panic!("b is visible");
    };
    let Some(change) = bee.change.as_ref() else {
        panic!("b has a change");
    };
    assert!(change.from_team.is_none(), "{change:?}");
    assert!(change.from_you.is_none(), "{change:?}");
    assert!(viewed.people.iter().all(|person| {
        person
            .ahead
            .as_ref()
            .is_none_or(|ahead| ahead.person_id != "c")
    }));
}

#[test]
fn an_unscored_hidden_person_does_not_hide_the_change_split() {
    let config = one_factor(2, 100);
    let mut now = Vec::new();
    let mut prior = Vec::new();
    for index in 0..23 {
        let id = format!("s{index:02}");
        now.push(person(&id, &[("value", f64::from(index + 2))]));
        prior.push(person(&id, &[("value", f64::from(index + 1))]));
    }
    for index in 0..3 {
        let id = format!("u{index}");
        now.push(person(&id, &[]));
        prior.push(person(&id, &[]));
    }
    let report = score(&config, &now, &prior);
    assert_eq!(report.people.len(), 26);
    assert_eq!(report.scored, 23);

    let mut visible: std::collections::HashSet<String> =
        (0..23).map(|index| format!("s{index:02}")).collect();
    visible.insert("u0".to_owned());
    visible.insert("u1".to_owned());
    let viewed = view_for(&report, &visible);
    assert_eq!(viewed.people.len(), 25);
    assert_eq!(viewed.scored, 23);
    let Some(person) = viewed.people.iter().find(|item| item.id == "s01") else {
        panic!("s01 is visible");
    };
    let Some(change) = person.change.as_ref() else {
        panic!("s01 has a change");
    };
    assert!(change.from_you.is_some(), "{change:?}");
    assert!(change.from_team.is_some(), "{change:?}");

    visible.remove("s00");
    let hidden_scored = view_for(&report, &visible);
    let Some(person) = hidden_scored.people.iter().find(|item| item.id == "s01") else {
        panic!("s01 is still visible");
    };
    let Some(change) = person.change.as_ref() else {
        panic!("s01 still has a change");
    };
    assert!(change.from_you.is_none(), "{change:?}");
    assert!(change.from_team.is_none(), "{change:?}");
}

#[test]
fn a_hidden_person_scored_only_in_the_prior_window_hides_the_change_split() {
    let config = one_factor(2, 100);
    let mut now = Vec::new();
    let mut prior = Vec::new();
    for index in 0..23 {
        let id = format!("s{index:02}");
        now.push(person(&id, &[("value", f64::from(index + 1))]));
        prior.push(person(&id, &[("value", 1.0)]));
    }
    now.push(person("gone", &[]));
    prior.push(person("gone", &[("value", 50.0)]));
    let report = score(&config, &now, &prior);
    assert_eq!(report.scored, 23);

    let visible: std::collections::HashSet<String> =
        (0..23).map(|index| format!("s{index:02}")).collect();
    let hidden_scored = view_for(&report, &visible);
    let Some(person) = hidden_scored.people.iter().find(|item| item.id == "s01") else {
        panic!("s01 is still visible");
    };
    let Some(change) = person.change.as_ref() else {
        panic!("s01 still has a change");
    };
    assert!(change.from_you.is_none(), "{change:?}");
    assert!(change.from_team.is_none(), "{change:?}");
}

fn work_and_review() -> ScoringConfig {
    let pillar = |id: &str, factor: &str| Pillar {
        id: id.to_owned(),
        label: id.to_owned(),
        weight: 50,
        factors: vec![Factor {
            id: factor.to_owned(),
            label: factor.to_owned(),
            source: FactorSource::Builtin {
                metric_key: format!("git.{factor}"),
            },
            direction: Direction::HigherIsBetter,
            weight: 100,
            unit: None,
        }],
    };
    ScoringConfig {
        pillars: vec![pillar("work", "merged"), pillar("review", "reviews")],
        ..one_factor(2, 100)
    }
}

#[test]
fn a_person_with_no_value_in_one_pillar_is_scored_on_the_other_pillars() {
    let now = vec![
        person("a", &[("merged", 1.0), ("reviews", 1.0)]),
        person("b", &[("merged", 2.0), ("reviews", 2.0)]),
        person("no-reviews", &[("merged", 3.0)]),
        person("d", &[("merged", 4.0), ("reviews", 4.0)]),
    ];

    let report = score(&work_and_review(), &now, &[]);

    let Some(scored) = report.people.iter().find(|item| item.id == "no-reviews") else {
        panic!("the person is in the report");
    };
    assert!(scored.scored, "{scored:?}");
    let pillars: Vec<&str> = scored
        .pillars
        .iter()
        .map(|pillar| pillar.id.as_str())
        .collect();
    assert_eq!(pillars, ["work"]);
    assert_eq!(scored.pillars[0].weight, 100);
    assert_eq!(Some(scored.pillars[0].points), scored.score);
    assert_eq!(Some(scored.pillars[0].level), scored.score);
}

#[test]
fn a_pillar_without_values_for_anyone_does_not_stop_the_run() {
    let now = vec![
        person("a", &[("merged", 1.0)]),
        person("b", &[("merged", 2.0)]),
        person("c", &[("merged", 3.0)]),
        person("d", &[("merged", 4.0)]),
    ];

    let report = score(&work_and_review(), &now, &[]);

    assert_eq!(report.scored, 4);
}

#[test]
fn a_config_without_a_label_still_reads_1_0() {
    let config = ScoringConfig {
        scoring_version: None,
        ..one_factor(2, 100)
    };

    assert_eq!(config.label(), "1.0");
}

fn two_metric_pillar(id: &str, heavy: &str, light: &str) -> Pillar {
    Pillar {
        id: id.to_owned(),
        label: id.to_owned(),
        weight: 50,
        factors: vec![
            Factor {
                id: heavy.to_owned(),
                label: heavy.to_owned(),
                source: FactorSource::Builtin {
                    metric_key: "git.prs_merged".to_owned(),
                },
                direction: Direction::HigherIsBetter,
                weight: 99,
                unit: None,
            },
            Factor {
                id: light.to_owned(),
                label: light.to_owned(),
                source: FactorSource::Builtin {
                    metric_key: "git.commits".to_owned(),
                },
                direction: Direction::HigherIsBetter,
                weight: 1,
                unit: None,
            },
        ],
    }
}

#[test]
fn coverage_uses_the_original_weights_before_renormalization() {
    let now = vec![
        placed("a", "general", &[("left_light", 1.0), ("right_light", 2.0)]),
        placed("b", "general", &[("left_light", 3.0), ("right_light", 4.0)]),
        placed("c", "general", &[("left_light", 5.0), ("right_light", 6.0)]),
    ];
    let mut plan = coverage_plan(2);
    plan.min_available_weight = 1;
    let at_one = scores_of(&super::calculate::score_plan(&plan, &now, &[]));
    plan.min_available_weight = 2;
    let at_two = scores_of(&super::calculate::score_plan(&plan, &now, &[]));

    assert!(at_one.values().all(Option::is_some), "{at_one:?}");
    assert!(at_two.values().all(Option::is_none), "{at_two:?}");
}

#[test]
fn a_change_in_one_cohort_does_not_change_another_cohort_score() {
    let formula = one_factor(2, 100);
    let mut plan = super::plan::from_v1(formula);
    plan.min_cohort_size = 2;
    plan.cohorts[0].id = "developer".to_owned();
    plan.cohorts.push(plan.cohorts[0].clone());
    plan.cohorts[1].id = "pm".to_owned();
    let now = vec![
        placed("d1", "developer", &[("value", 1.0)]),
        placed("d2", "developer", &[("value", 3.0)]),
        placed("p1", "pm", &[("value", 10.0)]),
        placed("p2", "pm", &[("value", 11.0)]),
    ];
    let first = super::calculate::score_plan(&plan, &now, &[]);
    let mut moved = now.clone();
    moved[2].person.factors.insert("value".to_owned(), 100.0);
    let second = super::calculate::score_plan(&plan, &moved, &[]);

    let developer = |runs: &[super::calculate::CohortRun]| {
        runs.iter()
            .find(|run| run.id == "developer")
            .and_then(|run| run.report.as_ref())
            .map(|report| {
                report
                    .people
                    .iter()
                    .map(|person| (person.id.clone(), person.score))
                    .collect::<Vec<_>>()
            })
    };
    assert_eq!(developer(&first), developer(&second));
}

#[test]
fn a_cohort_below_min_cohort_size_is_not_scored() {
    let plan = super::plan::from_v1(one_factor(2, 100));
    let now = vec![placed("only", "general", &[("value", 1.0)])];

    let runs = super::calculate::score_plan(&plan, &now, &[]);

    assert_eq!(runs[0].status, super::calculate::CohortRunStatus::TooSmall);
    assert!(runs[0].report.is_none());
}

#[test]
fn a_person_below_the_coverage_limit_is_not_scored() {
    let mut formula = ScoringConfig {
        pillars: vec![
            two_metric_pillar("left", "left_heavy", "left_light"),
            two_metric_pillar("right", "right_heavy", "right_light"),
        ],
        min_factors: 1,
        min_peers: 2,
        ..one_factor(2, 100)
    };
    formula.normalization = Normalization::CohortRelative;
    let mut plan = super::plan::from_v1(formula);
    plan.min_cohort_size = 2;
    plan.min_available_weight = 60;
    plan.cohorts[0].formula.min_factors = 1;
    plan.cohorts[0].formula.min_peers = 2;
    let now = vec![
        placed("a", "general", &[("left_light", 1.0), ("right_light", 2.0)]),
        placed("b", "general", &[("left_light", 3.0), ("right_light", 4.0)]),
    ];

    let runs = super::calculate::score_plan(&plan, &now, &[]);
    let Some(report) = runs[0].report.as_ref() else {
        panic!("the cohort is large enough");
    };

    assert!(report.people.iter().all(|person| !person.scored));
}

fn coverage_formula(min_factors: u32) -> ScoringConfig {
    ScoringConfig {
        pillars: vec![
            two_metric_pillar("left", "left_heavy", "left_light"),
            two_metric_pillar("right", "right_heavy", "right_light"),
        ],
        normalization: Normalization::CohortRelative,
        min_factors,
        ..one_factor(2, 100)
    }
}

fn coverage_plan(min_eligible: u32) -> super::plan::ScoringPlan {
    let mut plan = super::plan::from_v1(coverage_formula(1));
    plan.min_cohort_size = 2;
    plan.min_eligible = min_eligible;
    plan.min_available_weight = 60;
    plan
}

fn scores_of(runs: &[super::calculate::CohortRun]) -> BTreeMap<String, Option<i32>> {
    runs.iter()
        .filter_map(|run| run.report.as_ref())
        .flat_map(|report| &report.people)
        .map(|person| (person.id.clone(), person.score))
        .collect()
}

#[test]
fn a_person_below_the_coverage_limit_does_not_move_the_others() {
    let plan = coverage_plan(2);
    let full = vec![
        placed("a", "general", &[("left_heavy", 1.0), ("right_heavy", 2.0)]),
        placed("b", "general", &[("left_heavy", 3.0), ("right_heavy", 5.0)]),
        placed("c", "general", &[("left_heavy", 4.0), ("right_heavy", 9.0)]),
    ];
    let mut with_partial = full.clone();
    with_partial.push(placed("x", "general", &[("left_heavy", 100.0)]));

    let alone = scores_of(&super::calculate::score_plan(&plan, &full, &[]));
    let mut together = scores_of(&super::calculate::score_plan(&plan, &with_partial, &[]));

    assert_eq!(together.remove("x"), Some(None));
    assert_eq!(together, alone);
}

#[test]
fn people_below_the_coverage_limit_do_not_count_toward_min_eligible() {
    let plan = coverage_plan(3);
    let now = vec![
        placed("a", "general", &[("left_heavy", 1.0), ("right_heavy", 2.0)]),
        placed("b", "general", &[("left_heavy", 3.0), ("right_heavy", 5.0)]),
        placed("x", "general", &[("left_heavy", 100.0)]),
        placed("y", "general", &[("right_heavy", 50.0)]),
    ];

    let scores = scores_of(&super::calculate::score_plan(&plan, &now, &[]));

    assert!(scores.values().all(Option::is_none), "{scores:?}");
}

fn v1_parity(
    config: ScoringConfig,
    people: Vec<InputPerson>,
) -> (BTreeMap<String, Option<i32>>, BTreeMap<String, Option<i32>>) {
    let before = score(&config, &people, &[])
        .people
        .into_iter()
        .map(|person| (person.id, person.score))
        .collect();
    let now: Vec<_> = people
        .into_iter()
        .map(|person| super::calculate::PlanPerson {
            person,
            cohort_id: Some("general".to_owned()),
        })
        .collect();
    let after = scores_of(&super::calculate::score_plan(
        &super::plan::from_v1(config),
        &now,
        &[],
    ));
    (before, after)
}

#[test]
fn a_v1_plan_scores_a_person_with_only_a_light_metric() {
    let (before, after) = v1_parity(
        coverage_formula(1),
        vec![
            person("light", &[("left_light", 4.0)]),
            person("a", &[("left_heavy", 1.0), ("left_light", 1.0)]),
            person("b", &[("left_heavy", 3.0), ("left_light", 2.0)]),
            person("c", &[("left_heavy", 5.0)]),
        ],
    );

    assert!(before["light"].is_some(), "{before:?}");
    assert_eq!(after, before);
}

#[test]
fn a_v1_plan_keeps_a_constant_metric_in_the_eligible_count() {
    let (before, after) = v1_parity(
        coverage_formula(2),
        vec![
            person("a", &[("left_heavy", 1.0), ("right_light", 1.0)]),
            person("b", &[("left_heavy", 2.0), ("right_light", 1.0)]),
            person("c", &[("left_heavy", 3.0), ("right_light", 1.0)]),
            person("d", &[("left_heavy", 4.0), ("left_light", 1.0)]),
            person("e", &[("left_heavy", 10.0), ("left_light", 2.0)]),
        ],
    );

    assert!(before["d"].is_some(), "{before:?}");
    assert_eq!(after, before);
}

#[test]
fn a_v1_plan_scores_people_whose_second_metric_is_constant() {
    let (before, after) = v1_parity(
        coverage_formula(2),
        vec![
            person("a", &[("left_heavy", 1.0), ("right_light", 1.0)]),
            person("b", &[("left_heavy", 2.0), ("right_light", 1.0)]),
            person("c", &[("left_heavy", 3.0), ("right_light", 1.0)]),
        ],
    );

    assert!(before.values().all(Option::is_some), "{before:?}");
    assert_eq!(after, before);
}

fn cohort_rules_plan(min_factors: u32) -> super::plan::ScoringPlan {
    let document = json!({
        "schema_version": 2,
        "hr_source": "bamboohr",
        "default_cohort": "general",
        "min_cohort_size": 2,
        "min_eligible": 2,
        "min_available_weight": 1,
        "cohorts": [{
            "id": "general",
            "label": "General",
            "job_titles": ["Engineer"],
            "formula": {
                "normalization": "cohort_relative",
                "decomposition": "shapley",
                "winsor_low": 5,
                "winsor_high": 95,
                "min_metrics": 1,
                "min_peers": 2,
                "bands": [
                    {"id": "building", "label": "Building", "min": 0},
                    {"id": "strong", "label": "Strong", "min": 70}
                ],
                "context": [],
                "pillars": [{
                    "id": "flow",
                    "label": "Flow",
                    "weight": 100,
                    "metrics": [{
                        "id": "prs",
                        "label": "PRs merged",
                        "weight": 100,
                        "direction": "higher_is_better",
                        "source": {"kind": "builtin", "metric_key": "git.prs_merged"}
                    }]
                }]
            },
        }],
    });
    let mut plan =
        super::plan::ScoringPlan::parse(document).unwrap_or_else(|error| panic!("{error}"));
    plan.cohorts[0].formula = coverage_formula(min_factors);
    plan
}

#[test]
fn a_constant_metric_does_not_make_a_cohort_member_eligible() {
    let plan = cohort_rules_plan(2);
    let varied = vec![
        placed("d", "general", &[("left_heavy", 4.0), ("left_light", 1.0)]),
        placed("e", "general", &[("left_heavy", 10.0), ("left_light", 2.0)]),
    ];
    let mut with_constant = varied.clone();
    with_constant.extend([
        placed("a", "general", &[("left_heavy", 1.0), ("right_light", 1.0)]),
        placed("b", "general", &[("left_heavy", 2.0), ("right_light", 1.0)]),
        placed("c", "general", &[("left_heavy", 3.0), ("right_light", 1.0)]),
    ]);

    let alone = scores_of(&super::calculate::score_plan(&plan, &varied, &[]));
    let mut together = scores_of(&super::calculate::score_plan(&plan, &with_constant, &[]));

    for id in ["a", "b", "c"] {
        assert_eq!(together.remove(id), Some(None), "{id}");
    }
    assert!(alone.values().all(Option::is_some), "{alone:?}");
    assert_eq!(together, alone);
}

#[test]
fn a_change_needs_the_same_metrics_in_both_periods() {
    let now = vec![
        person("a", &[("left_heavy", 1.0), ("right_heavy", 2.0)]),
        person("b", &[("left_heavy", 3.0), ("right_heavy", 5.0)]),
        person("c", &[("left_heavy", 4.0), ("right_heavy", 9.0)]),
    ];
    let prior = vec![
        person("a", &[("left_heavy", 2.0)]),
        person("b", &[("left_heavy", 1.0), ("right_heavy", 4.0)]),
        person("c", &[("left_heavy", 5.0), ("right_heavy", 1.0)]),
    ];

    let report = score(&coverage_formula(1), &now, &prior);
    let changed = |id: &str| {
        report
            .people
            .iter()
            .find(|person| person.id == id)
            .is_some_and(|person| person.change.is_some())
    };

    assert!(!changed("a"), "{report:?}");
    assert!(changed("b"), "{report:?}");
}

fn placed(id: &str, cohort: &str, factors: &[(&str, f64)]) -> super::calculate::PlanPerson {
    super::calculate::PlanPerson {
        person: person(id, factors),
        cohort_id: Some(cohort.to_owned()),
    }
}
