use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::{Formula, InputPerson, source_key};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RosterPerson {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RawValue {
    pub(crate) person: String,
    pub(crate) key: String,
    pub(crate) value: f64,
}

struct Wanted<'a> {
    id: &'a str,
    key: String,
}

pub(crate) fn assemble(
    formula: &Formula,
    roster: &[RosterPerson],
    values: &[RawValue],
) -> Vec<InputPerson> {
    let mut by_person: HashMap<&str, HashMap<&str, f64>> = HashMap::new();
    for value in values {
        if !value.value.is_finite() {
            continue;
        }
        by_person
            .entry(value.person.as_str())
            .or_default()
            .insert(value.key.as_str(), value.value);
    }

    let wanted = wanted_metrics(formula);
    let mut people = Vec::with_capacity(roster.len());
    let mut seen = std::collections::HashSet::new();
    for person in roster {
        if !seen.insert(person.id.as_str()) {
            continue;
        }
        let found = by_person.get(person.id.as_str());
        let name = person.name.trim();
        people.push(InputPerson {
            id: person.id.clone(),
            name: if name.is_empty() {
                person.id.clone()
            } else {
                name.to_owned()
            },
            values: take(&wanted, found),
        });
    }
    people
}

fn wanted_metrics(formula: &Formula) -> Vec<Wanted<'_>> {
    formula
        .pillars
        .iter()
        .flat_map(|pillar| &pillar.metrics)
        .map(|metric| Wanted {
            id: metric.id.as_str(),
            key: source_key(&metric.source),
        })
        .collect()
}

fn take(wanted: &[Wanted<'_>], found: Option<&HashMap<&str, f64>>) -> BTreeMap<String, f64> {
    let mut values = BTreeMap::new();
    let Some(found) = found else {
        return values;
    };
    for item in wanted {
        if let Some(value) = found.get(item.key.as_str()) {
            values.insert(item.id.to_owned(), *value);
        }
    }
    values
}
