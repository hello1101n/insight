use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::domain::drilldown::{CursorError, Sealed, fingerprint, open, seal};

const CURSOR_VERSION: u8 = 2;
const MAX_SEARCH_BYTES: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScoreRecord {
    pub(crate) reference: String,
    pub(crate) title: String,
    pub(crate) date: NaiveDate,
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("a search is at most {MAX_SEARCH_BYTES} bytes")]
pub(crate) struct SearchTooLong;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Search(Option<String>);

impl Search {
    pub(crate) fn parse(raw: Option<&str>) -> Result<Self, SearchTooLong> {
        let text = raw.map(str::trim).filter(|text| !text.is_empty());
        if text.is_some_and(|text| text.len() > MAX_SEARCH_BYTES) {
            return Err(SearchTooLong);
        }

        Ok(Self(text.map(str::to_owned)))
    }

    pub(crate) fn text(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Resume {
    version: u8,
    fingerprint: String,
    #[serde(default)]
    source_cursor: String,
}

impl Sealed for Resume {
    fn version(&self) -> u8 {
        self.version
    }
}

#[derive(Debug)]
pub(crate) struct RecordQuery<'a> {
    pub(crate) person: &'a str,
    pub(crate) metric: &'a str,
    pub(crate) role: Option<Uuid>,
    pub(crate) from: NaiveDate,
    pub(crate) to: NaiveDate,
    pub(crate) search: &'a Search,
}

impl RecordQuery<'_> {
    fn bound(&self) -> String {
        fingerprint(&(
            self.person,
            self.metric,
            self.role,
            self.search.text().map(str::to_lowercase),
            self.from.to_string(),
            self.to.to_string(),
        ))
    }

    pub(crate) fn source_cursor(
        &self,
        written: Option<&str>,
    ) -> Result<Option<String>, CursorError> {
        let Some(written) = written else {
            return Ok(None);
        };
        let resume: Resume = open(written, CURSOR_VERSION)?;
        if resume.fingerprint != self.bound() {
            return Err(CursorError::Selection);
        }

        Ok(Some(resume.source_cursor))
    }

    pub(crate) fn next_cursor(&self, source_cursor: Option<String>) -> Option<String> {
        let source_cursor = source_cursor.filter(|cursor| !cursor.is_empty())?;

        Some(seal(&Resume {
            version: CURSOR_VERSION,
            fingerprint: self.bound(),
            source_cursor,
        }))
    }
}

pub(crate) fn from_fields(
    values: &serde_json::Map<String, serde_json::Value>,
) -> Option<ScoreRecord> {
    let text = |names: &[&str]| {
        names.iter().find_map(|name| {
            let value = values.get(*name)?;
            value
                .as_str()
                .map(str::to_owned)
                .or_else(|| value.as_i64().map(|number| number.to_string()))
                .or_else(|| value.as_f64().map(|number| number.to_string()))
        })
    };
    let date = NaiveDate::parse_from_str(
        text(&["date", "day", "created_at", "time"])?
            .get(..10)
            .unwrap_or(""),
        "%Y-%m-%d",
    )
    .ok()?;
    let reference = text(&["ref", "id", "key", "number", "__drilldown_record"])
        .unwrap_or_else(|| "row".to_owned());
    let title = text(&["title", "name", "summary", "message", "subject"]).unwrap_or_else(|| {
        values
            .iter()
            .find_map(|(key, value)| {
                if matches!(
                    key.as_str(),
                    "date"
                        | "day"
                        | "created_at"
                        | "time"
                        | "ref"
                        | "id"
                        | "key"
                        | "number"
                        | "__drilldown_record"
                        | "value"
                ) {
                    return None;
                }
                value.as_str().map(str::to_owned)
            })
            .unwrap_or_else(|| "Record".to_owned())
    });
    Some(ScoreRecord {
        reference,
        title,
        date,
    })
}

#[cfg(test)]
mod tests {
    use super::{CursorError, RecordQuery, Search, SearchTooLong};

    fn day(value: &str) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .unwrap_or_else(|_| panic!("date {value}"))
    }

    fn search(text: &str) -> Search {
        Search::parse(Some(text)).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    fn asked<'a>(person: &'a str, metric: &'a str, search: &'a Search) -> RecordQuery<'a> {
        RecordQuery {
            person,
            metric,
            role: None,
            from: day("2026-06-01"),
            to: day("2026-07-01"),
            search,
        }
    }

    #[test]
    fn a_personal_row_uses_the_record_clock_and_its_own_text() {
        let mut values = serde_json::Map::new();
        values.insert("time".to_owned(), serde_json::json!("2026-10-02T00:00:00Z"));
        values.insert("__drilldown_record".to_owned(), serde_json::json!("row-1"));
        values.insert("note".to_owned(), serde_json::json!("Closed the example"));
        let record =
            super::from_fields(&values).unwrap_or_else(|| panic!("a personal row has a date"));
        assert_eq!(record.date, day("2026-10-02"));
        assert_eq!(record.reference, "row-1");
        assert_eq!(record.title, "Closed the example");
    }

    #[test]
    fn a_search_is_trimmed_and_a_blank_search_is_no_search() {
        assert_eq!(search("  Fix  ").text(), Some("Fix"));
        assert_eq!(search("   ").text(), None);
        assert_eq!(Search::parse(None), Ok(Search::default()));
        assert_eq!(search(&"a".repeat(200)).text().map(str::len), Some(200));
        assert_eq!(Search::parse(Some(&"a".repeat(201))), Err(SearchTooLong));
    }

    #[test]
    fn a_cursor_carries_the_cursor_of_the_source_and_the_last_page_has_none() {
        let none = Search::default();
        let query = asked("ada", "closed", &none);

        let written = query.next_cursor(Some("after-2".to_owned()));

        assert_eq!(
            query
                .source_cursor(written.as_deref())
                .unwrap_or_else(|error| panic!("the cursor opens: {error}")),
            Some("after-2".to_owned())
        );
        assert_eq!(query.next_cursor(None), None);
        assert_eq!(query.next_cursor(Some(String::new())), None);
        assert!(matches!(query.source_cursor(None), Ok(None)));
    }

    #[test]
    fn a_broken_cursor_is_refused() {
        let none = Search::default();

        for written in ["1", "not-a-cursor", "", "e30"] {
            let refused = asked("ada", "closed", &none).source_cursor(Some(written));
            assert!(
                matches!(refused, Err(CursorError::Malformed)),
                "{written}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_cursor_for_another_selection_is_refused() {
        let none = Search::default();
        let written = asked("ada", "closed", &none).next_cursor(Some("after-1".to_owned()));
        let task = search("task");
        let mut another_role = asked("ada", "closed", &none);
        another_role.role = Some(uuid::Uuid::from_u128(7));
        let mut another_window = asked("ada", "closed", &none);
        another_window.to = day("2026-07-02");
        let others = [
            ("person", asked("bea", "closed", &none)),
            ("metric", asked("ada", "bugs", &none)),
            ("search", asked("ada", "closed", &task)),
            ("role", another_role),
            ("window", another_window),
        ];

        for (case, other) in others {
            let refused = other.source_cursor(written.as_deref());
            assert!(
                matches!(refused, Err(CursorError::Selection)),
                "{case}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_search_in_another_case_keeps_its_cursor() {
        let lower = search("task");
        let upper = search("TASK");
        let written = asked("ada", "closed", &lower).next_cursor(Some("after-1".to_owned()));

        let opened = asked("ada", "closed", &upper).source_cursor(written.as_deref());

        assert!(matches!(opened, Ok(Some(_))), "{opened:?}");
    }

    #[test]
    fn a_cursor_from_another_version_is_refused() {
        let none = Search::default();
        let written = base64::Engine::encode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            br#"{"version":1,"fingerprint":"x","offset":1}"#,
        );

        let refused = asked("ada", "closed", &none).source_cursor(Some(&written));

        assert!(matches!(refused, Err(CursorError::Version)), "{refused:?}");
    }
}
