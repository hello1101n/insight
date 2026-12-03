use std::num::NonZeroU32;

use serde::Deserialize;
use serde_json::Value;

use super::agg::Agg;
use super::field::{Field, ratio_sql};
use super::filter::FilterBind;
use super::over::Over;
use super::{Bound, ColumnKind, MetricQuery, MetricQueryError, bound_by, column_kind};
use crate::domain::kinds::dataset::declaration::{BUCKET_COLUMN, Declaration};

const OTHER_LABEL: &str = "Other";
const MAX_LABEL_CHARS: usize = 64;
const TOTAL_COLUMN: &str = "__total";
const RANK_COLUMN: &str = "__rank";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Top {
    by: String,
    n: NonZeroU32,
    #[serde(default)]
    other: Rest,
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Value")]
enum Rest {
    #[default]
    Dropped,
    Folded(String),
}

impl TryFrom<Value> for Rest {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::Bool(false) => Ok(Self::Dropped),
            Value::Bool(true) => Ok(Self::Folded(OTHER_LABEL.to_owned())),
            Value::String(label)
                if !label.trim().is_empty() && label.chars().count() <= MAX_LABEL_CHARS =>
            {
                Ok(Self::Folded(label))
            }
            _ => Err(format!(
                "`top.other` is true, false, or the name of the folded group in 1 to \
                 {MAX_LABEL_CHARS} characters"
            )),
        }
    }
}

impl MetricQuery {
    pub(super) fn ranked(
        &self,
        top: &Top,
        grouped: &str,
        bucketed: bool,
        over: Option<Over<'_>>,
        bound: Bound,
        binds: &mut Vec<FilterBind>,
    ) -> Result<String, MetricQueryError> {
        let groups: Vec<&str> = self
            .group_by
            .iter()
            .map(String::as_str)
            .filter(|group| *group != BUCKET_COLUMN)
            .collect();
        let Some((&ranked, series)) = groups.split_first() else {
            return Err(MetricQueryError::TopUngrouped);
        };
        let additive = self.fields.iter().any(|field| {
            field.as_name == top.by
                && field.divide.is_none()
                && field.agg.is_some_and(Agg::additive)
        });
        if !additive {
            return Err(MetricQueryError::TopBy(top.by.clone()));
        }

        let ranks = format!(
            "SELECT *, dense_rank() OVER (ORDER BY `{TOTAL_COLUMN}` DESC, `{ranked}` ASC) AS \
             `{RANK_COLUMN}` FROM (SELECT *, sum(`{}`) OVER (PARTITION BY `{ranked}`) AS \
             `{TOTAL_COLUMN}` FROM ({grouped}))",
            top.by
        );
        let n = top.n;
        let bucket = bucketed.then(|| format!("`{BUCKET_COLUMN}`"));
        let mut order: Vec<String> = self
            .order_by
            .iter()
            .filter(|order| bucketed || order.field != BUCKET_COLUMN)
            .map(|order| format!("`{}` {}", order.field, order.direction.sql()))
            .chain(bucket.clone())
            .collect();
        let series_order = series.iter().map(|name| format!("`{name}`"));

        let mut sql = match &top.other {
            Rest::Dropped => {
                let columns: Vec<String> = bucket
                    .into_iter()
                    .chain(
                        self.fields
                            .iter()
                            .map(|field| format!("`{}`", field.as_name)),
                    )
                    .collect();
                order.push(format!("`{RANK_COLUMN}`"));
                order.extend(series_order);

                format!(
                    "SELECT {} FROM ({ranks}) WHERE `{RANK_COLUMN}` <= {n} ORDER BY {}",
                    columns.join(", "),
                    order.join(", ")
                )
            }
            Rest::Folded(label) => {
                let declaration = over.map(|over| over.declaration);
                let mut columns: Vec<String> = bucket.iter().cloned().collect();
                columns.extend(self.folded_columns(ranked, series, n, declaration)?);
                binds.insert(0, FilterBind::Str(label.clone()));

                let keys: Vec<String> = bucket
                    .into_iter()
                    .chain(groups.iter().map(|group| format!("`{group}`")))
                    .collect();
                order.push(format!("min(`{RANK_COLUMN}`)"));
                order.extend(series_order);

                format!(
                    "SELECT {} FROM ({ranks}) GROUP BY {} ORDER BY {}",
                    columns.join(", "),
                    keys.join(", "),
                    order.join(", ")
                )
            }
        };
        bound_by(&mut sql, bound, self.limit, None, &[], &[]);

        Ok(sql)
    }

    fn folded_columns(
        &self,
        ranked: &str,
        series: &[&str],
        n: NonZeroU32,
        declaration: Option<&Declaration>,
    ) -> Result<Vec<String>, MetricQueryError> {
        let text = self
            .fields
            .iter()
            .find(|field| field.as_name == ranked)
            .is_some_and(|field| column_kind(field, declaration) == ColumnKind::Text);
        if !text {
            return Err(MetricQueryError::TopOtherOfNonText(ranked.to_owned()));
        }

        let mut columns = Vec::with_capacity(self.fields.len());
        for field in &self.fields {
            let name = field.as_name.as_str();
            let column = if name == ranked {
                format!("if(`{RANK_COLUMN}` <= {n}, toString(`{name}`), ?) AS `{name}`")
            } else if series.contains(&name) {
                format!("`{name}`")
            } else {
                format!("{} AS `{name}`", folded(field)?)
            };
            columns.push(column);
        }

        Ok(columns)
    }
}

fn folded(field: &Field) -> Result<String, MetricQueryError> {
    if let Some((numerator, denominator)) = field.divided()? {
        return Ok(ratio_sql(numerator, denominator, field.percent));
    }

    let function = match field.agg {
        Some(Agg::Count | Agg::Sum) => "sum",
        Some(Agg::Min) => "min",
        Some(Agg::Max) => "max",
        Some(Agg::Avg | Agg::CountDistinct | Agg::Percentile(_)) | None => {
            return Err(MetricQueryError::TopUnfolded(field.as_name.clone()));
        }
    };

    Ok(format!("{function}(`{}`)", field.as_name))
}

#[cfg(test)]
mod tests;
