use std::fmt::Write as _;

use super::Column;
use super::cursor::CursorKey;
use super::order::{INNER, OrderKey};
use super::point::Equality;
use crate::domain::query::metric_query::{CompiledQuery, FilterBind, TWIN_COLUMN};

const INNERMOST: &str = "__i";
pub(super) const NEXT_PAGE_PROBE_ROWS: usize = 1;

pub(super) fn wrap(
    inner: &CompiledQuery,
    order: &OrderKey,
    narrowing: &[Equality],
    search: Option<&str>,
    resume: Option<&CursorKey>,
    limit: usize,
    columns: &[Column],
) -> (String, Vec<FilterBind>) {
    let mut binds = inner.binds().to_vec();
    let mut sql = format!(
        "SELECT {INNER}.*{} FROM ({}) AS {INNER}",
        order.projection(),
        source(inner, columns)
    );

    let mut predicates: Vec<String> = narrowing
        .iter()
        .map(|equality| equality.predicate(&mut binds))
        .collect();
    if let Some(needle) = search
        && let Some(found) = search_predicate(needle, columns, &mut binds)
    {
        predicates.push(found);
    }
    if let Some(key) = resume {
        predicates.push(order.cursor_predicate(key, &mut binds));
    }
    if !predicates.is_empty() {
        let _ = write!(sql, " WHERE {}", predicates.join(" AND "));
    }

    let _ = write!(
        sql,
        " ORDER BY {} LIMIT {}",
        order.order_by(),
        limit.saturating_add(NEXT_PAGE_PROBE_ROWS)
    );

    (sql, binds)
}

fn search_predicate(
    needle: &str,
    columns: &[Column],
    binds: &mut Vec<FilterBind>,
) -> Option<String> {
    if columns.is_empty() {
        return None;
    }

    let matches: Vec<String> = columns
        .iter()
        .map(|column| {
            binds.push(FilterBind::Str(needle.to_owned()));
            format!(
                "positionCaseInsensitiveUTF8(ifNull(toString({INNER}.`{}`), ''), ?) > 0",
                column.key
            )
        })
        .collect();

    Some(format!("({})", matches.join(" OR ")))
}

/// INVARIANT: numbered before the cursor is compared, in a layer of their
/// own. A window function is computed after `WHERE`, so a comparison in the
/// same select could not see the number.
fn source(inner: &CompiledQuery, columns: &[Column]) -> String {
    if !inner.numbered() {
        return inner.sql().to_owned();
    }

    let partition: Vec<String> = columns
        .iter()
        .map(|column| column.key.as_str())
        .chain(inner.hidden().iter().map(String::as_str))
        .filter(|name| *name != TWIN_COLUMN)
        .map(|name| format!("{INNERMOST}.`{name}`"))
        .collect();

    format!(
        "SELECT {INNERMOST}.*, row_number() OVER (PARTITION BY {}) AS `{TWIN_COLUMN}` FROM ({}) AS {INNERMOST}",
        partition.join(", "),
        inner.sql()
    )
}
