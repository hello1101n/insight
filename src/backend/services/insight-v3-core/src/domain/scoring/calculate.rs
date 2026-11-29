use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{Direction, InputPerson, ScoringConfig};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Report {
    pub(crate) experimental: bool,
    pub(crate) show_ranks: bool,
    pub(crate) normalization: String,
    pub(crate) scored: u32,
    pub(crate) median: Option<i32>,
    pub(crate) bands: Vec<super::Band>,
    pub(crate) pillars: Vec<PillarHead>,
    pub(crate) people: Vec<PersonReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PillarHead {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) weight: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PersonReport {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) scored: bool,
    pub(crate) score: Option<i32>,
    pub(crate) band_id: Option<String>,
    pub(crate) band_label: Option<String>,
    pub(crate) rank: Option<u32>,
    pub(crate) pillars: Vec<PillarScore>,
    pub(crate) change: Option<Change>,
    pub(crate) ahead: Option<Ahead>,
    pub(crate) context: Vec<ContextValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PillarScore {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) weight: u16,
    pub(crate) points: i32,
    pub(crate) level: i32,
    pub(crate) band_id: String,
    pub(crate) band_label: String,
    pub(crate) factors: Vec<FactorScore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FactorScore {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) unit: Option<String>,
    pub(crate) raw: f64,
    pub(crate) percentile: f64,
    pub(crate) median: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Change {
    pub(crate) was: i32,
    pub(crate) now: i32,
    pub(crate) total: i32,
    pub(crate) from_you: Option<i32>,
    pub(crate) from_team: Option<i32>,
    pub(crate) pillars: Vec<PillarDelta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PillarDelta {
    pub(crate) id: String,
    pub(crate) was: i32,
    pub(crate) now: i32,
    pub(crate) delta: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Ahead {
    pub(crate) person_id: String,
    pub(crate) name: String,
    pub(crate) rank: u32,
    pub(crate) gap: i32,
    pub(crate) pillar_id: String,
    pub(crate) pillar_label: String,
    pub(crate) factor_id: Option<String>,
    pub(crate) factor_label: Option<String>,
    pub(crate) unit: Option<String>,
    pub(crate) you: Option<f64>,
    pub(crate) them: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ContextValue {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) description: String,
    pub(crate) format: String,
    pub(crate) value: Option<f64>,
}

struct Scale {
    low: f64,
    high: f64,
    sorted: Vec<f64>,
    median: f64,
}

struct Scored {
    score: i32,
    pillars: Vec<PillarScore>,
}

pub(crate) fn score(config: &ScoringConfig, now: &[InputPerson], prior: &[InputPerson]) -> Report {
    let current = prepare(config, now);
    let earlier = prepare(config, prior);
    let prior_people = prior_by_id(prior);
    let mut people = Vec::with_capacity(now.len());
    for person in now {
        let body = current
            .eligible
            .contains(person.id.as_str())
            .then(|| score_person(config, &person.factors, &current.scales))
            .flatten();
        let (scored, score_value, band_id, band_label, pillars) = match &body {
            Some(body) => (
                true,
                Some(body.score),
                band_of(&config.bands, body.score).map(|band| band.id.clone()),
                band_of(&config.bands, body.score).map(|band| band.label.clone()),
                body.pillars.clone(),
            ),
            None => (false, None, None, None, Vec::new()),
        };
        let change = change_of(
            config,
            person,
            body.as_ref(),
            prior_people.get(person.id.as_str()).copied(),
            &current.scales,
            &earlier.scales,
        );
        people.push(PersonReport {
            id: person.id.clone(),
            name: person.name.clone(),
            scored,
            score: score_value,
            band_id,
            band_label,
            rank: None,
            pillars,
            change,
            ahead: None,
            context: context_of(config, person),
        });
    }
    assign_ranks(&mut people);
    Report {
        experimental: config.experimental,
        show_ranks: config.show_ranks,
        normalization: "org_relative".to_owned(),
        scored: count_scored(&people),
        median: median_score(&people),
        bands: config.bands.clone(),
        pillars: config
            .pillars
            .iter()
            .map(|pillar| PillarHead {
                id: pillar.id.clone(),
                label: pillar.label.clone(),
                weight: pillar.weight,
            })
            .collect(),
        people,
    }
}

struct Prepared {
    eligible: HashSet<String>,
    scales: HashMap<String, Scale>,
}

fn prepare(config: &ScoringConfig, people: &[InputPerson]) -> Prepared {
    let active = stabilize(config, people);
    let eligible = eligible_ids(config, people, &active);
    let scales = scales_of(config, people, &eligible, &active);
    Prepared { eligible, scales }
}

fn stabilize(config: &ScoringConfig, people: &[InputPerson]) -> HashSet<String> {
    let mut active: HashSet<String> = config
        .pillars
        .iter()
        .flat_map(|pillar| &pillar.factors)
        .filter(|factor| count_with(people, &factor.id, None) >= peers(config))
        .map(|factor| factor.id.clone())
        .collect();
    let limit = active.len() + 1;
    for _ in 0..limit {
        let eligible = eligible_ids(config, people, &active);
        let next: HashSet<String> = active
            .iter()
            .filter(|factor| count_with(people, factor, Some(&eligible)) >= peers(config))
            .cloned()
            .collect();
        if next == active {
            break;
        }
        active = next;
    }
    active
}

fn peers(config: &ScoringConfig) -> usize {
    usize::try_from(config.min_peers).unwrap_or(usize::MAX)
}

fn count_with(people: &[InputPerson], factor: &str, only: Option<&HashSet<String>>) -> usize {
    people
        .iter()
        .filter(|person| only.is_none_or(|ids| ids.contains(person.id.as_str())))
        .filter(|person| finite(person, factor))
        .count()
}

fn eligible_ids(
    config: &ScoringConfig,
    people: &[InputPerson],
    active: &HashSet<String>,
) -> HashSet<String> {
    people
        .iter()
        .filter(|person| is_eligible(config, person, active))
        .map(|person| person.id.clone())
        .collect()
}

fn is_eligible(config: &ScoringConfig, person: &InputPerson, active: &HashSet<String>) -> bool {
    let mut count = 0usize;
    for pillar in &config.pillars {
        let mut in_pillar = 0usize;
        for factor in &pillar.factors {
            if active.contains(&factor.id) && finite(person, &factor.id) {
                in_pillar += 1;
                count += 1;
            }
        }
        if in_pillar == 0 {
            return false;
        }
    }
    count >= usize::try_from(config.min_factors).unwrap_or(usize::MAX)
}

fn finite(person: &InputPerson, factor: &str) -> bool {
    person
        .factors
        .get(factor)
        .is_some_and(|value| value.is_finite())
}

fn scales_of(
    config: &ScoringConfig,
    people: &[InputPerson],
    eligible: &HashSet<String>,
    active: &HashSet<String>,
) -> HashMap<String, Scale> {
    let mut scales = HashMap::new();
    for pillar in &config.pillars {
        for factor in &pillar.factors {
            if !active.contains(&factor.id) {
                continue;
            }
            let values: Vec<f64> = people
                .iter()
                .filter(|person| eligible.contains(person.id.as_str()))
                .filter_map(|person| person.factors.get(&factor.id).copied())
                .filter(|value| value.is_finite())
                .collect();
            if values.len() >= peers(config)
                && let Some(scale) = Scale::new(&values, config.winsor_low, config.winsor_high)
            {
                scales.insert(factor.id.clone(), scale);
            }
        }
    }
    scales
}

impl Scale {
    fn new(values: &[f64], low_percent: u8, high_percent: u8) -> Option<Self> {
        if values.is_empty() {
            return None;
        }
        let mut raw = values.to_vec();
        raw.sort_by(f64::total_cmp);
        let median = median_of(&raw);
        let low = quantile(&raw, low_percent);
        let high = quantile(&raw, high_percent).max(low);
        let sorted: Vec<f64> = raw
            .into_iter()
            .map(|value| value.clamp(low, high))
            .collect();
        Some(Self {
            low,
            high,
            sorted,
            median,
        })
    }

    fn percentile(&self, raw: f64, higher_is_better: bool) -> f64 {
        let clipped = raw.clamp(self.low, self.high);
        let less = self.sorted.partition_point(|value| *value < clipped);
        let end = self.sorted.partition_point(|value| *value <= clipped);
        let equal = end.saturating_sub(less);
        let worse = if higher_is_better {
            less
        } else {
            self.sorted.len().saturating_sub(end)
        };
        let n = self.sorted.len();
        if n == 0 {
            return 0.0;
        }
        let rank = usize_as_f64(worse) + 0.5 * usize_as_f64(equal);
        rank / usize_as_f64(n) * 100.0
    }
}

fn score_person(
    config: &ScoringConfig,
    factors: &std::collections::BTreeMap<String, f64>,
    scales: &HashMap<String, Scale>,
) -> Option<Scored> {
    let mut pillars = Vec::with_capacity(config.pillars.len());
    let mut total = 0i32;
    let mut counted = 0usize;
    for pillar in &config.pillars {
        let mut weight = 0.0;
        let mut acc = 0.0;
        let mut shown = Vec::new();
        for factor in &pillar.factors {
            let Some(scale) = scales.get(&factor.id) else {
                continue;
            };
            let Some(raw) = factors
                .get(&factor.id)
                .copied()
                .filter(|value| value.is_finite())
            else {
                continue;
            };
            let higher = factor.direction == Direction::HigherIsBetter;
            let percentile = scale.percentile(raw, higher);
            acc += percentile * f64::from(factor.weight);
            weight += f64::from(factor.weight);
            counted += 1;
            shown.push(FactorScore {
                id: factor.id.clone(),
                label: factor.label.clone(),
                unit: factor.unit.clone(),
                raw,
                percentile,
                median: scale.median,
            });
        }
        if weight == 0.0 {
            return None;
        }
        let level_raw = acc / weight;
        let level = round_i32(level_raw).clamp(0, 100);
        let points = round_i32(level_raw * f64::from(pillar.weight) / 100.0);
        let band = band_of(&config.bands, level);
        pillars.push(PillarScore {
            id: pillar.id.clone(),
            label: pillar.label.clone(),
            weight: pillar.weight,
            points,
            level,
            band_id: band.map(|item| item.id.clone()).unwrap_or_default(),
            band_label: band.map(|item| item.label.clone()).unwrap_or_default(),
            factors: shown,
        });
        total += points;
    }
    if counted < usize::try_from(config.min_factors).unwrap_or(usize::MAX) {
        return None;
    }
    Some(Scored {
        score: total,
        pillars,
    })
}

fn prior_by_id(people: &[InputPerson]) -> HashMap<&str, &InputPerson> {
    people
        .iter()
        .map(|person| (person.id.as_str(), person))
        .collect()
}

fn change_of(
    config: &ScoringConfig,
    person: &InputPerson,
    now: Option<&Scored>,
    prior_person: Option<&InputPerson>,
    now_scales: &HashMap<String, Scale>,
    prior_scales: &HashMap<String, Scale>,
) -> Option<Change> {
    let now = now?;
    let prior_person = prior_person?;
    let was = score_person(config, &prior_person.factors, prior_scales)?;
    let total = now.score - was.score;
    let from_you = counterfactual(config, &person.factors, prior_scales);
    let from_team = counterfactual(config, &prior_person.factors, now_scales);
    let (from_you, from_team) = match (from_you, from_team) {
        (Some(you_score), Some(team_score)) => {
            let you = f64::midpoint(
                f64::from(you_score - was.score),
                f64::from(now.score - team_score),
            );
            let you = round_i32(you);
            Some((Some(you), Some(total - you)))
        }
        _ => None,
    }
    .unwrap_or((None, None));
    Some(Change {
        was: was.score,
        now: now.score,
        total,
        from_you,
        from_team,
        pillars: pillar_deltas(&was.pillars, &now.pillars),
    })
}

fn counterfactual(
    config: &ScoringConfig,
    factors: &std::collections::BTreeMap<String, f64>,
    scales: &HashMap<String, Scale>,
) -> Option<i32> {
    score_person(config, factors, scales).map(|scored| scored.score)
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
    for (place, index) in order.iter().enumerate() {
        let rank = u32::try_from(place + 1).unwrap_or(u32::MAX);
        people[*index].rank = Some(rank);
    }
    let aheads: Vec<Option<Ahead>> = order
        .iter()
        .enumerate()
        .map(|(place, index)| {
            if place == 0 {
                return None;
            }
            let better = order[place - 1];
            ahead_of(&people[better], &people[*index])
        })
        .collect();
    for (place, index) in order.iter().enumerate() {
        people[*index].ahead.clone_from(&aheads[place]);
    }
}

fn ahead_of(better: &PersonReport, person: &PersonReport) -> Option<Ahead> {
    let gap = better.score.unwrap_or(0) - person.score.unwrap_or(0);
    let pillar = better.pillars.iter().max_by_key(|candidate| {
        let yours = person
            .pillars
            .iter()
            .find(|item| item.id == candidate.id)
            .map_or(0, |item| item.points);
        candidate.points - yours
    })?;
    let yours = person.pillars.iter().find(|item| item.id == pillar.id);
    let factor = pillar.factors.iter().max_by(|left, right| {
        let gap_of = |factor: &FactorScore| {
            let other = yours
                .and_then(|item| item.factors.iter().find(|one| one.id == factor.id))
                .map_or(0.0, |one| one.percentile);
            factor.percentile - other
        };
        gap_of(left).total_cmp(&gap_of(right))
    });
    Some(Ahead {
        person_id: better.id.clone(),
        name: better.name.clone(),
        rank: better.rank.unwrap_or(0),
        gap,
        pillar_id: pillar.id.clone(),
        pillar_label: pillar.label.clone(),
        factor_id: factor.map(|item| item.id.clone()),
        factor_label: factor.map(|item| item.label.clone()),
        unit: factor.and_then(|item| item.unit.clone()),
        you: factor.and_then(|item| {
            yours.and_then(|pillar| {
                pillar
                    .factors
                    .iter()
                    .find(|one| one.id == item.id)
                    .map(|one| one.raw)
            })
        }),
        them: factor.map(|item| item.raw),
    })
}

fn context_of(config: &ScoringConfig, person: &InputPerson) -> Vec<ContextValue> {
    config
        .context
        .iter()
        .map(|metric| ContextValue {
            id: metric.id.clone(),
            label: metric.label.clone(),
            description: metric.description.clone(),
            format: match metric.format {
                super::ValueFormat::Number => "number".to_owned(),
                super::ValueFormat::Percent => "percent".to_owned(),
            },
            value: person.context.get(&metric.id).copied(),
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

fn band_of(bands: &[super::Band], score: i32) -> Option<&super::Band> {
    let score = u8::try_from(score.clamp(0, 100)).unwrap_or(0);
    bands
        .iter()
        .filter(|band| band.min <= score)
        .max_by_key(|band| band.min)
}

fn quantile(sorted: &[f64], percent: u8) -> f64 {
    let last = sorted.len().saturating_sub(1);
    let product = last.saturating_mul(usize::from(percent));
    let lo = product / 100;
    let rem = product % 100;
    let hi = if rem == 0 { lo } else { lo + 1 }.min(last);
    let low = sorted.get(lo).copied().unwrap_or(0.0);
    let high = sorted.get(hi).copied().unwrap_or(low);
    let fraction = f64::from(u8::try_from(rem).unwrap_or(0));
    low + (high - low) * fraction / 100.0
}

fn median_of(sorted: &[f64]) -> f64 {
    let len = sorted.len();
    if len == 0 {
        return 0.0;
    }
    let mid = len / 2;
    if len % 2 == 1 {
        return sorted[mid];
    }
    f64::midpoint(sorted[mid - 1], sorted[mid])
}

fn round_i32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let rounded = value.round();
    if rounded > f64::from(i32::MAX) || rounded < f64::from(i32::MIN) {
        return 0;
    }
    #[expect(clippy::cast_possible_truncation)]
    {
        rounded as i32
    }
}

fn usize_as_f64(value: usize) -> f64 {
    u32::try_from(value).map_or(f64::from(u32::MAX), f64::from)
}
