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
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredConfig {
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
        document: &Value,
        by: &str,
        expected: Option<u64>,
    ) -> Result<u64, StoreError>;
    async fn config(&self, version: u64) -> Result<Option<StoredConfig>, StoreError>;
    async fn latest_config(&self) -> Result<Option<StoredConfig>, StoreError>;
    async fn latest_any(&self) -> Result<Option<StoredConfig>, StoreError>;
    async fn baseline_run(
        &self,
        from: &str,
        to: &str,
        compat_id: &str,
    ) -> Result<Option<StoredRun>, StoreError>;
    async fn list_configs(&self) -> Result<Vec<ConfigMeta>, StoreError>;
    async fn activate(&self, version: u64, by: &str) -> Result<(), StoreError>;
    async fn active_version(&self) -> Result<Option<u64>, StoreError>;
    async fn insert_run(&self, id: &str, document: &Value, by: &str) -> Result<(), StoreError>;
    async fn latest_run(&self) -> Result<Option<StoredRun>, StoreError>;
}

#[derive(Debug, Default)]
struct MemoryState {
    configs: Vec<StoredConfig>,
    runs: Vec<StoredRun>,
    active: Option<u64>,
}

#[derive(Debug, Default)]
pub(crate) struct MemoryScoring {
    state: Mutex<MemoryState>,
}

impl MemoryScoring {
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
        document: &Value,
        by: &str,
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        let mut state = self.lock();
        let current = state.configs.last().map_or(0, |config| config.version);
        if let Some(expected) = expected
            && expected != current
        {
            return Err(StoreError::Conflict);
        }
        let version = current.saturating_add(1);
        state.configs.push(StoredConfig {
            version,
            document: document.clone(),
            created_by: by.to_owned(),
            created_at: chrono::DateTime::UNIX_EPOCH.naive_utc(),
        });
        Ok(version)
    }

    async fn config(&self, version: u64) -> Result<Option<StoredConfig>, StoreError> {
        Ok(self
            .lock()
            .configs
            .iter()
            .find(|config| config.version == version)
            .cloned())
    }

    async fn latest_config(&self) -> Result<Option<StoredConfig>, StoreError> {
        Ok(self
            .lock()
            .configs
            .iter()
            .rev()
            .find(|config| !crate::domain::scoring::plan::is_v2_document(&config.document))
            .cloned())
    }

    async fn latest_any(&self) -> Result<Option<StoredConfig>, StoreError> {
        Ok(self.lock().configs.last().cloned())
    }

    async fn baseline_run(
        &self,
        from: &str,
        to: &str,
        compat_id: &str,
    ) -> Result<Option<StoredRun>, StoreError> {
        let field = |run: &StoredRun, name: &str| {
            run.document
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let state = self.lock();
        let candidates = state.runs.iter().enumerate().filter(|(_, run)| {
            let exact = field(run, "from").as_deref() == Some(from)
                && field(run, "to").as_deref() == Some(to);
            let snapshot = field(run, "kind").as_deref() == Some("snapshot")
                && field(run, "to").is_some_and(|end| end.as_str() <= to);
            field(run, "scoring_compat_id").as_deref() == Some(compat_id) && (exact || snapshot)
        });
        Ok(candidates
            .max_by_key(|(order, run)| {
                let exact = field(run, "from").as_deref() == Some(from)
                    && field(run, "to").as_deref() == Some(to);
                let snapshot = field(run, "kind").as_deref() == Some("snapshot");
                (exact, snapshot, *order)
            })
            .map(|(_, run)| run.clone()))
    }

    async fn activate(&self, version: u64, _by: &str) -> Result<(), StoreError> {
        let mut state = self.lock();
        if !state.configs.iter().any(|config| config.version == version) {
            return Err(StoreError::Failed);
        }
        state.active = Some(version);
        Ok(())
    }

    async fn active_version(&self) -> Result<Option<u64>, StoreError> {
        Ok(self.lock().active)
    }

    async fn list_configs(&self) -> Result<Vec<ConfigMeta>, StoreError> {
        let mut listed: Vec<ConfigMeta> = self
            .lock()
            .configs
            .iter()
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
        self.lock().runs.push(StoredRun {
            id: id.to_owned(),
            document: document.clone(),
            created_by: by.to_owned(),
            created_at: chrono::DateTime::UNIX_EPOCH.naive_utc(),
        });
        Ok(())
    }

    async fn latest_run(&self) -> Result<Option<StoredRun>, StoreError> {
        Ok(self
            .lock()
            .runs
            .iter()
            .rev()
            .find(|run| !is_snapshot(&run.document))
            .cloned())
    }
}

fn is_snapshot(document: &Value) -> bool {
    document.get("kind").and_then(Value::as_str) == Some("snapshot")
}

#[derive(Debug, Clone)]
pub(crate) struct MariaScoring {
    db: DatabaseConnection,
}

impl MariaScoring {
    pub(crate) fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

#[derive(Debug, FromQueryResult)]
struct VersionOnly {
    version: Option<i64>,
}

#[derive(Debug, FromQueryResult)]
struct ConfigRow {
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

// INVARIANT: every statement inserts a new config version or a new run. Nothing updates a stored row.
#[async_trait]
impl ScoringStore for MariaScoring {
    async fn insert_config(
        &self,
        document: &Value,
        by: &str,
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        let body = serde_json::to_string(document).map_err(|error| {
            tracing::error!(%error, "a scoring config could not be encoded");
            StoreError::Failed
        })?;
        let transaction = self.db.begin().await.map_err(failed)?;
        let current = VersionOnly::find_by_statement(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT CAST(MAX(version) AS SIGNED) AS version FROM scoring_config_version FOR UPDATE"
                .to_owned(),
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
                "INSERT INTO scoring_config_version (version, document, created_by, created_at)
                 VALUES (?, ?, ?, UTC_TIMESTAMP(6))",
                [stored.into(), body.into(), by.into()],
            ))
            .await
            .map_err(failed)?;
        transaction.commit().await.map_err(failed)?;
        Ok(version)
    }

    async fn config(&self, version: u64) -> Result<Option<StoredConfig>, StoreError> {
        let version = i64::try_from(version).map_err(|_| StoreError::Failed)?;
        let row = ConfigRow::find_by_statement(Statement::from_sql_and_values(
            DbBackend::MySql,
            "SELECT CAST(version AS SIGNED) AS version, CAST(document AS CHAR) AS document, created_by, created_at
             FROM scoring_config_version WHERE version = ?",
            [version.into()],
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        row.map(config_of).transpose()
    }

    async fn latest_config(&self) -> Result<Option<StoredConfig>, StoreError> {
        self.latest_config_where(
            "JSON_EXTRACT(document, '$.schema_version') IS NULL OR JSON_UNQUOTE(JSON_EXTRACT(document, '$.schema_version')) <> '2'",
        )
        .await
    }

    async fn latest_any(&self) -> Result<Option<StoredConfig>, StoreError> {
        self.latest_config_where("1 = 1").await
    }

    async fn baseline_run(
        &self,
        from: &str,
        to: &str,
        compat_id: &str,
    ) -> Result<Option<StoredRun>, StoreError> {
        let row = RunRow::find_by_statement(Statement::from_sql_and_values(
            DbBackend::MySql,
            "SELECT id, CAST(document AS CHAR) AS document, created_by, created_at
             FROM scoring_run
             WHERE run_compat_id = ?
               AND ((run_from = ? AND run_to = ?) OR (run_kind = 'snapshot' AND run_to <= ?))
             ORDER BY (run_from = ? AND run_to = ?) DESC, run_kind = 'snapshot' DESC,
               created_at DESC, id DESC
             LIMIT 1",
            [
                compat_id.into(),
                from.into(),
                to.into(),
                to.into(),
                from.into(),
                to.into(),
            ],
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        row.map(run_of).transpose()
    }

    async fn list_configs(&self) -> Result<Vec<ConfigMeta>, StoreError> {
        let rows = MetaRow::find_by_statement(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT CAST(version AS SIGNED) AS version, created_by, created_at FROM scoring_config_version
             ORDER BY version DESC"
                .to_owned(),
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

    async fn activate(&self, version: u64, by: &str) -> Result<(), StoreError> {
        if self.config(version).await?.is_none() {
            return Err(StoreError::Failed);
        }
        self.db
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::MySql,
                "INSERT INTO scoring_active_plan (id, plan_version, activated_at, activated_by)
                 VALUES (1, ?, UTC_TIMESTAMP(6), ?)
                 ON DUPLICATE KEY UPDATE plan_version = VALUES(plan_version),
                   activated_at = UTC_TIMESTAMP(6), activated_by = VALUES(activated_by)",
                [version.into(), by.into()],
            ))
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn active_version(&self) -> Result<Option<u64>, StoreError> {
        let row = VersionOnly::find_by_statement(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT CAST(plan_version AS SIGNED) AS version FROM scoring_active_plan WHERE id = 1"
                .to_owned(),
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        match row.and_then(|row| row.version) {
            Some(version) => Ok(Some(
                u64::try_from(version).map_err(|_| StoreError::Failed)?,
            )),
            None => Ok(None),
        }
    }

    async fn insert_run(&self, id: &str, document: &Value, by: &str) -> Result<(), StoreError> {
        let body = serde_json::to_string(document).map_err(|error| {
            tracing::error!(%error, "a scoring run could not be encoded");
            StoreError::Failed
        })?;
        self.db
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::MySql,
                "INSERT INTO scoring_run (id, document, created_by, created_at)
                 VALUES (?, ?, ?, UTC_TIMESTAMP(6))",
                [id.into(), body.into(), by.into()],
            ))
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn latest_run(&self) -> Result<Option<StoredRun>, StoreError> {
        self.latest_of(
            "JSON_EXTRACT(document, '$.kind') IS NULL OR JSON_UNQUOTE(JSON_EXTRACT(document, '$.kind')) <> 'snapshot'",
        )
        .await
    }
}

impl MariaScoring {
    async fn latest_of(&self, filter: &str) -> Result<Option<StoredRun>, StoreError> {
        let row = RunRow::find_by_statement(Statement::from_string(
            DatabaseBackend::MySql,
            format!(
                "SELECT id, CAST(document AS CHAR) AS document, created_by, created_at
                 FROM scoring_run WHERE {filter} ORDER BY created_at DESC, id DESC LIMIT 1"
            ),
        ))
        .one(&self.db)
        .await
        .map_err(failed)?;
        row.map(run_of).transpose()
    }

    async fn latest_config_where(&self, filter: &str) -> Result<Option<StoredConfig>, StoreError> {
        let sql = format!(
            "SELECT CAST(version AS SIGNED) AS version, CAST(document AS CHAR) AS document, created_by, created_at
             FROM scoring_config_version WHERE {filter} ORDER BY version DESC LIMIT 1"
        );
        let row = ConfigRow::find_by_statement(Statement::from_string(DatabaseBackend::MySql, sql))
            .one(&self.db)
            .await
            .map_err(failed)?;
        row.map(config_of).transpose()
    }
}

fn config_of(row: ConfigRow) -> Result<StoredConfig, StoreError> {
    Ok(StoredConfig {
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MemoryScoring, ScoringStore};

    #[tokio::test]
    async fn a_new_config_does_not_replace_the_previous_one() {
        let store = MemoryScoring::default();
        let first = json!({"name": "first"});
        let second = json!({"name": "second"});

        let one = store
            .insert_config(&first, "admin", None)
            .await
            .unwrap_or(0);
        let two = store
            .insert_config(&second, "admin", Some(one))
            .await
            .unwrap_or(0);
        let kept = store.config(one).await.unwrap_or(None);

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
    async fn a_snapshot_after_the_compared_window_is_no_baseline() {
        let store = MemoryScoring::default();
        let snapshot = json!({
            "kind": "snapshot",
            "from": "2026-03-01",
            "to": "2026-06-01",
            "scoring_compat_id": "compat",
        });
        store
            .insert_run("snapshot", &snapshot, "system")
            .await
            .unwrap_or(());

        let before = store
            .baseline_run("2026-02-01", "2026-05-01", "compat")
            .await;
        let after = store
            .baseline_run("2026-03-03", "2026-06-03", "compat")
            .await;

        assert_eq!(before.unwrap_or(None).map(|run| run.id), None);
        assert_eq!(
            after.unwrap_or(None).map(|run| run.id),
            Some("snapshot".to_owned())
        );
    }
}
