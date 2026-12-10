use chrono::NaiveDate;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScoreRecord {
    pub(crate) person_id: String,
    pub(crate) metric_id: String,
    pub(crate) reference: String,
    pub(crate) title: String,
    pub(crate) date: NaiveDate,
    pub(crate) amount: f64,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecordAggregate {
    Count,
    Sum,
    Mean,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RecordPage {
    pub(crate) count: usize,
    pub(crate) records: Vec<ScoreRecord>,
    pub(crate) next_cursor: Option<String>,
}

pub(crate) struct RecordQuery<'a> {
    pub(crate) person: &'a str,
    pub(crate) metric: &'a str,
    pub(crate) from: NaiveDate,
    pub(crate) to: NaiveDate,
    pub(crate) query: &'a str,
    pub(crate) limit: usize,
    pub(crate) cursor: Option<&'a str>,
}

pub(crate) fn from_fields(
    person: &str,
    metric: &str,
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
    let amount = values
        .get("value")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(1.0);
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
        person_id: person.to_owned(),
        metric_id: metric.to_owned(),
        reference,
        title,
        date,
        amount,
    })
}

pub(crate) fn page_records(records: &[ScoreRecord], asked: &RecordQuery<'_>) -> RecordPage {
    let person = asked.person;
    let metric = asked.metric;
    let from = asked.from;
    let to = asked.to;
    let query = asked.query;
    let limit = asked.limit;
    let cursor = asked.cursor;
    let needle = query.trim().to_lowercase();
    let mut matched: Vec<&ScoreRecord> = records
        .iter()
        .filter(|record| record.person_id == person && record.metric_id == metric)
        .filter(|record| record.date >= from && record.date < to)
        .filter(|record| {
            needle.is_empty()
                || record.reference.to_lowercase().contains(&needle)
                || record.title.to_lowercase().contains(&needle)
        })
        .collect();
    matched.sort_by(|left, right| {
        right
            .date
            .cmp(&left.date)
            .then_with(|| left.reference.cmp(&right.reference))
    });
    let start = cursor
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let start = start.min(matched.len());
    let end = start.saturating_add(limit.max(1)).min(matched.len());
    let next = (end < matched.len()).then(|| end.to_string());
    let kept: Vec<ScoreRecord> = matched[start..end]
        .iter()
        .map(|record| (*record).clone())
        .collect();
    RecordPage {
        count: matched.len(),
        records: kept,
        next_cursor: next,
    }
}

#[cfg(test)]
pub(crate) fn aggregate(records: &[ScoreRecord], kind: RecordAggregate) -> Option<f64> {
    if records.is_empty() {
        return None;
    }
    let sum: f64 = records.iter().map(|record| record.amount).sum();
    let count = f64::from(u32::try_from(records.len()).unwrap_or(u32::MAX));
    match kind {
        RecordAggregate::Count => Some(count),
        RecordAggregate::Sum => Some(sum),
        RecordAggregate::Mean => Some(sum / count),
    }
}

#[cfg(test)]
mod tests {
    use super::{RecordAggregate, ScoreRecord, aggregate, page_records};

    fn day(value: &str) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .unwrap_or_else(|_| panic!("date {value}"))
    }

    fn asked<'a>(
        person: &'a str,
        metric: &'a str,
        query: &'a str,
        limit: usize,
        cursor: Option<&'a str>,
    ) -> super::RecordQuery<'a> {
        super::RecordQuery {
            person,
            metric,
            from: day("2026-06-01"),
            to: day("2026-07-01"),
            query,
            limit,
            cursor,
        }
    }

    fn record(
        person: &str,
        metric: &str,
        reference: &str,
        title: &str,
        date: &str,
        amount: f64,
    ) -> ScoreRecord {
        ScoreRecord {
            person_id: person.to_owned(),
            metric_id: metric.to_owned(),
            reference: reference.to_owned(),
            title: title.to_owned(),
            date: day(date),
            amount,
        }
    }

    #[test]
    fn a_page_keeps_one_person_one_metric_and_the_run_window() {
        let rows = vec![
            record("ada", "closed", "T-1", "First", "2026-06-01", 1.0),
            record("ada", "closed", "T-2", "Second", "2026-06-02", 1.0),
            record("ada", "closed", "T-0", "Before", "2026-05-01", 1.0),
            record("ada", "closed", "T-9", "After", "2026-07-01", 1.0),
            record("bea", "closed", "T-3", "Other", "2026-06-03", 1.0),
            record("ada", "bugs", "T-4", "Other metric", "2026-06-03", 1.0),
        ];
        let page = page_records(&rows, &asked("ada", "closed", "", 1, None));
        assert_eq!(page.count, 2, "should count the window: {page:?}");
        assert_eq!(page.records[0].reference, "T-2");
        assert_eq!(page.next_cursor.as_deref(), Some("1"));
        let next = page_records(
            &rows,
            &asked("ada", "closed", "", 1, page.next_cursor.as_deref()),
        );
        assert_eq!(next.records[0].reference, "T-1");
        assert!(next.next_cursor.is_none());
        let found = page_records(&rows, &asked("ada", "closed", "first", 10, None));
        assert_eq!(found.count, 1);
        assert_eq!(found.records[0].reference, "T-1");
    }

    #[test]
    fn a_personal_row_uses_the_record_clock_and_its_own_text() {
        let mut values = serde_json::Map::new();
        values.insert("time".to_owned(), serde_json::json!("2026-10-02T00:00:00Z"));
        values.insert("__drilldown_record".to_owned(), serde_json::json!("row-1"));
        values.insert("note".to_owned(), serde_json::json!("Closed the example"));
        let record = super::from_fields("ada", "metric", &values)
            .unwrap_or_else(|| panic!("a personal row has a date"));
        assert_eq!(record.date, day("2026-10-02"));
        assert_eq!(record.reference, "row-1");
        assert_eq!(record.title, "Closed the example");
    }

    #[test]
    fn a_count_equals_the_rows_and_a_sum_or_mean_uses_each_amount() {
        let rows = vec![
            record("ada", "hours", "H-1", "Monday", "2026-06-01", 2.0),
            record("ada", "hours", "H-2", "Tuesday", "2026-06-02", 4.0),
        ];
        let page = page_records(&rows, &asked("ada", "hours", "", 10, None));
        assert_eq!(aggregate(&page.records, RecordAggregate::Count), Some(2.0));
        assert_eq!(aggregate(&page.records, RecordAggregate::Sum), Some(6.0));
        assert_eq!(aggregate(&page.records, RecordAggregate::Mean), Some(3.0));
    }
}
