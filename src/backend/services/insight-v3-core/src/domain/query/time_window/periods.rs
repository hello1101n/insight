use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::{Bounds, Window};

const MAX_PERIODS: usize = 2_000;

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
            ..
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
            let end = grain.end(start)?;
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
