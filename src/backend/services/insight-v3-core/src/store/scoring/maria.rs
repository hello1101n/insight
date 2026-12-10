use async_trait::async_trait;
use chrono::NaiveDateTime;
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbBackend, FromQueryResult, Statement,
    TransactionTrait,
};
use serde_json::Value;

use super::{ConfigMeta, NewRun, ScoringStore, StoreError, StoredConfig, StoredRun};

const TRIM_RUNS: &str = "DELETE FROM scoring_role_run WHERE id NOT IN (SELECT id FROM (SELECT id FROM scoring_role_run ORDER BY created_at DESC, id DESC LIMIT ?) AS kept)";

#[derive(Debug, Clone)]
pub(crate) struct MariaScoring {
    db: DatabaseConnection,
    runs_kept: u64,
}

impl MariaScoring {
    pub(crate) fn new(db: DatabaseConnection, runs_kept: u64) -> Self {
        Self { db, runs_kept }
    }
}

#[derive(Debug, FromQueryResult)]
struct VersionOnly {
    version: Option<i64>,
}

#[derive(Debug, FromQueryResult)]
struct ConfigRow {
    role_id: String,
    version: i64,
    document: String,
    created_by: String,
    created_at: NaiveDateTime,
}

#[derive(Debug, FromQueryResult)]
struct MetaRow {
    version: i64,
    created_by: String,
    created_at: NaiveDateTime,
}

#[derive(Debug, FromQueryResult)]
struct RunRow {
    id: String,
    document: String,
    created_by: String,
    created_at: NaiveDateTime,
}

#[async_trait]
impl ScoringStore for MariaScoring {
    async fn insert_config(
        &self,
        role_id: uuid::Uuid,
        formula_id: uuid::Uuid,
        document: &Value,
        by: &str,
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        let body = serde_json::to_string(document).map_err(|error| {
            tracing::error!(%error, "a scoring formula could not be encoded");
            StoreError::Failed
        })?;
        let transaction = self.db.begin().await.map_err(failed)?;
        let current = VersionOnly::find_by_statement(Statement::from_sql_and_values(
            DatabaseBackend::MySql,
            "SELECT CAST(MAX(version) AS SIGNED) AS version FROM scoring_formula_version
             WHERE role_id = ? FOR UPDATE"
                .to_owned(),
            [role_id.to_string().into()],
        ))
        .one(&transaction)
        .await
        .map_err(failed)?
        .and_then(|row| row.version)
        .unwrap_or(0);
        let current_version = u64::try_from(current).map_err(|_| StoreError::Failed)?;
        if let Some(expected) = expected
            && expected != current_version
        {
            return Err(StoreError::Conflict);
        }
        let version = current_version.saturating_add(1);
        let stored = i64::try_from(version).map_err(|_| StoreError::Failed)?;
        transaction
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::MySql,
                "INSERT INTO scoring_formula_version (id, role_id, version, document, created_by, created_at)
                 VALUES (?, ?, ?, ?, ?, UTC_TIMESTAMP(6))",
                [
                    uuid::Uuid::now_v7().to_string().into(),
                    role_id.to_string().into(),
                    stored.into(),
                    body.into(),
                    by.into(),
                ],
            ))
            .await
            .map_err(failed)?;
        lock_rows(&transaction).await?;
        let mut catalog = load_catalog(&transaction).await?;
        let differs = catalog
            .roles
            .iter()
            .any(|role| role.id == role_id && role.formula_id != Some(formula_id));
        if differs {
            catalog.update_role(
                role_id,
                None,
                &crate::store::scoring_catalog::FormulaLink::Set(Some(formula_id)),
            )?;
            save_catalog(&transaction, &catalog).await?;
        }
        transaction.commit().await.map_err(failed)?;
        Ok(version)
    }

    async fn config(
        &self,
        role_id: uuid::Uuid,
        version: u64,
    ) -> Result<Option<StoredConfig>, StoreError> {
        let version = i64::try_from(version).map_err(|_| StoreError::Failed)?;
        let row = ConfigRow::find_by_statement(Statement::from_sql_and_values(
            DbBackend::MySql,
            "SELECT role_id, CAST(version AS SIGNED) AS version, CAST(document AS CHAR) AS document,
                    created_by, created_at
             FROM scoring_formula_version WHERE role_id = ? AND version = ?",
            [role_id.to_string().into(), version.into()],
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        row.map(config_of).transpose()
    }

    async fn latest_config(&self, role_id: uuid::Uuid) -> Result<Option<StoredConfig>, StoreError> {
        let row = ConfigRow::find_by_statement(Statement::from_sql_and_values(
            DatabaseBackend::MySql,
            "SELECT role_id, CAST(version AS SIGNED) AS version, CAST(document AS CHAR) AS document,
                    created_by, created_at
             FROM scoring_formula_version WHERE role_id = ? ORDER BY version DESC LIMIT 1"
                .to_owned(),
            [role_id.to_string().into()],
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        row.map(config_of).transpose()
    }

    async fn linked_config(
        &self,
        role_id: uuid::Uuid,
        formula_id: uuid::Uuid,
    ) -> Result<Option<StoredConfig>, StoreError> {
        linked_config(&self.db, role_id, formula_id).await
    }

    async fn list_configs(&self, role_id: uuid::Uuid) -> Result<Vec<ConfigMeta>, StoreError> {
        let rows = MetaRow::find_by_statement(Statement::from_sql_and_values(
            DatabaseBackend::MySql,
            "SELECT CAST(version AS SIGNED) AS version, created_by, created_at
             FROM scoring_formula_version WHERE role_id = ? ORDER BY version DESC"
                .to_owned(),
            [role_id.to_string().into()],
        ))
        .all(&self.db)
        .await
        .map_err(failed)?;
        rows.into_iter()
            .map(|row| {
                Ok(ConfigMeta {
                    version: u64::try_from(row.version).map_err(|_| StoreError::Failed)?,
                    created_by: row.created_by,
                    created_at: row.created_at,
                })
            })
            .collect()
    }

    #[cfg(test)]
    async fn insert_run(
        &self,
        id: &str,
        document: &super::EncodedRun,
        by: &str,
    ) -> Result<(), StoreError> {
        let transaction = self.db.begin().await.map_err(failed)?;

        self.store_run(&transaction, NewRun { id, document, by })
            .await?;
        transaction.commit().await.map_err(failed)?;
        Ok(())
    }

    async fn publish_run(
        &self,
        resolved: &[crate::domain::scoring::roles::ResolvedMain],
        on: chrono::NaiveDate,
        run: NewRun<'_>,
    ) -> Result<(), StoreError> {
        let transaction = self.db.begin().await.map_err(failed)?;

        change_catalog(&transaction, |catalog, run_published| {
            catalog.apply_resolutions(resolved, on, run_published);
            Ok(())
        })
        .await?;
        self.store_run(&transaction, run).await?;
        transaction.commit().await.map_err(failed)?;
        Ok(())
    }

    async fn latest_run(&self) -> Result<Option<StoredRun>, StoreError> {
        let row = RunRow::find_by_statement(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT id, CAST(document AS CHAR) AS document, created_by, created_at
             FROM scoring_role_run ORDER BY created_at DESC, id DESC LIMIT 1"
                .to_owned(),
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        row.map(run_of).transpose()
    }

    async fn has_run(&self) -> Result<bool, StoreError> {
        run_exists(&self.db).await
    }

    async fn delete_role(
        &self,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.mutate(|catalog| catalog.delete_role(role_id, on))
            .await
    }

    async fn list_roles(
        &self,
    ) -> Result<Vec<crate::store::scoring_catalog::RoleRecord>, StoreError> {
        Ok(load_catalog(&self.db).await?.roles)
    }

    async fn create_role(
        &self,
        name: &str,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError> {
        self.mutate(|catalog| catalog.create_role(name)).await
    }

    async fn update_role(
        &self,
        id: uuid::Uuid,
        name: Option<&str>,
        formula: crate::store::scoring_catalog::FormulaLink,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError> {
        if let crate::store::scoring_catalog::FormulaLink::Set(Some(formula_id)) = formula
            && linked_config(&self.db, id, formula_id).await?.is_none()
        {
            return Err(StoreError::UnknownFormula);
        }

        self.mutate(|catalog| catalog.update_role(id, name, &formula))
            .await
    }

    async fn rule(&self) -> Result<crate::domain::scoring::roles::MainRoleRule, StoreError> {
        Ok(load_catalog(&self.db).await?.rule)
    }

    async fn save_rule(
        &self,
        rule: &crate::domain::scoring::roles::MainRoleRule,
    ) -> Result<(), StoreError> {
        self.mutate(|catalog| {
            catalog.rule = rule.clone();
            Ok(())
        })
        .await
    }

    async fn assignments(
        &self,
    ) -> Result<Vec<crate::domain::scoring::roles::PersonRole>, StoreError> {
        Ok(load_catalog(&self.db).await?.assignments)
    }

    async fn set_main(
        &self,
        person_id: &str,
        role_id: Option<uuid::Uuid>,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.mutate_with_runs(|catalog, run_published| {
            catalog.set_main(person_id, role_id, on, run_published)
        })
        .await
    }

    async fn clear_main(&self, person_id: &str) -> Result<bool, StoreError> {
        self.mutate(|catalog| catalog.clear_main(person_id)).await
    }

    async fn add_additional(
        &self,
        person_id: &str,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.mutate(|catalog| catalog.add_additional(person_id, role_id, on))
            .await
    }

    async fn remove_additional(
        &self,
        person_id: &str,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.mutate(|catalog| catalog.remove_additional(person_id, role_id, on))
            .await
    }

    #[cfg(test)]
    async fn save_assignments(
        &self,
        rows: Vec<crate::domain::scoring::roles::PersonRole>,
    ) -> Result<(), StoreError> {
        self.mutate(|catalog| {
            catalog.save_assignments(rows);
            Ok(())
        })
        .await
    }

    #[cfg(test)]
    async fn apply_resolutions(
        &self,
        resolved: &[crate::domain::scoring::roles::ResolvedMain],
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.mutate_with_runs(|catalog, run_published| {
            catalog.apply_resolutions(resolved, on, run_published);
            Ok(())
        })
        .await
    }
}

impl MariaScoring {
    async fn mutate<T>(
        &self,
        change: impl FnOnce(&mut crate::store::scoring_catalog::Catalog) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.mutate_with_runs(|catalog, _| change(catalog)).await
    }

    async fn mutate_with_runs<T>(
        &self,
        change: impl FnOnce(&mut crate::store::scoring_catalog::Catalog, bool) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let transaction = self.db.begin().await.map_err(failed)?;

        let result = change_catalog(&transaction, change).await?;
        transaction.commit().await.map_err(failed)?;
        Ok(result)
    }

    async fn store_run(
        &self,
        conn: &impl ConnectionTrait,
        run: NewRun<'_>,
    ) -> Result<(), StoreError> {
        conn.execute_raw(Statement::from_sql_and_values(
            DbBackend::MySql,
            "INSERT INTO scoring_role_run (id, document, created_by, created_at)
             VALUES (?, ?, ?, UTC_TIMESTAMP(6))",
            [run.id.into(), run.document.as_str().into(), run.by.into()],
        ))
        .await
        .map_err(failed)?;
        conn.execute_raw(Statement::from_sql_and_values(
            DbBackend::MySql,
            TRIM_RUNS,
            [self.runs_kept.into()],
        ))
        .await
        .map_err(failed)?;
        Ok(())
    }
}

async fn change_catalog<T>(
    conn: &impl ConnectionTrait,
    change: impl FnOnce(&mut crate::store::scoring_catalog::Catalog, bool) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    lock_rows(conn).await?;
    let run_published = run_exists(conn).await?;
    let mut catalog = load_catalog(conn).await?;

    let result = change(&mut catalog, run_published)?;

    save_catalog(conn, &catalog).await?;
    Ok(result)
}

async fn linked_config(
    conn: &impl ConnectionTrait,
    role_id: uuid::Uuid,
    formula_id: uuid::Uuid,
) -> Result<Option<StoredConfig>, StoreError> {
    let row = ConfigRow::find_by_statement(Statement::from_sql_and_values(
        DatabaseBackend::MySql,
        "SELECT role_id, CAST(version AS SIGNED) AS version, CAST(document AS CHAR) AS document,
                created_by, created_at
         FROM scoring_formula_version
         WHERE role_id = ? AND LOWER(JSON_VALUE(document, '$.id')) = ?
         ORDER BY version DESC LIMIT 1"
            .to_owned(),
        [role_id.to_string().into(), formula_id.to_string().into()],
    ))
    .one(conn)
    .await
    .map_err(failed)?;

    row.map(config_of).transpose()
}

fn config_of(row: ConfigRow) -> Result<StoredConfig, StoreError> {
    Ok(StoredConfig {
        role_id: uuid::Uuid::parse_str(&row.role_id).map_err(|_| StoreError::Failed)?,
        version: u64::try_from(row.version).map_err(|_| StoreError::Failed)?,
        document: serde_json::from_str(&row.document).map_err(|error| {
            tracing::error!(%error, "a stored scoring config is not json");
            StoreError::Failed
        })?,
        created_by: row.created_by,
        created_at: row.created_at,
    })
}

fn run_of(row: RunRow) -> Result<StoredRun, StoreError> {
    Ok(StoredRun {
        id: row.id,
        document: serde_json::from_str(&row.document).map_err(|error| {
            tracing::error!(%error, "a stored scoring run is not json");
            StoreError::Failed
        })?,
        created_by: row.created_by,
        created_at: row.created_at,
    })
}

fn failed(error: impl std::fmt::Display) -> StoreError {
    tracing::error!(%error, "a scoring store query failed");
    StoreError::Failed
}

#[derive(Debug, FromQueryResult)]
pub(super) struct RoleSql {
    id: String,
    name: String,
    formula_id: Option<String>,
}

#[derive(Debug, FromQueryResult)]
pub(super) struct AssignmentSql {
    id: String,
    person_id: String,
    role_id: Option<String>,
    kind: String,
    source: String,
    valid_from: Option<String>,
    valid_to: Option<String>,
}

#[derive(Debug, FromQueryResult)]
pub(super) struct RuleSql {
    pub(super) id: String,
    pub(super) source: Option<String>,
    pub(super) field_name: Option<String>,
    pub(super) cases: String,
    pub(super) default_role_id: Option<String>,
}

async fn lock_rows(conn: &impl ConnectionTrait) -> Result<(), StoreError> {
    for sql in [
        "SELECT id FROM scoring_role FOR UPDATE",
        "SELECT id FROM scoring_person_role FOR UPDATE",
        "SELECT id FROM scoring_main_role_rule FOR UPDATE",
    ] {
        conn.execute_raw(Statement::from_string(
            DatabaseBackend::MySql,
            sql.to_owned(),
        ))
        .await
        .map_err(failed)?;
    }
    Ok(())
}

async fn run_exists(conn: &impl ConnectionTrait) -> Result<bool, StoreError> {
    let found = conn
        .query_one_raw(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT 1 FROM scoring_role_run LIMIT 1".to_owned(),
        ))
        .await
        .map_err(failed)?;

    Ok(found.is_some())
}

async fn load_catalog(
    conn: &impl ConnectionTrait,
) -> Result<crate::store::scoring_catalog::Catalog, StoreError> {
    let roles = RoleSql::find_by_statement(Statement::from_string(
        DatabaseBackend::MySql,
        "SELECT id, name, formula_id FROM scoring_role".to_owned(),
    ))
    .all(conn)
    .await
    .map_err(failed)?;
    let assignments = AssignmentSql::find_by_statement(Statement::from_string(
        DatabaseBackend::MySql,
        "SELECT id, person_id, role_id, kind, source,
                CAST(valid_from AS CHAR) AS valid_from,
                CAST(valid_to AS CHAR) AS valid_to
         FROM scoring_person_role"
            .to_owned(),
    ))
    .all(conn)
    .await
    .map_err(failed)?;
    let rule = RuleSql::find_by_statement(Statement::from_string(
        DatabaseBackend::MySql,
        "SELECT id, source, field_name, CAST(cases AS CHAR) AS cases, default_role_id
         FROM scoring_main_role_rule LIMIT 1"
            .to_owned(),
    ))
    .one(conn)
    .await
    .map_err(failed)?;
    catalog_of(roles, assignments, rule)
}

async fn save_catalog(
    conn: &impl ConnectionTrait,
    catalog: &crate::store::scoring_catalog::Catalog,
) -> Result<(), StoreError> {
    for statement in [
        "DELETE FROM scoring_role",
        "DELETE FROM scoring_person_role",
        "DELETE FROM scoring_main_role_rule",
    ] {
        conn.execute_raw(Statement::from_string(
            DatabaseBackend::MySql,
            statement.to_owned(),
        ))
        .await
        .map_err(failed)?;
    }
    for role in &catalog.roles {
        conn.execute_raw(Statement::from_sql_and_values(
            DbBackend::MySql,
            "INSERT INTO scoring_role (id, name, formula_id) VALUES (?, ?, ?)",
            [
                role.id.to_string().into(),
                role.name.clone().into(),
                role.formula_id.map(|id| id.to_string()).into(),
            ],
        ))
        .await
        .map_err(failed)?;
    }
    for row in &catalog.assignments {
        conn.execute_raw(Statement::from_sql_and_values(
            DbBackend::MySql,
            "INSERT INTO scoring_person_role
                (id, person_id, role_id, kind, source, valid_from, valid_to)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            [
                row.id.to_string().into(),
                row.person_id.clone().into(),
                row.role_id.map(|id| id.to_string()).into(),
                kind_name(row.kind).into(),
                source_name(row.source).into(),
                row.valid_from.map(|date| date.to_string()).into(),
                row.valid_to.map(|date| date.to_string()).into(),
            ],
        ))
        .await
        .map_err(failed)?;
    }
    let cases = serde_json::to_string(&case_json(&catalog.rule)).map_err(|error| {
        tracing::error!(%error, "the main role rule could not be encoded");
        StoreError::Failed
    })?;
    conn.execute_raw(Statement::from_sql_and_values(
        DbBackend::MySql,
        "INSERT INTO scoring_main_role_rule (id, source, field_name, cases, default_role_id)
         VALUES (?, ?, ?, ?, ?)",
        [
            catalog.rule.id.to_string().into(),
            catalog.rule.source.clone().into(),
            catalog.rule.field.clone().into(),
            cases.into(),
            catalog.rule.default_role_id.map(|id| id.to_string()).into(),
        ],
    ))
    .await
    .map_err(failed)?;
    Ok(())
}

pub(super) fn catalog_of(
    roles: Vec<RoleSql>,
    assignments: Vec<AssignmentSql>,
    rule: Option<RuleSql>,
) -> Result<crate::store::scoring_catalog::Catalog, StoreError> {
    let roles = roles
        .into_iter()
        .map(|role| {
            Ok(crate::store::scoring_catalog::RoleRecord {
                id: parse_id(&role.id)?,
                name: role.name,
                formula_id: role.formula_id.as_deref().map(parse_id).transpose()?,
            })
        })
        .collect::<Result<Vec<_>, StoreError>>()?;
    let assignments = assignments
        .into_iter()
        .map(assignment_of)
        .collect::<Result<Vec<_>, StoreError>>()?;
    let rule = match rule {
        Some(rule) => rule_of(rule)?,
        None => return Err(StoreError::Failed),
    };
    Ok(crate::store::scoring_catalog::Catalog {
        roles,
        assignments,
        rule,
    })
}

fn assignment_of(
    row: AssignmentSql,
) -> Result<crate::domain::scoring::roles::PersonRole, StoreError> {
    Ok(crate::domain::scoring::roles::PersonRole {
        id: parse_id(&row.id)?,
        person_id: row.person_id,
        role_id: row.role_id.as_deref().map(parse_id).transpose()?,
        kind: match row.kind.as_str() {
            "main" => crate::domain::scoring::roles::RoleKind::Main,
            "additional" => crate::domain::scoring::roles::RoleKind::Additional,
            _ => return Err(StoreError::Failed),
        },
        source: match row.source.as_str() {
            "admin" => crate::domain::scoring::roles::RoleSource::Admin,
            "rule" => crate::domain::scoring::roles::RoleSource::Rule,
            "default" => crate::domain::scoring::roles::RoleSource::Default,
            _ => return Err(StoreError::Failed),
        },
        valid_from: row.valid_from.as_deref().map(parse_day).transpose()?,
        valid_to: row.valid_to.as_deref().map(parse_day).transpose()?,
    })
}

fn rule_of(row: RuleSql) -> Result<crate::domain::scoring::roles::MainRoleRule, StoreError> {
    let cases: Vec<serde_json::Value> = serde_json::from_str(&row.cases).map_err(failed)?;
    let mut parsed = Vec::new();
    for case in cases {
        let Some(regex) = case.get("regex").and_then(serde_json::Value::as_str) else {
            return Err(StoreError::Failed);
        };
        let Some(role_id) = case.get("role_id").and_then(serde_json::Value::as_str) else {
            return Err(StoreError::Failed);
        };
        parsed.push(crate::domain::scoring::roles::RoleCase {
            regex: regex.to_owned(),
            role_id: parse_id(role_id)?,
        });
    }
    Ok(crate::domain::scoring::roles::MainRoleRule {
        id: parse_id(&row.id)?,
        source: row.source,
        field: row.field_name,
        cases: parsed,
        default_role_id: row.default_role_id.as_deref().map(parse_id).transpose()?,
    })
}

fn case_json(rule: &crate::domain::scoring::roles::MainRoleRule) -> Vec<serde_json::Value> {
    rule.cases
        .iter()
        .map(|case| {
            serde_json::json!({
                "regex": case.regex,
                "role_id": case.role_id.to_string(),
            })
        })
        .collect()
}

fn parse_id(value: &str) -> Result<uuid::Uuid, StoreError> {
    uuid::Uuid::parse_str(value.trim()).map_err(|_| StoreError::Failed)
}

fn parse_day(value: &str) -> Result<chrono::NaiveDate, StoreError> {
    let text = value.trim();
    let day = if text.len() >= 10 { &text[..10] } else { text };
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| StoreError::Failed)
}

fn kind_name(kind: crate::domain::scoring::roles::RoleKind) -> &'static str {
    match kind {
        crate::domain::scoring::roles::RoleKind::Main => "main",
        crate::domain::scoring::roles::RoleKind::Additional => "additional",
    }
}

fn source_name(source: crate::domain::scoring::roles::RoleSource) -> &'static str {
    match source {
        crate::domain::scoring::roles::RoleSource::Admin => "admin",
        crate::domain::scoring::roles::RoleSource::Rule => "rule",
        crate::domain::scoring::roles::RoleSource::Default => "default",
    }
}
