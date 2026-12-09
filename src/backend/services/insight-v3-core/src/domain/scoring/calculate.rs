use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::scale::{Scale, WINSOR_HIGH, WINSOR_LOW, floor_i32, median_of, round_i32};
use super::{Better, Formula, InputPerson, MetricSource};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Report {
    pub(crate) formula_version: String,
    pub(crate) show_ranks: bool,
    pub(crate) winsor_low: u8,
    pub(crate) winsor_high: u8,
    pub(crate) scored: u32,
    pub(crate) median: Option<i32>,
    pub(crate) bands: Vec<super::Band>,
    pub(crate) pillars: Vec<PillarHead>,
    pub(crate) people: Vec<PersonReport>,
    pub(crate) scored_peer_ids: Vec<String>,
    pub(crate) prior_scored_peer_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PillarHead {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) weight: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PersonReport {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) scored: bool,
    pub(crate) score: Option<i32>,
    pub(crate) band: Option<String>,
    pub(crate) rank: Option<u32>,
    pub(crate) pillars: Vec<PillarScore>,
    pub(crate) change: Option<Change>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PillarScore {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) weight: u16,
    pub(crate) points: i32,
    pub(crate) level: i32,
    pub(crate) band: Option<String>,
    pub(crate) metrics: Vec<MetricScore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MetricScore {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) unit: Option<String>,
    pub(crate) raw: Option<f64>,
    pub(crate) percentile: f64,
    pub(crate) median: Option<f64>,
    pub(crate) weight: u16,
    pub(crate) better: Better,
    pub(crate) source: MetricSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Change {
    pub(crate) was: i32,
    pub(crate) now: i32,
    pub(crate) total: i32,
    pub(crate) from_peers: Option<i32>,
    pub(crate) from_this_person: Option<i32>,
    pub(crate) pillars: Vec<PillarDelta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PillarDelta {
    pub(crate) id: String,
    pub(crate) was: i32,
    pub(crate) now: i32,
    pub(crate) delta: i32,
}

struct Scored {
    score: i32,
    pillars: Vec<PillarScore>,
}

struct Prepared {
    scales: HashMap<String, Scale>,
    cohort: usize,
}

pub(crate) fn empty_reason(people: &[InputPerson]) -> String {
    if people.is_empty() {
        return "the roster is empty".to_owned();
    }
    "nobody is in a role with a formula".to_owned()
}

pub(crate) fn view_for(report: &Report, visible: &HashSet<String>) -> Report {
    let peers_visible = report
        .scored_peer_ids
        .iter()
        .chain(report.prior_scored_peer_ids.iter())
        .all(|id| visible.contains(id));
    let mut people: Vec<PersonReport> = report
        .people
        .iter()
        .filter(|person| visible.contains(&person.id))
        .cloned()
        .collect();
    for person in &mut people {
        person.rank = None;
        if !peers_visible && let Some(change) = person.change.as_mut() {
            change.from_peers = None;
            change.from_this_person = None;
        }
    }
    let medians = metric_medians(&people);
    for person in &mut people {
        for pillar in &mut person.pillars {
            for metric in &mut pillar.metrics {
                metric.median = medians.get(&metric.id).copied().flatten();
            }
        }
    }
    assign_ranks(&mut people);
    Report {
        scored: count_scored(&people),
        median: median_score(&people),
        people,
        ..report.clone()
    }
}

pub(crate) fn score(
    formula: &Formula,
    now: &[InputPerson],
    prior: &[InputPerson],
    fresh: &HashSet<String>,
) -> Report {
    let current = prepare(formula, now);
    let earlier = prepare(formula, prior);
    let prior_people = prior_by_id(prior);
    let mut people = Vec::with_capacity(now.len());
    for person in now {
        let body = score_person(formula, &person.values, &current.scales, current.cohort);
        let band = band_name(&formula.bands, body.score);
        let change = if fresh.contains(&person.id) {
            None
        } else {
            change_of(
                formula,
                person,
                &body,
                prior_people.get(person.id.as_str()).copied(),
                &current,
                &earlier,
            )
        };
        people.push(PersonReport {
            id: person.id.clone(),
            name: person.name.clone(),
            scored: true,
            score: Some(body.score),
            band,
            rank: None,
            pillars: body.pillars,
            change,
        });
    }
    assign_ranks(&mut people);
    Report {
        formula_version: formula.version.clone(),
        show_ranks: formula.show_ranks,
        winsor_low: WINSOR_LOW,
        winsor_high: WINSOR_HIGH,
        scored: count_scored(&people),
        median: median_score(&people),
        bands: formula.bands.clone(),
        pillars: formula
            .pillars
            .iter()
            .map(|pillar| PillarHead {
                id: pillar.id.clone(),
                name: pillar.name.clone(),
                weight: pillar.weight,
            })
            .collect(),
        people,
        scored_peer_ids: now.iter().map(|person| person.id.clone()).collect(),
        prior_scored_peer_ids: prior.iter().map(|person| person.id.clone()).collect(),
    }
}

fn prepare(formula: &Formula, people: &[InputPerson]) -> Prepared {
    Prepared {
        scales: scales_of(formula, people),
        cohort: people.len(),
    }
}

fn scales_of(formula: &Formula, people: &[InputPerson]) -> HashMap<String, Scale> {
    let mut scales = HashMap::new();
    for pillar in &formula.pillars {
        for metric in &pillar.metrics {
            let values: Vec<f64> = people
                .iter()
                .filter_map(|person| person.values.get(&metric.id).copied())
                .filter(|value| value.is_finite())
                .collect();
            if let Some(scale) = Scale::new(&values, WINSOR_LOW, WINSOR_HIGH) {
                scales.insert(metric.id.clone(), scale);
            }
        }
    }
    scales
}

fn score_person(
    formula: &Formula,
    values: &std::collections::BTreeMap<String, f64>,
    scales: &HashMap<String, Scale>,
    cohort: usize,
) -> Scored {
    let mut drafts = Vec::with_capacity(formula.pillars.len());
    for pillar in &formula.pillars {
        let mut acc = 0.0;
        let mut shown = Vec::with_capacity(pillar.metrics.len());
        for metric in &pillar.metrics {
            let raw = values
                .get(&metric.id)
                .copied()
                .filter(|value| value.is_finite());
            let scale = scales.get(&metric.id);
            let percentile = match (raw, scale) {
                (Some(value), Some(scale)) => percentile_for(scale, value, metric.better, cohort),
                _ => 0.0,
            };
            let median = scale.map(|item| item.median);
            acc += percentile * f64::from(metric.weight);
            shown.push(MetricScore {
                id: metric.id.clone(),
                label: metric.label.clone(),
                unit: metric.unit.clone(),
                raw,
                percentile,
                median,
                weight: metric.weight,
                better: metric.better,
                source: metric.source.clone(),
            });
        }
        let level_raw = acc / 100.0;
        let level = round_i32(level_raw).clamp(0, 100);
        drafts.push((pillar, level, level_raw, shown));
    }
    let unrounded: Vec<f64> = drafts
        .iter()
        .map(|draft| draft.2 * f64::from(draft.0.weight) / 100.0)
        .collect();
    let total_raw: f64 = unrounded.iter().sum();
    let total = round_i32(total_raw);
    let points = apportion(&unrounded, total);
    let pillars = drafts
        .into_iter()
        .enumerate()
        .map(|(index, (pillar, level, _, shown))| PillarScore {
            id: pillar.id.clone(),
            name: pillar.name.clone(),
            weight: pillar.weight,
            points: points.get(index).copied().unwrap_or(0),
            level,
            band: band_name(&formula.bands, level),
            metrics: shown,
        })
        .collect();
    Scored {
        score: total,
        pillars,
    }
}

fn percentile_for(scale: &Scale, raw: f64, better: Better, cohort: usize) -> f64 {
    if cohort == 1 {
        return 100.0;
    }
    scale.percentile(raw, better == Better::More)
}

fn apportion(unrounded: &[f64], target: i32) -> Vec<i32> {
    let mut points: Vec<i32> = unrounded.iter().copied().map(floor_i32).collect();
    let mut remainder = target - points.iter().sum::<i32>();
    let mut order: Vec<usize> = (0..unrounded.len()).collect();
    let fraction = |index: usize| {
        let value = unrounded.get(index).copied().unwrap_or(0.0);
        if !value.is_finite() {
            return 0.0;
        }
        value - value.floor()
    };
    if remainder > 0 {
        order.sort_by(|&left, &right| {
            fraction(right)
                .total_cmp(&fraction(left))
                .then(left.cmp(&right))
        });
    } else if remainder < 0 {
        order.sort_by(|&left, &right| {
            fraction(left)
                .total_cmp(&fraction(right))
                .then(left.cmp(&right))
        });
    }
    let mut steps = 0usize;
    let limit = order.len().saturating_mul(8).max(1);
    while remainder != 0 && !order.is_empty() && steps < limit {
        let index = order[steps % order.len()];
        if remainder > 0 {
            points[index] += 1;
            remainder -= 1;
        } else {
            points[index] -= 1;
            remainder += 1;
        }
        steps += 1;
    }
    points
}

fn prior_by_id(people: &[InputPerson]) -> HashMap<&str, &InputPerson> {
    people
        .iter()
        .map(|person| (person.id.as_str(), person))
        .collect()
}

fn change_of(
    formula: &Formula,
    person: &InputPerson,
    now: &Scored,
    prior_person: Option<&InputPerson>,
    current: &Prepared,
    earlier: &Prepared,
) -> Option<Change> {
    let prior_person = prior_person?;
    let was = score_person(
        formula,
        &prior_person.values,
        &earlier.scales,
        earlier.cohort,
    );
    let on_prior_scales = score_person(formula, &person.values, &earlier.scales, earlier.cohort);
    let on_current_scales = score_person(
        formula,
        &prior_person.values,
        &current.scales,
        current.cohort,
    );
    let total = now.score - was.score;
    let you = f64::midpoint(
        f64::from(on_prior_scales.score - was.score),
        f64::from(now.score - on_current_scales.score),
    );
    let from_this_person = round_i32(you);
    Some(Change {
        was: was.score,
        now: now.score,
        total,
        from_peers: Some(total - from_this_person),
        from_this_person: Some(from_this_person),
        pillars: pillar_deltas(&was.pillars, &now.pillars),
    })
}

fn pillar_deltas(was: &[PillarScore], now: &[PillarScore]) -> Vec<PillarDelta> {
    now.iter()
        .map(|pillar| {
            let earlier = was
                .iter()
                .find(|item| item.id == pillar.id)
                .map_or(0, |item| item.points);
            PillarDelta {
                id: pillar.id.clone(),
                was: earlier,
                now: pillar.points,
                delta: pillar.points - earlier,
            }
        })
        .collect()
}

fn assign_ranks(people: &mut [PersonReport]) {
    let mut order: Vec<usize> = people
        .iter()
        .enumerate()
        .filter(|(_, person)| person.scored)
        .map(|(index, _)| index)
        .collect();
    order.sort_by(|&left, &right| {
        people[right]
            .score
            .unwrap_or(i32::MIN)
            .cmp(&people[left].score.unwrap_or(i32::MIN))
            .then_with(|| people[left].id.cmp(&people[right].id))
    });
    let mut shared = 0u32;
    let mut previous: Option<i32> = None;
    for (place, index) in order.iter().enumerate() {
        let score = people[*index].score.unwrap_or(i32::MIN);
        let rank = if previous == Some(score) {
            shared
        } else {
            shared = u32::try_from(place + 1).unwrap_or(u32::MAX);
            shared
        };
        previous = Some(score);
        people[*index].rank = Some(rank);
    }
}

fn metric_medians(people: &[PersonReport]) -> HashMap<String, Option<f64>> {
    let mut raws: HashMap<String, Vec<f64>> = HashMap::new();
    for person in people {
        for pillar in &person.pillars {
            for metric in &pillar.metrics {
                let entry = raws.entry(metric.id.clone()).or_default();
                if let Some(raw) = metric.raw.filter(|value| value.is_finite()) {
                    entry.push(raw);
                }
            }
        }
    }
    raws.into_iter()
        .map(|(id, mut values)| {
            if values.is_empty() {
                return (id, None);
            }
            values.sort_by(f64::total_cmp);
            (id, Some(median_of(&values)))
        })
        .collect()
}

fn count_scored(people: &[PersonReport]) -> u32 {
    u32::try_from(people.iter().filter(|person| person.scored).count()).unwrap_or(u32::MAX)
}

fn median_score(people: &[PersonReport]) -> Option<i32> {
    let mut scores: Vec<i32> = people.iter().filter_map(|person| person.score).collect();
    if scores.is_empty() {
        return None;
    }
    scores.sort_unstable();
    let mid = scores.len() / 2;
    if scores.len() % 2 == 1 {
        return Some(scores[mid]);
    }
    Some(round_i32(f64::midpoint(
        f64::from(scores[mid - 1]),
        f64::from(scores[mid]),
    )))
}

fn band_name(bands: &[super::Band], score: i32) -> Option<String> {
    let score = u8::try_from(score.clamp(0, 100)).unwrap_or(0);
    bands
        .iter()
        .filter(|band| band.from <= score && score <= band.to)
        .max_by_key(|band| band.from)
        .map(|band| band.name.clone())
}
