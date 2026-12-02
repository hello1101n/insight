use std::collections::HashMap;

use chrono::{DateTime, Datelike as _, Days, Months, NaiveTime, TimeDelta, Timelike as _, Utc};
use serde::Serialize;

use super::{Bounds, Grain, Window};

const MAX_PERIODS: usize = 2_000;

impl Grain {
    // INVARIANT: this is the bucket that bucket_expression in metric_query/clock.rs gives the instant.
    fn start_of(self, instant: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let day = instant.date_naive();
        let start = match self {
            Self::Hour => day.and_hms_opt(instant.hour(), 0, 0)?,
            Self::Day => day.and_time(NaiveTime::MIN),
            Self::Week => {
                let since_monday = Days::new(u64::from(day.weekday().num_days_from_monday()));
                day.checked_sub_days(since_monday)?.and_time(NaiveTime::MIN)
            }
            Self::Month => day.with_day(1)?.and_time(NaiveTime::MIN),
        };

        Some(start.and_utc())
    }

    fn after(self, start: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self {
            Self::Hour => start.checked_add_signed(TimeDelta::hours(1)),
            Self::Day => start.checked_add_days(Days::new(1)),
            Self::Week => start.checked_add_days(Days::new(7)),
            Self::Month => start.checked_add_months(Months::new(1)),
        }
    }
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Period {
    pub(crate) start: DateTime<Utc>,
    pub(crate) end: DateTime<Utc>,
    pub(crate) complete: bool,
    pub(crate) row: Option<usize>,
}

impl Window {
    pub(crate) fn periods(
        &self,
        now: DateTime<Utc>,
        buckets: &[Option<DateTime<Utc>>],
    ) -> Option<Vec<Period>> {
        let Self::Requested {
            bounds,
            grain: Some(grain),
        } = *self
        else {
            return None;
        };

        let mut first_rows = HashMap::new();
        for (row, bucket) in buckets.iter().enumerate() {
            if let Some(start) = bucket {
                first_rows.entry(*start).or_insert(row);
            }
        }

        let (from, to) = match bounds {
            Bounds::Finite { from, to } => (Some(from), to),
            Bounds::Unbounded => (None, now),
        };
        let Some(opening) = from.or_else(|| first_rows.keys().min().copied()) else {
            return Some(Vec::new());
        };
        let completed_by = to.min(now);

        let mut periods = Vec::new();
        let mut start = grain.start_of(opening)?;
        while start < to {
            if periods.len() == MAX_PERIODS {
                return None;
            }
            let end = grain.after(start)?;
            periods.push(Period {
                start,
                end,
                complete: from.is_none_or(|from| from <= start) && end <= completed_by,
                row: first_rows.get(&start).copied(),
            });
            start = end;
        }

        Some(periods)
    }
}

#[cfg(test)]
mod tests;
