use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use super::calculate::{Report, score};
use super::{Formula, InputPerson};

const MAX_REGEX: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum RuleError {
    #[error("case {case} is not a valid regex")]
    InvalidRegex { case: usize },
    #[error("case {case} is empty")]
    EmptyRegex { case: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MainRoleRule {
    pub(crate) id: Uuid,
    pub(crate) source: Option<String>,
    pub(crate) field: Option<String>,
    pub(crate) cases: Vec<RoleCase>,
    pub(crate) default_role_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RoleCase {
    pub(crate) regex: String,
    pub(crate) role_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PersonField {
    pub(crate) person_id: String,
    pub(crate) value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AdminMain {
    pub(crate) person_id: String,
    pub(crate) role_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoleSource {
    Admin,
    Rule,
    Default,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoleKind {
    Main,
    Additional,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedMain {
    pub(crate) person_id: String,
    pub(crate) role_id: Option<Uuid>,
    pub(crate) source: Option<RoleSource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PersonRole {
    pub(crate) id: Uuid,
    pub(crate) person_id: String,
    pub(crate) role_id: Option<Uuid>,
    pub(crate) kind: RoleKind,
    pub(crate) source: RoleSource,
    pub(crate) valid_from: Option<NaiveDate>,
    pub(crate) valid_to: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RoleScore {
    pub(crate) role_id: Uuid,
    pub(crate) report: Report,
}

pub(crate) fn normalize_rule(rule: &mut MainRoleRule) -> Result<(), RuleError> {
    rule.source = blank_to_none(rule.source.take());
    rule.field = blank_to_none(rule.field.take());
    for (index, case) in rule.cases.iter_mut().enumerate() {
        let pattern = case.regex.trim();
        if pattern.is_empty() {
            return Err(RuleError::EmptyRegex { case: index + 1 });
        }
        if pattern.chars().count() > MAX_REGEX {
            return Err(RuleError::InvalidRegex { case: index + 1 });
        }
        if RegexBuilder::new(pattern)
            .case_insensitive(true)
            .build()
            .is_err()
        {
            return Err(RuleError::InvalidRegex { case: index + 1 });
        }
        case.regex = pattern.to_owned();
    }
    Ok(())
}

pub(crate) fn resolve_main_roles(
    rule: &MainRoleRule,
    people: &[PersonField],
    admin: &[AdminMain],
) -> Result<Vec<ResolvedMain>, RuleError> {
    let mut check = rule.clone();
    normalize_rule(&mut check)?;
    let compiled = compile_cases(&check)?;
    let admin_by_person = admin_index(admin);
    let mut resolved = Vec::with_capacity(people.len());
    for person in people {
        resolved.push(resolve_one(&check, &compiled, person, &admin_by_person));
    }
    Ok(resolved)
}

pub(crate) fn change_allowed(valid_from: Option<NaiveDate>, window_start: NaiveDate) -> bool {
    valid_from.is_none_or(|date| date <= window_start)
}

pub(crate) fn apply_main_resolution(
    rows: &[PersonRole],
    resolved: &ResolvedMain,
    on: NaiveDate,
    run_published: bool,
) -> Vec<PersonRole> {
    let mut next = rows.to_vec();
    let open = open_main_index(&next, &resolved.person_id);
    if let Some(index) = open
        && next[index].role_id == resolved.role_id
    {
        if let Some(source) = resolved.source {
            next[index].source = source;
        }
        return next;
    }
    if let Some(index) = open {
        next[index].valid_to = Some(on);
    }
    let Some(source) = resolved.source else {
        return next;
    };
    let first = !next
        .iter()
        .any(|row| row.person_id == resolved.person_id && row.kind == RoleKind::Main);
    next.push(PersonRole {
        id: Uuid::now_v7(),
        person_id: resolved.person_id.clone(),
        role_id: resolved.role_id,
        kind: RoleKind::Main,
        source,
        valid_from: if first && !run_published {
            None
        } else {
            Some(on)
        },
        valid_to: None,
    });
    next
}

pub(crate) fn apply_run_resolutions(
    rows: &[PersonRole],
    resolved: &[ResolvedMain],
    rule: &MainRoleRule,
    on: NaiveDate,
    run_published: bool,
) -> Vec<PersonRole> {
    let mut next = rows.to_vec();
    for item in resolved {
        if admin_holds_main(&next, &item.person_id) || !rule_gives(rule, item) {
            continue;
        }
        next = apply_main_resolution(&next, item, on, run_published);
    }
    next
}

pub(crate) fn after_role_deleted(
    rows: &[PersonRole],
    current: &MainRoleRule,
    removed: Uuid,
    on: NaiveDate,
) -> (Vec<PersonRole>, MainRoleRule) {
    let mut next = rows.to_vec();
    let mut lose_main = Vec::new();
    for row in &mut next {
        if row.valid_to.is_some() || row.role_id != Some(removed) {
            continue;
        }
        row.valid_to = Some(on);
        if row.kind == RoleKind::Main {
            lose_main.push(row.person_id.clone());
        }
    }
    lose_main.sort();
    lose_main.dedup();
    for person_id in lose_main {
        next.push(PersonRole {
            id: Uuid::now_v7(),
            person_id,
            role_id: None,
            kind: RoleKind::Main,
            source: RoleSource::Admin,
            valid_from: Some(on),
            valid_to: None,
        });
    }
    let mut kept = current.clone();
    kept.cases.retain(|case| case.role_id != removed);
    if kept.default_role_id == Some(removed) {
        kept.default_role_id = None;
    }
    (next, kept)
}

pub(crate) fn peers_of(rows: &[PersonRole], role: Uuid) -> HashSet<String> {
    let mut mains = HashSet::new();
    let mut additional = HashSet::new();
    for row in rows {
        if row.valid_to.is_some() {
            continue;
        }
        match row.kind {
            RoleKind::Main => {
                if row.role_id.is_some() {
                    mains.insert(row.person_id.clone());
                }
                if row.role_id == Some(role) {
                    additional.insert(row.person_id.clone());
                }
            }
            RoleKind::Additional => {
                if row.role_id == Some(role) {
                    additional.insert(row.person_id.clone());
                }
            }
        }
    }
    additional.retain(|person| mains.contains(person));
    additional
}

pub(crate) fn score_assigned_roles(
    roles: &[(Uuid, Option<&Formula>)],
    people: &HashMap<Uuid, Vec<InputPerson>>,
    prior: &HashMap<Uuid, Vec<InputPerson>>,
    rows: &[PersonRole],
    fresh: &HashSet<(String, Uuid)>,
) -> Vec<RoleScore> {
    let mut scored = Vec::new();
    for (role_id, formula) in roles {
        let Some(formula) = formula else {
            continue;
        };
        let peers = peers_of(rows, *role_id);
        let now = in_peers(people.get(role_id).map_or(&[], Vec::as_slice), &peers);
        let earlier = in_peers(prior.get(role_id).map_or(&[], Vec::as_slice), &peers);
        let mut blocked = HashSet::new();
        for (person, role) in fresh {
            if role == role_id {
                blocked.insert(person.clone());
            }
        }
        scored.push(RoleScore {
            role_id: *role_id,
            report: score(formula, &now, &earlier, &blocked),
        });
    }
    scored
}

fn in_peers(people: &[InputPerson], peers: &HashSet<String>) -> Vec<InputPerson> {
    people
        .iter()
        .filter(|person| peers.contains(&person.id))
        .cloned()
        .collect()
}

fn resolve_one(
    rule: &MainRoleRule,
    cases: &[CompiledCase],
    person: &PersonField,
    admin: &HashMap<&str, Option<Uuid>>,
) -> ResolvedMain {
    if let Some(role_id) = admin.get(person.person_id.as_str()) {
        return ResolvedMain {
            person_id: person.person_id.clone(),
            role_id: *role_id,
            source: Some(RoleSource::Admin),
        };
    }
    if rule.field.is_some()
        && let Some(value) = person.value.as_deref()
        && let Some(role_id) = first_match(cases, value)
    {
        return ResolvedMain {
            person_id: person.person_id.clone(),
            role_id: Some(role_id),
            source: Some(RoleSource::Rule),
        };
    }
    if let Some(role_id) = rule.default_role_id {
        return ResolvedMain {
            person_id: person.person_id.clone(),
            role_id: Some(role_id),
            source: Some(RoleSource::Default),
        };
    }
    ResolvedMain {
        person_id: person.person_id.clone(),
        role_id: None,
        source: None,
    }
}

struct CompiledCase {
    pattern: regex::Regex,
    role_id: Uuid,
}

fn compile_cases(rule: &MainRoleRule) -> Result<Vec<CompiledCase>, RuleError> {
    let mut compiled = Vec::with_capacity(rule.cases.len());
    for (index, case) in rule.cases.iter().enumerate() {
        let pattern = RegexBuilder::new(&case.regex)
            .case_insensitive(true)
            .build()
            .map_err(|_| RuleError::InvalidRegex { case: index + 1 })?;
        compiled.push(CompiledCase {
            pattern,
            role_id: case.role_id,
        });
    }
    Ok(compiled)
}

fn first_match(cases: &[CompiledCase], value: &str) -> Option<Uuid> {
    cases
        .iter()
        .find(|case| case.pattern.is_match(value))
        .map(|case| case.role_id)
}

fn admin_index(admin: &[AdminMain]) -> HashMap<&str, Option<Uuid>> {
    let mut index = HashMap::new();
    for entry in admin {
        index.insert(entry.person_id.as_str(), entry.role_id);
    }
    index
}

fn admin_holds_main(rows: &[PersonRole], person: &str) -> bool {
    open_main_index(rows, person).is_some_and(|index| rows[index].source == RoleSource::Admin)
}

fn rule_gives(rule: &MainRoleRule, resolved: &ResolvedMain) -> bool {
    match resolved.source {
        Some(RoleSource::Admin) => false,
        Some(RoleSource::Rule) => rule
            .cases
            .iter()
            .any(|case| Some(case.role_id) == resolved.role_id),
        Some(RoleSource::Default) => rule.default_role_id == resolved.role_id,
        None => true,
    }
}

fn open_main_index(rows: &[PersonRole], person: &str) -> Option<usize> {
    rows.iter().position(|row| {
        row.person_id == person && row.kind == RoleKind::Main && row.valid_to.is_none()
    })
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}
