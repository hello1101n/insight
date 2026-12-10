use std::sync::Mutex;

use async_trait::async_trait;
use chrono::NaiveDateTime;
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbBackend, FromQueryResult, Statement,
    TransactionTrait,
};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub(crate) enum StoreError {
    #[error("the scoring store failed")]
    Failed,
    #[error("the scoring config version changed")]
    Conflict,
    #[error("the role was not found")]
    Missing,
    #[error("a role with that name exists")]
    NameTaken,
    #[error("the role name is not valid")]
    Invalid,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredConfig {
    pub(crate) role_id: uuid::Uuid,
    pub(crate) version: u64,
    pub(crate) document: Value,
    pub(crate) created_by: String,
    pub(crate) created_at: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigMeta {
    pub(crate) version: u64,
    pub(crate) created_by: String,
    pub(crate) created_at: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredRun {
    pub(crate) id: String,
    pub(crate) document: Value,
    pub(crate) created_by: String,
    pub(crate) created_at: NaiveDateTime,
}

#[async_trait]
pub(crate) trait ScoringStore: Send + Sync + std::fmt::Debug {
    async fn insert_config(
        &self,
        role_id: uuid::Uuid,
        formula_id: uuid::Uuid,
        document: &Value,
        by: &str,
        expected: Option<u64>,
    ) -> Result<u64, StoreError>;
    async fn config(
        &self,
        role_id: uuid::Uuid,
        version: u64,
    ) -> Result<Option<StoredConfig>, StoreError>;
    async fn latest_config(&self, role_id: uuid::Uuid) -> Result<Option<StoredConfig>, StoreError>;
    async fn list_configs(&self, role_id: uuid::Uuid) -> Result<Vec<ConfigMeta>, StoreError>;
    async fn insert_run(&self, id: &str, document: &Value, by: &str) -> Result<(), StoreError>;
    async fn latest_run(&self) -> Result<Option<StoredRun>, StoreError>;
    async fn has_run(&self) -> Result<bool, StoreError>;
    async fn delete_role(
        &self,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError>;
    async fn list_roles(
        &self,
    ) -> Result<Vec<crate::store::scoring_catalog::RoleRecord>, StoreError>;
    async fn create_role(
        &self,
        name: &str,
        formula_id: Option<uuid::Uuid>,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError>;
    async fn update_role(
        &self,
        id: uuid::Uuid,
        name: Option<&str>,
        formula: crate::store::scoring_catalog::FormulaLink,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError>;
    async fn rule(&self) -> Result<crate::domain::scoring::roles::MainRoleRule, StoreError>;
    async fn save_rule(
        &self,
        rule: &crate::domain::scoring::roles::MainRoleRule,
    ) -> Result<(), StoreError>;
    async fn assignments(
        &self,
    ) -> Result<Vec<crate::domain::scoring::roles::PersonRole>, StoreError>;
    async fn set_main(
        &self,
        person_id: &str,
        role_id: Option<uuid::Uuid>,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError>;
    async fn clear_main(&self, person_id: &str, on: chrono::NaiveDate) -> Result<bool, StoreError>;
    async fn add_additional(
        &self,
        person_id: &str,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError>;
    async fn remove_additional(
        &self,
        person_id: &str,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError>;
    #[cfg(test)]
    async fn save_assignments(
        &self,
        rows: Vec<crate::domain::scoring::roles::PersonRole>,
    ) -> Result<(), StoreError>;
    async fn apply_resolutions(
        &self,
        resolved: &[crate::domain::scoring::roles::ResolvedMain],
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError>;
}

const TRIM_RUNS: &str = "DELETE FROM scoring_role_run WHERE id NOT IN (SELECT id FROM (SELECT id FROM scoring_role_run ORDER BY created_at DESC, id DESC LIMIT ?) AS kept)";

#[derive(Debug, Default)]
struct MemoryState {
    configs: Vec<StoredConfig>,
    runs: Vec<StoredRun>,
    catalog: crate::store::scoring_catalog::Catalog,
}

#[derive(Debug)]
pub(crate) struct MemoryScoring {
    state: Mutex<MemoryState>,
    runs_kept: u64,
}

impl Default for MemoryScoring {
    fn default() -> Self {
        Self::keeping(crate::domain::scoring::DEFAULT_RUNS_KEPT)
    }
}

impl MemoryScoring {
    pub(crate) fn keeping(runs_kept: u64) -> Self {
        Self {
            state: Mutex::default(),
            runs_kept,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemoryState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[async_trait]
impl ScoringStore for MemoryScoring {
    async fn insert_config(
        &self,
        role_id: uuid::Uuid,
        formula_id: uuid::Uuid,
        document: &Value,
        by: &str,
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        let mut state = self.lock();
        let current = state
            .configs
            .iter()
            .filter(|config| config.role_id == role_id)
            .map(|config| config.version)
            .max()
            .unwrap_or(0);
        if let Some(expected) = expected
            && expected != current
        {
            return Err(StoreError::Conflict);
        }
        let version = current.saturating_add(1);
        let link = crate::store::scoring_catalog::FormulaLink::Set(Some(formula_id));
        let differs = state
            .catalog
            .roles
            .iter()
            .any(|role| role.id == role_id && role.formula_id != Some(formula_id));
        if differs {
            state.catalog.update_role(role_id, None, &link)?;
        }
        state.configs.push(StoredConfig {
            role_id,
            version,
            document: document.clone(),
            created_by: by.to_owned(),
            created_at: chrono::DateTime::UNIX_EPOCH.naive_utc(),
        });
        Ok(version)
    }

    async fn config(
        &self,
        role_id: uuid::Uuid,
        version: u64,
    ) -> Result<Option<StoredConfig>, StoreError> {
        Ok(self
            .lock()
            .configs
            .iter()
            .find(|config| config.role_id == role_id && config.version == version)
            .cloned())
    }

    async fn latest_config(&self, role_id: uuid::Uuid) -> Result<Option<StoredConfig>, StoreError> {
        Ok(self
            .lock()
            .configs
            .iter()
            .filter(|config| config.role_id == role_id)
            .max_by_key(|config| config.version)
            .cloned())
    }

    async fn list_configs(&self, role_id: uuid::Uuid) -> Result<Vec<ConfigMeta>, StoreError> {
        let mut listed: Vec<ConfigMeta> = self
            .lock()
            .configs
            .iter()
            .filter(|config| config.role_id == role_id)
            .map(|config| ConfigMeta {
                version: config.version,
                created_by: config.created_by.clone(),
                created_at: config.created_at,
            })
            .collect();
        listed.reverse();
        Ok(listed)
    }

    async fn insert_run(&self, id: &str, document: &Value, by: &str) -> Result<(), StoreError> {
        let mut state = self.lock();
        state.runs.push(StoredRun {
            id: id.to_owned(),
            document: document.clone(),
            created_by: by.to_owned(),
            created_at: chrono::DateTime::UNIX_EPOCH.naive_utc(),
        });

        let kept = usize::try_from(self.runs_kept).unwrap_or(usize::MAX);
        let excess = state.runs.len().saturating_sub(kept);
        state.runs.drain(..excess);
        Ok(())
    }

    async fn latest_run(&self) -> Result<Option<StoredRun>, StoreError> {
        Ok(self.lock().runs.last().cloned())
    }

    async fn has_run(&self) -> Result<bool, StoreError> {
        Ok(!self.lock().runs.is_empty())
    }

    async fn delete_role(
        &self,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.lock().catalog.delete_role(role_id, on)
    }

    async fn list_roles(
        &self,
    ) -> Result<Vec<crate::store::scoring_catalog::RoleRecord>, StoreError> {
        Ok(self.lock().catalog.roles.clone())
    }

    async fn create_role(
        &self,
        name: &str,
        formula_id: Option<uuid::Uuid>,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError> {
        self.lock().catalog.create_role(name, formula_id)
    }

    async fn update_role(
        &self,
        id: uuid::Uuid,
        name: Option<&str>,
        formula: crate::store::scoring_catalog::FormulaLink,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError> {
        self.lock().catalog.update_role(id, name, &formula)
    }

    async fn rule(&self) -> Result<crate::domain::scoring::roles::MainRoleRule, StoreError> {
        Ok(self.lock().catalog.rule.clone())
    }

    async fn save_rule(
        &self,
        rule: &crate::domain::scoring::roles::MainRoleRule,
    ) -> Result<(), StoreError> {
        self.lock().catalog.rule = rule.clone();
        Ok(())
    }

    async fn assignments(
        &self,
    ) -> Result<Vec<crate::domain::scoring::roles::PersonRole>, StoreError> {
        Ok(self.lock().catalog.assignments.clone())
    }

    async fn set_main(
        &self,
        person_id: &str,
        role_id: Option<uuid::Uuid>,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        let mut state = self.lock();
        let run_published = !state.runs.is_empty();

        state
            .catalog
            .set_main(person_id, role_id, on, run_published)
    }

    async fn clear_main(&self, person_id: &str, on: chrono::NaiveDate) -> Result<bool, StoreError> {
        self.lock().catalog.clear_main(person_id, on)
    }

    async fn add_additional(
        &self,
        person_id: &str,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.lock().catalog.add_additional(person_id, role_id, on)
    }

    async fn remove_additional(
        &self,
        person_id: &str,
        role_id: uuid::Uuid,
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        self.lock()
            .catalog
            .remove_additional(person_id, role_id, on)
    }

    #[cfg(test)]
    async fn save_assignments(
        &self,
        rows: Vec<crate::domain::scoring::roles::PersonRole>,
    ) -> Result<(), StoreError> {
        self.lock().catalog.save_assignments(rows);
        Ok(())
    }

    async fn apply_resolutions(
        &self,
        resolved: &[crate::domain::scoring::roles::ResolvedMain],
        on: chrono::NaiveDate,
    ) -> Result<(), StoreError> {
        let mut state = self.lock();
        let run_published = !state.runs.is_empty();

        state.catalog.apply_resolutions(resolved, on, run_published);
        Ok(())
    }
}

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

// INVARIANT: insert_config adds a row and links the role to the formula in one transaction. insert_run adds a row and trims the older runs beyond runs_kept in one transaction. save_catalog replaces the role, assignment, and rule rows in one transaction.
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

    async fn insert_run(&self, id: &str, document: &Value, by: &str) -> Result<(), StoreError> {
        let body = serde_json::to_string(document).map_err(|error| {
            tracing::error!(%error, "a scoring run could not be encoded");
            StoreError::Failed
        })?;
        let transaction = self.db.begin().await.map_err(failed)?;
        transaction
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::MySql,
                "INSERT INTO scoring_role_run (id, document, created_by, created_at)
                 VALUES (?, ?, ?, UTC_TIMESTAMP(6))",
                [id.into(), body.into(), by.into()],
            ))
            .await
            .map_err(failed)?;
        transaction
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::MySql,
                TRIM_RUNS,
                [self.runs_kept.into()],
            ))
            .await
            .map_err(failed)?;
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
        formula_id: Option<uuid::Uuid>,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError> {
        self.mutate(|catalog| catalog.create_role(name, formula_id))
            .await
    }

    async fn update_role(
        &self,
        id: uuid::Uuid,
        name: Option<&str>,
        formula: crate::store::scoring_catalog::FormulaLink,
    ) -> Result<crate::store::scoring_catalog::RoleRecord, StoreError> {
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

    async fn clear_main(&self, person_id: &str, on: chrono::NaiveDate) -> Result<bool, StoreError> {
        self.mutate(|catalog| catalog.clear_main(person_id, on))
            .await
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
        lock_rows(&transaction).await?;
        let run_published = run_exists(&transaction).await?;
        let mut catalog = load_catalog(&transaction).await?;

        let result = change(&mut catalog, run_published)?;

        save_catalog(&transaction, &catalog).await?;
        transaction.commit().await.map_err(failed)?;
        Ok(result)
    }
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
struct RoleSql {
    id: String,
    name: String,
    formula_id: Option<String>,
}

#[derive(Debug, FromQueryResult)]
struct AssignmentSql {
    id: String,
    person_id: String,
    role_id: Option<String>,
    kind: String,
    source: String,
    valid_from: Option<String>,
    valid_to: Option<String>,
}

#[derive(Debug, FromQueryResult)]
struct RuleSql {
    id: String,
    source: Option<String>,
    field_name: Option<String>,
    cases: String,
    default_role_id: Option<String>,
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

fn catalog_of(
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MemoryScoring, RuleSql, ScoringStore, StoreError, catalog_of};

    fn rule_sql(cases: &str) -> RuleSql {
        RuleSql {
            id: uuid::Uuid::now_v7().to_string(),
            source: None,
            field_name: None,
            cases: cases.to_owned(),
            default_role_id: None,
        }
    }

    #[test]
    fn a_rule_row_that_does_not_parse_is_an_error() {
        let broken = catalog_of(Vec::new(), Vec::new(), Some(rule_sql("not json")));
        assert!(matches!(broken, Err(StoreError::Failed)), "{broken:?}");

        let incomplete = catalog_of(
            Vec::new(),
            Vec::new(),
            Some(rule_sql(r#"[{"regex": "^dev"}]"#)),
        );
        assert!(
            matches!(incomplete, Err(StoreError::Failed)),
            "{incomplete:?}"
        );

        let missing = catalog_of(Vec::new(), Vec::new(), None);
        assert!(matches!(missing, Err(StoreError::Failed)), "{missing:?}");
    }

    #[tokio::test]
    async fn a_saved_config_links_its_role_to_the_formula() {
        let store = MemoryScoring::default();
        let role = store
            .create_role("Designer", None)
            .await
            .unwrap_or_else(|error| panic!("the role is created: {error}"));
        let formula = uuid::Uuid::now_v7();

        store
            .insert_config(role.id, formula, &json!({"name": "first"}), "admin", None)
            .await
            .unwrap_or_else(|error| panic!("the config is saved: {error}"));

        let roles = store
            .list_roles()
            .await
            .unwrap_or_else(|error| panic!("the roles list: {error}"));
        assert_eq!(roles[0].formula_id, Some(formula));
    }

    #[tokio::test]
    async fn a_rejected_config_leaves_the_role_link_alone() {
        let store = MemoryScoring::default();
        let first = uuid::Uuid::now_v7();
        let role = store
            .create_role("Designer", Some(first))
            .await
            .unwrap_or_else(|error| panic!("the role is created: {error}"));

        let result = store
            .insert_config(
                role.id,
                uuid::Uuid::now_v7(),
                &json!({"name": "late"}),
                "admin",
                Some(7),
            )
            .await;

        assert!(result.is_err());
        let roles = store
            .list_roles()
            .await
            .unwrap_or_else(|error| panic!("the roles list: {error}"));
        assert_eq!(roles[0].formula_id, Some(first));
    }

    #[tokio::test]
    async fn a_new_config_does_not_replace_the_previous_one() {
        let store = MemoryScoring::default();
        let first = json!({"name": "first"});
        let second = json!({"name": "second"});

        let role = uuid::Uuid::nil();
        let one = store
            .insert_config(role, uuid::Uuid::now_v7(), &first, "admin", None)
            .await
            .unwrap_or(0);
        let two = store
            .insert_config(role, uuid::Uuid::now_v7(), &second, "admin", Some(one))
            .await
            .unwrap_or(0);
        let kept = store.config(role, one).await.unwrap_or(None);

        assert_eq!(one, 1);
        assert_eq!(two, 2);
        assert_eq!(kept.map(|config| config.document), Some(first));
    }

    #[tokio::test]
    async fn a_new_run_does_not_replace_the_previous_one() {
        let store = MemoryScoring::default();
        store
            .insert_run("run-1", &json!({"n": 1}), "admin")
            .await
            .unwrap_or(());
        store
            .insert_run("run-2", &json!({"n": 2}), "admin")
            .await
            .unwrap_or(());

        let latest = store.latest_run().await.unwrap_or(None);

        assert_eq!(latest.map(|run| run.id), Some("run-2".to_owned()));
    }

    #[tokio::test]
    async fn insert_run_keeps_the_newest_runs() {
        let store = MemoryScoring::keeping(2);

        for id in ["run-1", "run-2", "run-3"] {
            store
                .insert_run(id, &json!({"id": id}), "admin")
                .await
                .unwrap_or_else(|error| panic!("{error}"));
        }

        let kept: Vec<String> = store.lock().runs.iter().map(|run| run.id.clone()).collect();
        assert_eq!(kept, ["run-2", "run-3"]);
    }

    #[tokio::test]
    async fn the_store_has_a_run_only_once_one_is_stored() {
        let store = MemoryScoring::default();
        let before = store
            .has_run()
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        store
            .insert_run("run-1", &json!({"n": 1}), "admin")
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        let after = store
            .has_run()
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(!before);
        assert!(after);
    }

    fn day(year: i32, month: u32, day_of_month: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(year, month, day_of_month)
            .unwrap_or_else(|| panic!("date {year}-{month}-{day_of_month}"))
    }

    fn open_main<'a>(
        rows: &'a [crate::domain::scoring::roles::PersonRole],
        person: &str,
    ) -> Vec<&'a crate::domain::scoring::roles::PersonRole> {
        rows.iter()
            .filter(|row| {
                row.person_id == person
                    && row.kind == crate::domain::scoring::roles::RoleKind::Main
                    && row.valid_to.is_none()
            })
            .collect()
    }

    #[tokio::test]
    async fn deleting_a_role_closes_its_assignments_and_blocks_the_rule() {
        let store = MemoryScoring::default();
        let ic = store
            .create_role("IC", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let manager = store
            .create_role("Manager", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let on = day(2026, 8, 1);
        store
            .set_main("ada", Some(ic.id), on)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .set_main("bea", Some(manager.id), on)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .add_additional("bea", ic.id, on)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let mut rule = store.rule().await.unwrap_or_else(|error| panic!("{error}"));
        rule.cases = vec![
            crate::domain::scoring::roles::RoleCase {
                regex: "eng".to_owned(),
                role_id: ic.id,
            },
            crate::domain::scoring::roles::RoleCase {
                regex: "lead".to_owned(),
                role_id: manager.id,
            },
        ];
        rule.default_role_id = Some(ic.id);
        store
            .save_rule(&rule)
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        let renamed = store
            .update_role(
                ic.id,
                Some("Individual"),
                crate::store::scoring_catalog::FormulaLink::Set(None),
            )
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(renamed.name, "Individual");
        assert_eq!(
            open_main(&store.assignments().await.unwrap_or_default(), "ada").len(),
            1
        );

        store
            .delete_role(ic.id, day(2026, 8, 2))
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let roles = store.list_roles().await.unwrap_or_default();
        assert!(roles.iter().all(|role| role.id != ic.id));
        let rows = store.assignments().await.unwrap_or_default();
        let ada = open_main(&rows, "ada");
        assert_eq!(ada.len(), 1);
        assert_eq!(ada[0].role_id, None);
        assert_eq!(
            ada[0].source,
            crate::domain::scoring::roles::RoleSource::Admin
        );
        assert!(rows.iter().any(|row| {
            row.person_id == "bea"
                && row.kind == crate::domain::scoring::roles::RoleKind::Additional
                && row.valid_to == Some(day(2026, 8, 2))
        }));
        assert_eq!(open_main(&rows, "bea")[0].role_id, Some(manager.id));
        let rule = store.rule().await.unwrap_or_else(|error| panic!("{error}"));
        assert!(rule.cases.iter().all(|case| case.role_id != ic.id));
        assert_eq!(rule.default_role_id, None);

        let people = vec![crate::domain::scoring::roles::PersonField {
            person_id: "ada".to_owned(),
            value: Some("Engineer".to_owned()),
        }];
        let admin = vec![crate::domain::scoring::roles::AdminMain {
            person_id: "ada".to_owned(),
            role_id: None,
        }];
        let resolved = crate::domain::scoring::roles::resolve_main_roles(&rule, &people, &admin)
            .unwrap_or_default();
        assert_eq!(resolved[0].role_id, None);
        assert_eq!(
            resolved[0].source,
            Some(crate::domain::scoring::roles::RoleSource::Admin)
        );
    }

    #[tokio::test]
    async fn a_second_main_role_closes_the_first_row() {
        let store = MemoryScoring::default();
        let ic = store
            .create_role("IC", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let manager = store
            .create_role("Manager", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .set_main("ada", Some(ic.id), day(2026, 1, 1))
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .set_main("ada", Some(manager.id), day(2026, 2, 1))
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let rows = store.assignments().await.unwrap_or_default();
        let open = open_main(&rows, "ada");
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].role_id, Some(manager.id));
        assert_eq!(
            rows.iter()
                .filter(|row| row.kind == crate::domain::scoring::roles::RoleKind::Main)
                .count(),
            2
        );
    }

    #[tokio::test]
    async fn an_admin_main_role_after_the_first_run_starts_on_its_date() {
        let store = MemoryScoring::default();
        let ic = store
            .create_role("IC", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .set_main("ada", Some(ic.id), day(2026, 1, 1))
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .insert_run("run-1", &json!({"n": 1}), "admin")
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        store
            .set_main("bea", Some(ic.id), day(2026, 2, 1))
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        let rows = store.assignments().await.unwrap_or_default();
        assert_eq!(open_main(&rows, "ada")[0].valid_from, None);
        assert_eq!(open_main(&rows, "bea")[0].valid_from, Some(day(2026, 2, 1)));
    }

    #[tokio::test]
    async fn deleting_a_role_commits_the_close_and_the_rule_together() {
        let Some(db) = crate::live_mariadb::database_or_skip().await else {
            return;
        };
        let _turn = crate::live_mariadb::TURN.lock().await;
        let store = super::MariaScoring::new(db, 90);
        let created = store
            .create_role("Probe role", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let on = day(2026, 8, 1);
        store
            .set_main("probe-person", Some(created.id), on)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .add_additional("probe-person", created.id, on)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let mut rule = store.rule().await.unwrap_or_else(|error| panic!("{error}"));
        rule.cases.push(crate::domain::scoring::roles::RoleCase {
            regex: "probe-only".to_owned(),
            role_id: created.id,
        });
        if rule.default_role_id.is_none() {
            rule.default_role_id = Some(created.id);
        }
        let previous_default = rule.default_role_id;
        store
            .save_rule(&rule)
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        store
            .delete_role(created.id, day(2026, 8, 2))
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        let roles = store.list_roles().await.unwrap_or_default();
        assert!(roles.iter().all(|role| role.id != created.id));
        let rows = store.assignments().await.unwrap_or_default();
        let open = open_main(&rows, "probe-person");
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].role_id, None);
        assert!(rows.iter().any(|row| {
            row.person_id == "probe-person"
                && row.kind == crate::domain::scoring::roles::RoleKind::Additional
                && row.valid_to == Some(day(2026, 8, 2))
        }));
        let rule = store.rule().await.unwrap_or_else(|error| panic!("{error}"));
        assert!(rule.cases.iter().all(|case| case.role_id != created.id));
        if previous_default == Some(created.id) {
            assert_eq!(rule.default_role_id, None);
        }
    }

    #[tokio::test]
    async fn insert_run_keeps_the_newest_runs_in_mariadb() {
        let Some(db) = crate::live_mariadb::database_or_skip().await else {
            return;
        };
        let _turn = crate::live_mariadb::TURN.lock().await;
        let store = super::MariaScoring::new(db.clone(), 2);
        let ids: Vec<String> = (0..3).map(|_| crate::live_mariadb::unique("run")).collect();

        for id in &ids {
            store
                .insert_run(id, &json!({"id": id}), "admin")
                .await
                .unwrap_or_else(|error| panic!("{error}"));
        }

        let rows = sea_orm::ConnectionTrait::query_all_raw(
            &db,
            sea_orm::Statement::from_string(
                sea_orm::DbBackend::MySql,
                "SELECT id FROM scoring_role_run".to_owned(),
            ),
        )
        .await
        .unwrap_or_else(|error| panic!("{error}"));
        let stored: Vec<String> = rows
            .iter()
            .filter_map(|row| row.try_get::<String>("", "id").ok())
            .collect();
        assert_eq!(stored.len(), 2, "{stored:?}");
        assert!(!stored.contains(&ids[0]));
        assert!(stored.contains(&ids[1]));
        assert!(stored.contains(&ids[2]));
        let latest = store
            .latest_run()
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(latest.map(|run| run.id), Some(ids[2].clone()));
    }

    #[tokio::test]
    async fn a_main_role_set_after_a_stored_run_starts_on_its_date() {
        let Some(db) = crate::live_mariadb::database_or_skip().await else {
            return;
        };
        let _turn = crate::live_mariadb::TURN.lock().await;
        let store = super::MariaScoring::new(db, 90);
        let role = store
            .create_role(&crate::live_mariadb::unique("Role"), None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let person = uuid::Uuid::now_v7().to_string();

        store
            .insert_run(
                &crate::live_mariadb::unique("run"),
                &json!({"n": 1}),
                "admin",
            )
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        store
            .set_main(&person, Some(role.id), day(2026, 2, 1))
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        let has_run = store
            .has_run()
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let rows = store.assignments().await.unwrap_or_default();
        assert!(has_run);
        assert_eq!(
            open_main(&rows, &person)[0].valid_from,
            Some(day(2026, 2, 1))
        );
    }

    #[tokio::test]
    async fn a_stored_config_links_its_role_and_a_conflict_leaves_the_link() {
        let Some(db) = crate::live_mariadb::database_or_skip().await else {
            return;
        };
        let _turn = crate::live_mariadb::TURN.lock().await;
        let store = super::MariaScoring::new(db, 90);
        let role = store
            .create_role(&crate::live_mariadb::unique("Role"), None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let first = uuid::Uuid::now_v7();
        let formula = serde_json::to_value(crate::domain::scoring::default_formula())
            .unwrap_or_else(|error| panic!("{error}"));

        store
            .insert_config(role.id, first, &formula, "admin", None)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let late = store
            .insert_config(role.id, uuid::Uuid::now_v7(), &formula, "admin", Some(7))
            .await;

        assert!(matches!(late, Err(super::StoreError::Conflict)), "{late:?}");
        let roles = store
            .list_roles()
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        let linked = roles
            .iter()
            .find(|stored| stored.id == role.id)
            .and_then(|stored| stored.formula_id);
        assert_eq!(linked, Some(first));
    }
}
