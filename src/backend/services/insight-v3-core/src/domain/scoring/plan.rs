use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};
use uuid::Uuid;

use super::{ConfigError, Normalization, ScoringConfig};

const MAX_COHORTS: usize = 12;
const MAX_TITLES: usize = 200;
const MAX_REASON: usize = 200;

pub(crate) const SUPPORTED_HR_SOURCES: [&str; 3] = ["active-directory", "bamboohr", "ms-entra"];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScoringPlan {
    pub(crate) notes: String,
    pub(crate) experimental: bool,
    pub(crate) show_ranks: bool,
    pub(crate) min_cohort_size: u32,
    pub(crate) min_eligible: u32,
    pub(crate) min_visible_stats: u32,
    pub(crate) min_available_weight: u32,
    pub(crate) constant_metrics_count: bool,
    pub(crate) hr_source: Option<String>,
    pub(crate) default_cohort: Option<String>,
    pub(crate) cohorts: Vec<Cohort>,
    pub(crate) person_overrides: Vec<PersonOverride>,
    pub(crate) title_aliases: Vec<TitleAlias>,
    pub(crate) retired_cohort_ids: Vec<String>,
    pub(crate) scoring_compat_id: String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Coverage {
    pub(crate) min_weight: u32,
    pub(crate) constant_metrics_count: bool,
}

impl Coverage {
    pub(crate) const V1: Self = Self {
        min_weight: 0,
        constant_metrics_count: true,
    };
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cohort {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) job_titles: Vec<String>,
    pub(crate) formula: ScoringConfig,
    pub(crate) formula_revision: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PersonOverride {
    pub(crate) person_id: Uuid,
    pub(crate) cohort_id: String,
    pub(crate) reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TitleAlias {
    pub(crate) from: String,
    pub(crate) to: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MatchedBy {
    Override,
    JobTitle,
    Default,
    Unmapped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Assignment {
    pub(crate) person_id: String,
    pub(crate) cohort_id: Option<String>,
    pub(crate) matched_by: MatchedBy,
    pub(crate) job_title: Option<String>,
    pub(crate) job_title_source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceTitle {
    pub(crate) source_type: String,
    pub(crate) job_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviewPerson {
    pub(crate) person_id: String,
    pub(crate) titles: Vec<SourceTitle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Preview {
    pub(crate) cohorts: Vec<CohortPreview>,
    pub(crate) titles: Vec<TitlePreview>,
    pub(crate) too_small: Vec<String>,
    pub(crate) unmapped_people: usize,
    pub(crate) unmapped_titles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CohortPreview {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) people: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TitlePreview {
    pub(crate) job_title: String,
    pub(crate) people: usize,
    pub(crate) cohort_id: Option<String>,
    pub(crate) matched_by: MatchedBy,
}

impl ScoringPlan {
    pub(crate) fn coverage(&self) -> Coverage {
        Coverage {
            min_weight: self.min_available_weight,
            constant_metrics_count: self.constant_metrics_count,
        }
    }

    pub(crate) fn parse(value: Value) -> Result<Self, ConfigError> {
        let Some(object) = value.as_object() else {
            return Err(invalid("the scoring plan is an object"));
        };
        if object.get("schema_version").and_then(Value::as_u64) == Some(2) {
            return parse_v2(object);
        }
        let config = ScoringConfig::parse(value)?;
        Ok(from_v1(config))
    }

    pub(crate) fn safe_v1_projection(&self) -> bool {
        self.cohorts.len() == 1
            && self
                .cohorts
                .iter()
                .all(|cohort| cohort.job_titles.is_empty())
            && self.person_overrides.is_empty()
            && self.title_aliases.is_empty()
            && self.default_cohort.is_some()
    }
}

pub(crate) fn from_v1(config: ScoringConfig) -> ScoringPlan {
    let mut formula = config.clone();
    formula.normalization = Normalization::CohortRelative;
    formula.notes.clear();
    formula.scoring_version = None;
    let plan = ScoringPlan {
        notes: config.notes,
        experimental: true,
        show_ranks: config.show_ranks,
        min_cohort_size: config.min_peers,
        min_eligible: config.min_peers,
        min_visible_stats: 1,
        min_available_weight: Coverage::V1.min_weight,
        constant_metrics_count: Coverage::V1.constant_metrics_count,
        hr_source: None,
        default_cohort: Some("general".to_owned()),
        cohorts: vec![Cohort {
            id: "general".to_owned(),
            label: "General".to_owned(),
            job_titles: Vec::new(),
            formula,
            formula_revision: 1,
        }],
        person_overrides: Vec::new(),
        title_aliases: Vec::new(),
        retired_cohort_ids: Vec::new(),
        scoring_compat_id: String::new(),
    };
    finish(plan)
}

pub(crate) fn assign(
    plan: &ScoringPlan,
    people: &[PreviewPerson],
    available_sources: &[&str],
) -> Vec<Assignment> {
    let source = effective_source(plan, available_sources);
    people
        .iter()
        .map(|person| assign_one(plan, person, source.as_deref()))
        .collect()
}

pub(crate) fn preview(
    plan: &ScoringPlan,
    people: &[PreviewPerson],
    available_sources: &[&str],
) -> Preview {
    let assignments = assign(plan, people, available_sources);
    let mut cohort_people: BTreeMap<&str, usize> = BTreeMap::new();
    for cohort in &plan.cohorts {
        cohort_people.insert(cohort.id.as_str(), 0);
    }
    let mut title_people: BTreeMap<String, (usize, Option<String>, MatchedBy)> = BTreeMap::new();
    let mut unmapped_people = 0;
    for assignment in &assignments {
        match assignment.cohort_id.as_deref() {
            Some(cohort) => {
                *cohort_people.entry(cohort).or_default() += 1;
            }
            None => unmapped_people += 1,
        }
        if let Some(title) = &assignment.job_title {
            let entry = title_people.entry(title.clone()).or_insert((
                0,
                assignment.cohort_id.clone(),
                assignment.matched_by,
            ));
            entry.0 += 1;
        }
    }
    let cohorts = plan
        .cohorts
        .iter()
        .map(|cohort| CohortPreview {
            id: cohort.id.clone(),
            label: cohort.label.clone(),
            people: cohort_people.get(cohort.id.as_str()).copied().unwrap_or(0),
        })
        .collect();
    let too_small = plan
        .cohorts
        .iter()
        .filter(|cohort| {
            let people = u32::try_from(cohort_people.get(cohort.id.as_str()).copied().unwrap_or(0))
                .unwrap_or(u32::MAX);
            people > 0 && people < plan.min_cohort_size
        })
        .map(|cohort| cohort.id.clone())
        .collect();
    let titles: Vec<TitlePreview> = title_people
        .into_iter()
        .map(
            |(job_title, (people, cohort_id, matched_by))| TitlePreview {
                job_title,
                people,
                cohort_id,
                matched_by,
            },
        )
        .collect();
    let unmapped_titles = titles
        .iter()
        .filter(|title| title.matched_by == MatchedBy::Unmapped)
        .map(|title| title.job_title.clone())
        .collect();
    Preview {
        cohorts,
        titles,
        too_small,
        unmapped_people,
        unmapped_titles,
    }
}

fn effective_source(plan: &ScoringPlan, available_sources: &[&str]) -> Option<String> {
    if let Some(source) = &plan.hr_source {
        return Some(source.clone());
    }
    if available_sources.len() == 1 {
        return available_sources.first().map(|source| (*source).to_owned());
    }
    None
}

fn assign_one(plan: &ScoringPlan, person: &PreviewPerson, source: Option<&str>) -> Assignment {
    if let Some(override_) = plan
        .person_overrides
        .iter()
        .find(|item| item.person_id.to_string() == person.person_id)
    {
        let claim = title_from(person, source);
        return Assignment {
            person_id: person.person_id.clone(),
            cohort_id: Some(override_.cohort_id.clone()),
            matched_by: MatchedBy::Override,
            job_title: claim.as_ref().map(|item| item.1.clone()),
            job_title_source: claim.as_ref().map(|item| item.0.clone()),
        };
    }
    if let Some((source_type, title)) = title_from(person, source) {
        let key = title_key(&apply_alias(plan, &title_key(&title)));
        if let Some(cohort) = plan
            .cohorts
            .iter()
            .find(|cohort| cohort.job_titles.iter().any(|rule| title_key(rule) == key))
        {
            return Assignment {
                person_id: person.person_id.clone(),
                cohort_id: Some(cohort.id.clone()),
                matched_by: MatchedBy::JobTitle,
                job_title: Some(title),
                job_title_source: Some(source_type),
            };
        }
        if plan.default_cohort.is_none() {
            return Assignment {
                person_id: person.person_id.clone(),
                cohort_id: None,
                matched_by: MatchedBy::Unmapped,
                job_title: Some(title),
                job_title_source: Some(source_type),
            };
        }
    }
    if let Some(cohort) = &plan.default_cohort {
        let claim = title_from(person, source);
        return Assignment {
            person_id: person.person_id.clone(),
            cohort_id: Some(cohort.clone()),
            matched_by: MatchedBy::Default,
            job_title: claim.as_ref().map(|item| item.1.clone()),
            job_title_source: claim.as_ref().map(|item| item.0.clone()),
        };
    }
    let claim = title_from(person, source);
    Assignment {
        person_id: person.person_id.clone(),
        cohort_id: None,
        matched_by: MatchedBy::Unmapped,
        job_title: claim.as_ref().map(|item| item.1.clone()),
        job_title_source: claim.as_ref().map(|item| item.0.clone()),
    }
}

fn title_from(person: &PreviewPerson, source: Option<&str>) -> Option<(String, String)> {
    let source = source?;
    person
        .titles
        .iter()
        .find(|title| title.source_type == source && !title.job_title.trim().is_empty())
        .map(|title| (title.source_type.clone(), title.job_title.clone()))
}

fn apply_alias(plan: &ScoringPlan, key: &str) -> String {
    plan.title_aliases
        .iter()
        .find(|alias| title_key(&alias.from) == key)
        .map_or_else(|| key.to_owned(), |alias| title_key(&alias.to))
}

fn parse_v2(object: &Map<String, Value>) -> Result<ScoringPlan, ConfigError> {
    let notes = string_field(object, "notes").unwrap_or_default();
    let experimental = bool_field(object, "experimental").unwrap_or(true);
    let show_ranks = bool_field(object, "show_ranks").unwrap_or(true);
    let min_cohort_size = number_field(object, "min_cohort_size").unwrap_or(5);
    let min_eligible = number_field(object, "min_eligible").unwrap_or(4);
    let min_visible_stats = number_field(object, "min_visible_stats").unwrap_or(3);
    let min_available_weight = number_field(object, "min_available_weight").unwrap_or(60);
    let hr_source = optional_string(object, "hr_source")?;
    if hr_source.is_none() {
        return Err(invalid(&format!(
            "hr_source names the HR connector whose job titles place people, one of {}",
            SUPPORTED_HR_SOURCES.join(", ")
        )));
    }
    let default_cohort = optional_string(object, "default_cohort")?;
    let cohorts = object
        .get("cohorts")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("the plan names its cohorts"))?
        .iter()
        .map(parse_cohort)
        .collect::<Result<Vec<_>, _>>()?;
    let person_overrides = object
        .get("person_overrides")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(parse_override)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let title_aliases = object
        .get("title_aliases")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(parse_alias).collect::<Result<Vec<_>, _>>())
        .transpose()?
        .unwrap_or_default();
    let retired_cohort_ids = object
        .get("retired_cohort_ids")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(ToOwned::to_owned)
                        .ok_or_else(|| invalid("a retired cohort id is text"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let plan = ScoringPlan {
        notes: bounded(&notes, "notes", 500)?,
        experimental,
        show_ranks,
        min_cohort_size,
        min_eligible,
        min_visible_stats,
        min_available_weight,
        constant_metrics_count: false,
        hr_source,
        default_cohort,
        cohorts,
        person_overrides,
        title_aliases,
        retired_cohort_ids,
        scoring_compat_id: String::new(),
    };
    check_plan(&plan)?;
    Ok(finish(plan))
}

fn parse_cohort(value: &Value) -> Result<Cohort, ConfigError> {
    let Some(object) = value.as_object() else {
        return Err(invalid("a cohort is an object"));
    };
    let id = super::slug(&required_string(object, "id")?, "cohort id")?;
    let label = bounded(&required_string(object, "label")?, "label", 80)?;
    if label.is_empty() {
        return Err(invalid("a label is required"));
    }
    let job_titles = object
        .get("job_titles")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("a cohort names its job titles"))?
        .iter()
        .map(|title| {
            title
                .as_str()
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(ToOwned::to_owned)
                .ok_or_else(|| invalid("a job title is text"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut formula = object
        .get("formula")
        .cloned()
        .ok_or_else(|| invalid("a cohort has a formula"))?;
    prepare_formula(&mut formula)?;
    let formula = ScoringConfig::parse(formula)?;
    if formula.normalization != Normalization::CohortRelative {
        return Err(invalid("a cohort formula uses cohort_relative"));
    }
    let formula_revision = object
        .get("formula_revision")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if formula_revision == 0 || formula_revision > u64::from(u32::MAX) {
        return Err(invalid("formula_revision starts at 1"));
    }
    Ok(Cohort {
        id,
        label,
        job_titles,
        formula,
        formula_revision: u32::try_from(formula_revision).unwrap_or(1),
    })
}

fn prepare_formula(value: &mut Value) -> Result<(), ConfigError> {
    let Some(object) = value.as_object_mut() else {
        return Err(invalid("a formula is an object"));
    };
    if let Some(metrics) = object.remove("metrics") {
        object.insert("factors".to_owned(), metrics);
    }
    if let Some(min_metrics) = object.remove("min_metrics") {
        object.insert("min_factors".to_owned(), min_metrics);
    }
    rename_pillar_metrics(object);
    object
        .entry("notes")
        .or_insert(Value::String(String::new()));
    object.entry("show_ranks").or_insert(Value::Bool(true));
    Ok(())
}

fn rename_pillar_metrics(object: &mut Map<String, Value>) {
    let Some(pillars) = object.get_mut("pillars").and_then(Value::as_array_mut) else {
        return;
    };
    for pillar in pillars {
        let Some(pillar) = pillar.as_object_mut() else {
            continue;
        };
        if let Some(metrics) = pillar.remove("metrics") {
            pillar.insert("factors".to_owned(), metrics);
        }
    }
}

fn check_plan(plan: &ScoringPlan) -> Result<(), ConfigError> {
    if plan.cohorts.is_empty() || plan.cohorts.len() > MAX_COHORTS {
        return Err(invalid("name between 1 and 12 cohorts"));
    }
    for cohort in &plan.cohorts {
        if plan.retired_cohort_ids.iter().any(|id| id == &cohort.id) {
            return Err(invalid("a removed cohort id stays retired"));
        }
    }
    if plan.min_eligible < 2 {
        return Err(invalid("min_eligible is at least 2"));
    }
    if plan.min_visible_stats < 1 {
        return Err(invalid("min_visible_stats is at least 1"));
    }
    if !(1..=100).contains(&plan.min_available_weight) {
        return Err(invalid("min_available_weight is from 1 to 100"));
    }
    if let Some(source) = plan.hr_source.as_deref()
        && !SUPPORTED_HR_SOURCES.contains(&source)
    {
        return Err(invalid("hr_source is not a supported HR connector"));
    }
    let mut ids = HashSet::new();
    let mut titles = HashSet::new();
    for cohort in &plan.cohorts {
        if !ids.insert(cohort.id.clone()) {
            return Err(invalid("a cohort id is used twice"));
        }
        if cohort.job_titles.len() > MAX_TITLES {
            return Err(invalid("a cohort lists at most 200 job titles"));
        }
        if plan.min_cohort_size < cohort.formula.min_peers || plan.min_cohort_size < 2 {
            return Err(invalid(
                "min_cohort_size is at least 2 and at least each formula min_peers",
            ));
        }
        for title in &cohort.job_titles {
            if !titles.insert(title_key(title)) {
                return Err(invalid("one job title is in two cohorts"));
            }
        }
    }
    if let Some(default_cohort) = plan.default_cohort.as_deref()
        && !ids.contains(default_cohort)
    {
        return Err(invalid("default_cohort names a cohort"));
    }
    let mut people = HashSet::new();
    for item in &plan.person_overrides {
        if !ids.contains(&item.cohort_id) {
            return Err(invalid("a person override names a cohort"));
        }
        if !people.insert(item.person_id) {
            return Err(invalid("a person has one override"));
        }
    }
    let mut alias_from = HashSet::new();
    for alias in &plan.title_aliases {
        if !alias_from.insert(title_key(&alias.from)) {
            return Err(invalid("a title alias is listed twice"));
        }
    }
    Ok(())
}

fn finish(mut plan: ScoringPlan) -> ScoringPlan {
    plan.scoring_compat_id = compat_id(&plan);
    plan
}

pub(crate) fn carry_forward(
    previous: &ScoringPlan,
    plan: &mut ScoringPlan,
) -> Result<(), ConfigError> {
    let mut retired: HashSet<String> = previous.retired_cohort_ids.iter().cloned().collect();
    for cohort in &previous.cohorts {
        if !plan.cohorts.iter().any(|item| item.id == cohort.id) {
            retired.insert(cohort.id.clone());
        }
    }
    for cohort in &plan.cohorts {
        if retired.contains(&cohort.id) {
            return Err(invalid("a removed cohort id stays retired"));
        }
    }
    let mut retired_ids: Vec<String> = retired.into_iter().collect();
    retired_ids.sort();
    plan.retired_cohort_ids = retired_ids;
    for cohort in &mut plan.cohorts {
        let Some(older) = previous.cohorts.iter().find(|item| item.id == cohort.id) else {
            continue;
        };
        if formula_core(&older.formula) == formula_core(&cohort.formula) {
            cohort.formula_revision = older.formula_revision;
        } else {
            cohort.formula_revision = older.formula_revision.saturating_add(1);
        }
    }
    plan.scoring_compat_id = compat_id(plan);
    Ok(())
}

fn formula_core(formula: &ScoringConfig) -> String {
    let mut text = format!(
        "{:?}|{:?}|{}|{}|{}|{}",
        formula.normalization,
        formula.decomposition,
        formula.winsor_low,
        formula.winsor_high,
        formula.min_factors,
        formula.min_peers
    );
    for band in &formula.bands {
        text.push('|');
        text.push_str(&band.id);
        text.push(':');
        text.push_str(&band.min.to_string());
    }
    let mut pillars: Vec<_> = formula.pillars.iter().collect();
    pillars.sort_by(|left, right| left.id.cmp(&right.id));
    for pillar in pillars {
        text.push('|');
        text.push_str(&pillar.id);
        text.push(':');
        text.push_str(&pillar.weight.to_string());
        let mut factors: Vec<_> = pillar.factors.iter().collect();
        factors.sort_by(|left, right| left.id.cmp(&right.id));
        for factor in factors {
            text.push('|');
            text.push_str(&factor.id);
            text.push(':');
            text.push_str(&factor.weight.to_string());
            text.push(':');
            text.push_str(direction_key(factor.direction));
            text.push(':');
            text.push_str(&source_key(&factor.source));
        }
    }
    text
}

fn direction_key(direction: super::Direction) -> &'static str {
    match direction {
        super::Direction::HigherIsBetter => "higher_is_better",
        super::Direction::LowerIsBetter => "lower_is_better",
    }
}

fn source_key(source: &super::FactorSource) -> String {
    match source {
        super::FactorSource::Builtin { metric_key } => format!("builtin:{metric_key}"),
        super::FactorSource::Personal { metric_id } => format!("personal:{metric_id}"),
    }
}

fn compat_id(plan: &ScoringPlan) -> String {
    let mut cohorts: Vec<&Cohort> = plan.cohorts.iter().collect();
    cohorts.sort_by(|left, right| left.id.cmp(&right.id));
    let cohorts: Vec<Value> = cohorts
        .into_iter()
        .map(|cohort| {
            let mut titles: Vec<String> = cohort
                .job_titles
                .iter()
                .map(|title| title_key(title))
                .collect();
            titles.sort();
            serde_json::json!([cohort.id, titles, formula_core(&cohort.formula)])
        })
        .collect();
    let mut overrides = plan.person_overrides.clone();
    overrides.sort_by_key(|item| item.person_id);
    let overrides: Vec<Value> = overrides
        .iter()
        .map(|item| serde_json::json!([item.person_id.to_string(), item.cohort_id]))
        .collect();
    let mut aliases = plan.title_aliases.clone();
    aliases.sort_by_key(|alias| title_key(&alias.from));
    let aliases: Vec<Value> = aliases
        .iter()
        .map(|alias| serde_json::json!([title_key(&alias.from), title_key(&alias.to)]))
        .collect();
    let text = serde_json::json!([
        plan.hr_source,
        plan.min_eligible,
        plan.min_cohort_size,
        plan.min_available_weight,
        plan.default_cohort,
        cohorts,
        overrides,
        aliases,
    ])
    .to_string();
    format!("{:016x}", fnv(text.as_bytes()))
}

fn fnv(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub(crate) fn v1_list_needs_cohort(
    schema: Option<&str>,
    cohort_id: Option<&str>,
    plan: &ScoringPlan,
) -> bool {
    schema == Some("v1") && plan.cohorts.len() > 1 && cohort_id.is_none()
}

pub(crate) fn is_v2_document(document: &Value) -> bool {
    document.get("schema_version").and_then(Value::as_u64) == Some(2)
}

pub(crate) fn title_key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn required_string(object: &Map<String, Value>, field: &str) -> Result<String, ConfigError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| invalid(&format!("{field} is text")))
}

fn optional_string(
    object: &Map<String, Value>,
    field: &str,
) -> Result<Option<String>, ConfigError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.trim().is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.trim().to_owned())),
        Some(_) => Err(invalid(&format!("{field} is text"))),
    }
}

fn string_field(object: &Map<String, Value>, field: &str) -> Option<String> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn bool_field(object: &Map<String, Value>, field: &str) -> Option<bool> {
    object.get(field).and_then(Value::as_bool)
}

fn number_field(object: &Map<String, Value>, field: &str) -> Option<u32> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
}

fn bounded(value: &str, field: &str, max: usize) -> Result<String, ConfigError> {
    let trimmed = value.trim();
    if trimmed.chars().count() > max {
        return Err(invalid(&format!("{field} is at most {max} characters")));
    }
    Ok(trimmed.to_owned())
}

fn parse_override(value: &Value) -> Result<PersonOverride, ConfigError> {
    let Some(object) = value.as_object() else {
        return Err(invalid("a person override is an object"));
    };
    let person_id = required_string(object, "person_id")?;
    let person_id = Uuid::parse_str(person_id.trim())
        .map_err(|_| invalid("a person override names a person id"))?;
    let cohort_id = super::slug(&required_string(object, "cohort_id")?, "cohort id")?;
    let reason = bounded(&required_string(object, "reason")?, "reason", MAX_REASON)?;
    if reason.is_empty() {
        return Err(invalid("a person override needs a reason"));
    }
    Ok(PersonOverride {
        person_id,
        cohort_id,
        reason,
    })
}

fn parse_alias(value: &Value) -> Result<TitleAlias, ConfigError> {
    let Some(object) = value.as_object() else {
        return Err(invalid("a title alias is an object"));
    };
    let from = required_string(object, "from")?;
    let to = required_string(object, "to")?;
    if from.trim().is_empty() || to.trim().is_empty() {
        return Err(invalid("a title alias names both titles"));
    }
    Ok(TitleAlias {
        from: from.trim().to_owned(),
        to: to.trim().to_owned(),
    })
}

fn invalid(message: &str) -> ConfigError {
    ConfigError::Invalid(message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn formula() -> Value {
        json!({
            "normalization": "cohort_relative",
            "decomposition": "shapley",
            "winsor_low": 5,
            "winsor_high": 95,
            "min_metrics": 1,
            "min_peers": 4,
            "bands": [
                {"id": "building", "label": "Building", "min": 0},
                {"id": "strong", "label": "Strong", "min": 70}
            ],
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
            }],
            "context": []
        })
    }

    fn plan(extra_titles: bool) -> Value {
        let mut developer = json!({
            "id": "developer",
            "label": "Developer",
            "job_titles": ["Software Engineer", "Senior Software Engineer", "Backend Developer"],
            "formula": formula()
        });
        let sales_formula = formula();
        let sales = json!({
            "id": "sales",
            "label": "Sales",
            "job_titles": ["Account Executive"],
            "formula": sales_formula
        });
        if extra_titles && let Some(titles) = developer["job_titles"].as_array_mut() {
            titles.push(json!("Account Executive"));
        }
        json!({
            "schema_version": 2,
            "notes": "Coaching context. Not a rating.",
            "experimental": true,
            "show_ranks": true,
            "hr_source": "bamboohr",
            "cohorts": [developer, sales]
        })
    }

    fn person(id: &str, source: &str, title: &str) -> PreviewPerson {
        PreviewPerson {
            person_id: id.to_owned(),
            titles: vec![SourceTitle {
                source_type: source.to_owned(),
                job_title: title.to_owned(),
            }],
        }
    }

    #[test]
    fn a_v1_document_becomes_one_default_cohort() {
        let config = super::super::default_config();
        let value = serde_json::to_value(&config).unwrap_or(Value::Null);
        let plan = ScoringPlan::parse(value).unwrap_or_else(|error| panic!("{error}"));

        assert!(plan.safe_v1_projection());
        assert_eq!(plan.default_cohort.as_deref(), Some("general"));
        assert_eq!(plan.cohorts.len(), 1);
        assert!(plan.cohorts[0].job_titles.is_empty());
        assert_eq!(
            plan.cohorts[0].formula.normalization,
            Normalization::CohortRelative
        );
    }

    #[test]
    fn the_same_title_in_two_cohorts_is_refused() {
        let Err(error) = ScoringPlan::parse(plan(true)) else {
            panic!("a repeated title was saved");
        };
        assert!(error.to_string().contains("two cohorts"), "{error}");
    }

    #[test]
    fn an_unsupported_hr_source_is_refused() {
        let mut body = plan(false);
        body["hr_source"] = json!("workday");
        let Err(error) = ScoringPlan::parse(body) else {
            panic!("an unsupported source was saved");
        };
        assert!(error.to_string().contains("hr_source"), "{error}");
    }

    #[test]
    fn a_title_assigns_only_the_named_source_and_ignores_case() {
        let plan = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let people = [
            person("1", "bamboohr", "senior  software engineer"),
            person("2", "ms-entra", "Software Engineer"),
            person("3", "bamboohr", "Account Executive"),
            person("4", "bamboohr", "  software   ENGINEER "),
        ];
        let assigned = assign(&plan, &people, &["bamboohr", "ms-entra"]);

        assert_eq!(assigned[0].cohort_id.as_deref(), Some("developer"));
        assert_eq!(assigned[0].matched_by, MatchedBy::JobTitle);
        assert_eq!(assigned[1].matched_by, MatchedBy::Unmapped);
        assert_eq!(assigned[1].cohort_id, None);
        assert_eq!(assigned[2].cohort_id.as_deref(), Some("sales"));
        assert_eq!(assigned[3].cohort_id.as_deref(), Some("developer"));
    }

    #[test]
    fn an_override_wins_and_a_missing_default_leaves_the_person_unmapped() {
        let mut body = plan(false);
        body["person_overrides"] = json!([{
            "person_id": "00000000-0000-4000-8000-000000000001",
            "cohort_id": "sales",
            "reason": "Acting sales"
        }]);
        let plan = ScoringPlan::parse(body).unwrap_or_else(|error| panic!("{error}"));
        let people = [
            person(
                "00000000-0000-4000-8000-000000000001",
                "bamboohr",
                "Software Engineer",
            ),
            person("2", "bamboohr", "Office Manager"),
        ];
        let assigned = assign(&plan, &people, &["bamboohr"]);

        assert_eq!(assigned[0].matched_by, MatchedBy::Override);
        assert_eq!(assigned[0].cohort_id.as_deref(), Some("sales"));
        assert_eq!(assigned[1].matched_by, MatchedBy::Unmapped);
        assert_eq!(assigned[1].cohort_id, None);
    }

    #[test]
    fn a_cohort_plan_names_its_hr_source() {
        let mut body = plan(false);
        if let Some(object) = body.as_object_mut() {
            object.remove("hr_source");
        }

        let error = ScoringPlan::parse(body)
            .err()
            .map(|error| error.to_string());

        assert!(
            error
                .as_deref()
                .is_some_and(|text| text.contains("hr_source")),
            "{error:?}"
        );
    }

    #[test]
    fn a_second_hr_source_keeps_the_named_source_titles() {
        let plan = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let people = [person("1", "bamboohr", "Software Engineer")];

        let many = preview(&plan, &people, &["bamboohr", "ms-entra"]);

        assert_eq!(many.unmapped_people, 0);
        assert_eq!(many.cohorts[0].people, 1);
    }

    #[test]
    fn a_change_of_hr_source_changes_the_compatibility_id() {
        let first = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let mut body = plan(false);
        body["hr_source"] = json!("ms-entra");
        let second = ScoringPlan::parse(body).unwrap_or_else(|error| panic!("{error}"));

        assert_ne!(first.scoring_compat_id, second.scoring_compat_id);
        let again = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(first.scoring_compat_id, again.scoring_compat_id);
    }

    #[test]
    fn only_a_v1_list_without_a_cohort_asks_for_one() {
        let plan = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));

        assert!(v1_list_needs_cohort(Some("v1"), None, &plan));
        assert!(!v1_list_needs_cohort(Some("v1"), Some("developer"), &plan));
        assert!(!v1_list_needs_cohort(None, None, &plan));
        assert!(!v1_list_needs_cohort(Some("v2"), None, &plan));
    }

    #[test]
    fn a_label_or_a_note_does_not_change_the_compatibility_id() {
        let first = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let mut body = plan(false);
        body["notes"] = json!("A different note.");
        body["cohorts"][0]["label"] = json!("Engineers");
        body["cohorts"][0]["formula"]["pillars"][0]["label"] = json!("Delivery");
        let second = ScoringPlan::parse(body).unwrap_or_else(|error| panic!("{error}"));

        assert_eq!(first.scoring_compat_id, second.scoring_compat_id);
    }

    #[test]
    fn a_title_with_a_comma_and_two_titles_have_different_compatibility_ids() {
        let first = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let mut one = first.clone();
        one.cohorts[0].job_titles = vec!["Dev,Ops".to_owned()];
        let mut two = first;
        two.cohorts[0].job_titles = vec!["Dev".to_owned(), "Ops".to_owned()];

        assert_ne!(compat_id(&one), compat_id(&two));
    }

    #[test]
    fn a_title_case_or_a_context_metric_does_not_change_the_compatibility_id() {
        let first = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let mut second = first.clone();
        second.cohorts[0].job_titles[0] = second.cohorts[0].job_titles[0].to_uppercase();
        second.cohorts[0]
            .formula
            .context
            .push(crate::domain::scoring::ContextMetric {
                id: "commits".to_owned(),
                label: "Commits".to_owned(),
                description: String::new(),
                format: crate::domain::scoring::ValueFormat::Number,
                source: crate::domain::scoring::ContextSource::Value {
                    source: crate::domain::scoring::FactorSource::Builtin {
                        metric_key: "git.commits".to_owned(),
                    },
                },
            });

        assert_eq!(compat_id(&first), compat_id(&second));
    }

    #[test]
    fn a_formula_change_bumps_the_revision_and_a_removed_id_stays_retired() {
        let first = ScoringPlan::parse(plan(false)).unwrap_or_else(|error| panic!("{error}"));
        let mut renamed = first.clone();
        renamed.cohorts[0].label = "Engineers".to_owned();
        carry_forward(&first, &mut renamed).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(renamed.cohorts[0].formula_revision, 1);

        let mut weighted = first.clone();
        weighted.cohorts[0].formula.pillars[0].factors[0].weight = 90;
        carry_forward(&first, &mut weighted).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(weighted.cohorts[0].formula_revision, 2);

        let mut dropped = first.clone();
        dropped.cohorts.retain(|cohort| cohort.id != "sales");
        carry_forward(&first, &mut dropped).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(dropped.retired_cohort_ids, vec!["sales".to_owned()]);

        let err = carry_forward(&dropped, &mut first.clone());
        assert!(err.is_err(), "{err:?}");
    }
}
