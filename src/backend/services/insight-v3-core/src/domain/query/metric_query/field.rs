use std::collections::HashSet;
use std::fmt;
use std::fmt::Write as _;

use serde::{Deserialize, Deserializer, Serialize, de};

use super::MetricQueryError;
use super::filter::{Filter, FilterBind};
use super::over::Over;
use super::people::PersonHandle;
use crate::domain::kinds::dataset::declaration::FieldType as DeclaredType;

pub(super) const MAX_IDENTIFIER_CHARS: usize = 128;

#[derive(Debug, Deserialize)]
pub(crate) struct OrderBy {
    pub(crate) field: String,
    #[serde(default)]
    pub(crate) direction: Direction,
}

impl OrderBy {
    pub(crate) fn descending(&self) -> bool {
        matches!(self.direction, Direction::Desc)
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Direction {
    #[default]
    Asc,
    Desc,
}

impl Direction {
    pub(super) fn sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Unit {
    #[serde(rename = "ms")]
    Milliseconds,
    #[serde(rename = "s")]
    Seconds,
    #[serde(rename = "min")]
    Minutes,
    #[serde(rename = "h")]
    Hours,
    #[serde(rename = "d")]
    Days,
}

impl Unit {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Milliseconds => "ms",
            Self::Seconds => "s",
            Self::Minutes => "min",
            Self::Hours => "h",
            Self::Days => "d",
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Field {
    #[serde(default, rename = "field")]
    pub(super) declared: Option<String>,
    #[serde(default)]
    pub(super) json: Option<String>,
    #[serde(default)]
    pub(super) column: Option<String>,
    pub(super) r#type: FieldType,
    #[serde(flatten, deserialize_with = "aggregation")]
    pub(super) agg: Option<Agg>,
    pub(super) as_name: String,
    #[serde(default)]
    pub(super) person: Option<PersonHandle>,
    #[serde(default)]
    pub(super) when: Vec<Filter>,
    #[serde(default, rename = "where")]
    pub(super) r#where: Option<Filter>,
    #[serde(default)]
    pub(super) divide: Option<Vec<String>>,
    #[serde(default)]
    pub(super) percent: bool,
    #[serde(default)]
    pub(super) exact: bool,
    #[serde(default)]
    pub(super) unit: Option<Unit>,
}

impl Field {
    pub(super) fn reads(&self) -> Option<&str> {
        self.declared.as_deref()
    }

    pub(super) fn aggregate(&self) -> Option<super::Aggregate> {
        self.agg.map(|agg| {
            if agg.arithmetic() {
                super::Aggregate::Arithmetic
            } else {
                super::Aggregate::Ordering
            }
        })
    }

    pub(super) fn result_type(&self) -> FieldType {
        self.result_type_reading(self.r#type)
    }

    pub(super) fn result_type_over(&self, over: Over<'_>) -> FieldType {
        self.result_type_reading(self.read_type(Some(over)))
    }

    pub(super) fn read_type(&self, over: Option<Over<'_>>) -> FieldType {
        let declared = over
            .zip(self.reads())
            .and_then(|(over, named)| over.declaration.field(named))
            .map(|declared| declared.r#type);

        match declared {
            Some(DeclaredType::Int) => FieldType::Int,
            Some(DeclaredType::Float) => FieldType::Float,
            Some(DeclaredType::String | DeclaredType::Datetime | DeclaredType::Bool) => {
                FieldType::String
            }
            None => self.r#type,
        }
    }

    fn result_type_reading(&self, read: FieldType) -> FieldType {
        if self.divide.is_some() {
            return FieldType::Float;
        }

        match (self.agg, read) {
            (Some(Agg::Count | Agg::CountDistinct), _)
            | (Some(Agg::Sum), FieldType::Int | FieldType::String) => FieldType::Int,

            (Some(Agg::Avg), _) | (Some(Agg::Sum), FieldType::Float) => FieldType::Float,

            (Some(Agg::Min | Agg::Max | Agg::Percentile(_)) | None, declared) => declared,
        }
    }

    pub(super) fn conditions(&self) -> &[Filter] {
        &self.when
    }

    pub(super) fn physical_keys(&self, at: &str, into: &mut Vec<(String, &'static str)>) {
        if self.json.is_some() {
            into.push((format!("{at}.json"), "json"));
        }
        if self.column.is_some() {
            into.push((format!("{at}.column"), "column"));
        }
        if self.person.is_some() {
            into.push((format!("{at}.person"), "person"));
        }
        if self.r#where.is_some() {
            into.push((format!("{at}.where"), "where"));
        }
    }

    pub(super) fn source(&self) -> Result<Source<'_>, MetricQueryError> {
        Source::resolve(self.json.as_deref(), self.column.as_deref())
            .ok_or_else(|| MetricQueryError::FieldSource(format!("field `{}`", self.as_name)))
    }

    pub(super) fn expression(
        &self,
        over: Option<Over<'_>>,
        qualifier: Option<&str>,
        binds: &mut Vec<FilterBind>,
    ) -> Result<String, MetricQueryError> {
        if self.agg == Some(Agg::Count) && self.reads_nothing() {
            return Ok(match self.condition(over, qualifier, binds)? {
                Some(condition) => format!("countIf({condition})"),
                None => "count()".to_owned(),
            });
        }

        let read = self.read(over, qualifier, binds)?;
        let condition = self.condition(over, qualifier, binds)?;

        Ok(self.aggregated_if(read, condition.as_deref()))
    }

    pub(super) fn read(
        &self,
        over: Option<Over<'_>>,
        qualifier: Option<&str>,
        binds: &mut Vec<FilterBind>,
    ) -> Result<String, MetricQueryError> {
        if let Some(over) = over {
            return over.read(self.declared.as_deref(), &self.as_name, qualifier);
        }

        let source = self.source()?;

        let Some(selector) = &self.r#where else {
            return source.sql(self.r#type, qualifier);
        };

        let Source::Json { path, .. } = source else {
            return Err(MetricQueryError::Selector(self.as_name.clone()));
        };

        let selected = selector.source()?;
        let Source::Json { path: key, .. } = selected else {
            return Err(MetricQueryError::Selector(self.as_name.clone()));
        };

        let matched = selector.r#type.extract("x", key)?;
        binds.push(selector.bind(selected)?);

        // ClickHouse refuses `Array(String)` inside a `Nullable`, and an
        // ingested JSON column may be declared `Nullable(String)`.
        let element = format!(
            "arrayFirst(x -> {matched} {} ?, JSONExtractArrayRaw(ifNull({}, '')))",
            selector.op.sql(),
            source.payload_sql(qualifier)?
        );

        self.r#type.extract(&element, path)
    }

    pub(super) fn condition(
        &self,
        over: Option<Over<'_>>,
        qualifier: Option<&str>,
        binds: &mut Vec<FilterBind>,
    ) -> Result<Option<String>, MetricQueryError> {
        if self.when.is_empty() {
            return Ok(None);
        }

        let mut parts = Vec::with_capacity(self.when.len());
        for one in &self.when {
            let (condition, bound) = one.predicate(over, qualifier)?;
            parts.push(condition);
            binds.push(bound);
        }

        Ok(Some(parts.join(" AND ")))
    }

    pub(super) fn reads_nothing(&self) -> bool {
        self.declared.is_none() && self.json.is_none() && self.column.is_none()
    }

    /// The two are this query's own `as_name`s, already selected: `ClickHouse`
    /// resolves an alias inside the same select list, so a rate needs no
    /// second pass over the table.
    pub(super) fn ratio(
        &self,
        selected: &HashSet<&str>,
    ) -> Result<Option<String>, MetricQueryError> {
        let Some((numerator, denominator)) = self.divided()? else {
            return Ok(None);
        };

        for name in [numerator, denominator] {
            if !selected.contains(name) {
                return Err(self.divides_no_earlier(name));
            }
        }

        Ok(Some(ratio_sql(numerator, denominator, self.percent)))
    }

    pub(super) fn divided(&self) -> Result<Option<(&str, &str)>, MetricQueryError> {
        let Some(names) = &self.divide else {
            return Ok(None);
        };

        let [numerator, denominator] = names.as_slice() else {
            return Err(MetricQueryError::Ratio(format!(
                "`{}` divides exactly two of this query's fields",
                self.as_name
            )));
        };

        Ok(Some((numerator, denominator)))
    }

    pub(super) fn divides_no_earlier(&self, name: &str) -> MetricQueryError {
        MetricQueryError::Ratio(format!(
            "`{}` divides `{name}`, which no earlier field of this query selects",
            self.as_name
        ))
    }

    pub(super) fn aggregated_if(&self, read: String, condition: Option<&str>) -> String {
        match self.agg {
            Some(agg) => agg.call(&read, condition),
            None => read,
        }
    }
}

pub(crate) fn ratio_sql(numerator: &str, denominator: &str, percent: bool) -> String {
    let division = format!("(`{numerator}` / nullIf(`{denominator}`, 0))");

    if percent {
        format!("(100 * {division})")
    } else {
        division
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum Source<'a> {
    Json {
        payload: Option<&'a str>,
        path: &'a str,
    },
    Column(&'a str),
}

impl<'a> Source<'a> {
    pub(super) fn resolve(json: Option<&'a str>, column: Option<&'a str>) -> Option<Self> {
        match (json, column) {
            (Some(path), payload) => Some(Self::Json { payload, path }),
            (None, Some(column)) => Some(Self::Column(column)),
            (None, None) => None,
        }
    }

    pub(super) fn name(self) -> &'a str {
        match self {
            Self::Json { path: name, .. } | Self::Column(name) => name,
        }
    }

    pub(super) fn payload_sql(self, qualifier: Option<&str>) -> Result<String, MetricQueryError> {
        let Self::Json { payload, .. } = self else {
            return Err(MetricQueryError::Identifier(self.name().to_owned()));
        };

        Ok(match payload {
            Some(column) => qualified(column, qualifier)?,
            None => match qualifier {
                Some(alias) => format!("`{alias}`.raw_data"),
                None => "raw_data".to_owned(),
            },
        })
    }

    pub(super) fn sql(
        self,
        field_type: FieldType,
        qualifier: Option<&str>,
    ) -> Result<String, MetricQueryError> {
        match self {
            Self::Json { path, .. } => {
                let payload = self.payload_sql(qualifier)?;
                field_type.extract(&payload, path)
            }
            Self::Column(column) => qualified(column, qualifier),
        }
    }
}

fn qualified(column: &str, qualifier: Option<&str>) -> Result<String, MetricQueryError> {
    if !is_identifier(column) {
        return Err(MetricQueryError::Identifier(column.to_owned()));
    }

    Ok(match qualifier {
        Some(alias) => format!("`{alias}`.`{column}`"),
        None => format!("`{column}`"),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FieldType {
    String,
    Int,
    Float,
}

impl FieldType {
    pub(super) fn extract(self, payload: &str, path: &str) -> Result<String, MetricQueryError> {
        let function = match self {
            Self::String => "JSONExtractString",
            Self::Int => "JSONExtractInt",
            Self::Float => "JSONExtractFloat",
        };

        let mut keys = String::new();
        for segment in path.split('.') {
            if segment.is_empty() || segment.chars().count() > MAX_IDENTIFIER_CHARS {
                return Err(MetricQueryError::JsonKey(path.to_owned()));
            }
            let _ = write!(keys, ", {}", json_key_literal(segment));
        }

        Ok(format!("{function}({payload}{keys})"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Agg {
    Count,
    CountDistinct,
    Sum,
    Avg,
    Min,
    Max,
    Percentile(Level),
}

impl Agg {
    pub(super) fn arithmetic(self) -> bool {
        match self {
            Self::Sum | Self::Avg | Self::Percentile(_) => true,
            Self::Count | Self::CountDistinct | Self::Min | Self::Max => false,
        }
    }

    pub(super) fn zero_without_rows(self) -> bool {
        match self {
            Self::Count | Self::CountDistinct | Self::Sum => true,
            Self::Avg | Self::Min | Self::Max | Self::Percentile(_) => false,
        }
    }

    pub(super) fn additive(self) -> bool {
        match self {
            Self::Count | Self::Sum => true,
            Self::CountDistinct | Self::Avg | Self::Min | Self::Max | Self::Percentile(_) => false,
        }
    }

    pub(super) fn call(self, read: &str, condition: Option<&str>) -> String {
        // WORKAROUND: `quantileExact` gives 0 when no row matches.
        // `OrNull` gives a null in its place, as `avg` does.
        let (function, combinator, level) = match self {
            Self::Count => ("count", "", String::new()),
            Self::CountDistinct => ("uniqExact", "", String::new()),
            Self::Sum => ("sum", "", String::new()),
            Self::Avg => ("avg", "", String::new()),
            Self::Min => ("min", "", String::new()),
            Self::Max => ("max", "", String::new()),
            Self::Percentile(level) => ("quantileExact", "OrNull", format!("({level})")),
        };

        match condition {
            Some(condition) => format!("{function}If{combinator}{level}({read}, {condition})"),
            None => format!("{function}{combinator}{level}({read})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Level(f64);

impl fmt::Display for Level {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AggName {
    Count,
    #[serde(rename = "count_distinct")]
    CountDistinct,
    Sum,
    Avg,
    Min,
    Max,
    Percentile,
}

#[derive(Debug, Deserialize)]
struct RawAggregation {
    #[serde(default)]
    agg: Option<AggName>,
    #[serde(default)]
    p: Option<f64>,
}

fn aggregation<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Agg>, D::Error> {
    let RawAggregation { agg, p } = RawAggregation::deserialize(deserializer)?;

    Ok(match (agg, p) {
        (None, None) => None,
        (Some(AggName::Count), None) => Some(Agg::Count),
        (Some(AggName::CountDistinct), None) => Some(Agg::CountDistinct),
        (Some(AggName::Sum), None) => Some(Agg::Sum),
        (Some(AggName::Avg), None) => Some(Agg::Avg),
        (Some(AggName::Min), None) => Some(Agg::Min),
        (Some(AggName::Max), None) => Some(Agg::Max),
        (Some(AggName::Percentile), Some(p)) if p > 0.0 && p < 1.0 => {
            Some(Agg::Percentile(Level(p)))
        }
        (Some(AggName::Percentile), Some(p)) => {
            return Err(de::Error::custom(format!(
                "`p` of a percentile must be more than 0 and less than 1, such as 0.85; it is {p}"
            )));
        }
        (Some(AggName::Percentile), None) => {
            return Err(de::Error::custom(
                "`agg: percentile` needs `p`, its level: more than 0 and less than 1, such as 0.85",
            ));
        }
        (
            None
            | Some(
                AggName::Count
                | AggName::CountDistinct
                | AggName::Sum
                | AggName::Avg
                | AggName::Min
                | AggName::Max,
            ),
            Some(_),
        ) => {
            return Err(de::Error::custom(
                "`p` is the level of `agg: percentile`, and no other aggregate takes it",
            ));
        }
    })
}

pub(crate) fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_IDENTIFIER_CHARS
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `?` doubles because the driver binds by scanning the raw query text with
/// no regard for quoting, so a single `?` here would take a bound parameter
/// and shift every later one.
fn json_key_literal(key: &str) -> String {
    format!(
        "'{}'",
        key.replace('\\', r"\\")
            .replace('\'', r"\'")
            .replace('?', "??")
    )
}

/// `ClickHouse`'s `JSON` format serialises wide integers as JSON strings;
/// parse the columns typed `int`/`float` back into numbers.
pub(super) fn coerce_value(value: serde_json::Value, field_type: FieldType) -> serde_json::Value {
    let serde_json::Value::String(text) = value else {
        return value;
    };

    match field_type {
        FieldType::String => {}
        FieldType::Int => {
            if let Ok(number) = text.parse::<i64>() {
                return serde_json::Value::Number(number.into());
            }
            if let Ok(number) = text.parse::<u64>() {
                return serde_json::Value::Number(number.into());
            }
        }
        FieldType::Float => {
            if let Some(number) = text
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
            {
                return serde_json::Value::Number(number);
            }
        }
    }

    serde_json::Value::String(text)
}
