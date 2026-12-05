use std::collections::BTreeMap;

use sea_orm::prelude::DateTime;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct JobTitleClaim {
    pub source_type: String,
    pub job_title: String,
}

#[derive(Debug, Clone)]
pub struct JobTitleObservation {
    pub person_id: Uuid,
    pub source_type: String,
    pub job_title: String,
    pub created_at: DateTime,
    pub id: u64,
}

#[must_use]
pub fn latest_job_titles(rows: &[JobTitleObservation]) -> BTreeMap<Uuid, Vec<JobTitleClaim>> {
    let mut best: BTreeMap<(Uuid, &str), &JobTitleObservation> = BTreeMap::new();
    for row in rows {
        let key = (row.person_id, row.source_type.as_str());
        let replace = best
            .get(&key)
            .is_none_or(|current| (row.created_at, row.id) >= (current.created_at, current.id));
        if replace {
            best.insert(key, row);
        }
    }

    let mut claims: BTreeMap<Uuid, Vec<JobTitleClaim>> = BTreeMap::new();
    for ((person_id, _), row) in best {
        let title = row.job_title.trim();
        if title.is_empty() {
            continue;
        }
        claims.entry(person_id).or_default().push(JobTitleClaim {
            source_type: row.source_type.clone(),
            job_title: title.to_owned(),
        });
    }
    claims
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u32) -> DateTime {
        chrono::DateTime::UNIX_EPOCH.naive_utc() + chrono::Duration::hours(i64::from(hour))
    }

    fn row(person: u128, source: &str, title: &str, hour: u32, id: u64) -> JobTitleObservation {
        JobTitleObservation {
            person_id: Uuid::from_u128(person),
            source_type: source.to_owned(),
            job_title: title.to_owned(),
            created_at: at(hour),
            id,
        }
    }

    #[test]
    fn the_latest_non_cleared_title_of_each_source_is_kept() {
        let person = Uuid::from_u128(7);
        let rows = [
            row(7, "bamboohr", "Engineer", 1, 1),
            row(7, "bamboohr", "Senior Engineer", 2, 2),
            row(7, "bamboohr", "  ", 3, 3),
            row(7, "ms-entra", "Account Executive", 1, 4),
            row(7, "active-directory", "Office Manager", 1, 5),
            row(7, "active-directory", "Directory Lead", 1, 6),
            row(8, "bamboohr", "Sales Lead", 1, 7),
        ];

        let claims = latest_job_titles(&rows);

        assert_eq!(
            claims.get(&person).map(Vec::as_slice),
            Some(
                [
                    JobTitleClaim {
                        source_type: "active-directory".to_owned(),
                        job_title: "Directory Lead".to_owned(),
                    },
                    JobTitleClaim {
                        source_type: "ms-entra".to_owned(),
                        job_title: "Account Executive".to_owned(),
                    },
                ]
                .as_slice()
            )
        );
        assert_eq!(
            claims.get(&Uuid::from_u128(8)).map(Vec::as_slice),
            Some(
                [JobTitleClaim {
                    source_type: "bamboohr".to_owned(),
                    job_title: "Sales Lead".to_owned(),
                }]
                .as_slice()
            )
        );
    }
}
