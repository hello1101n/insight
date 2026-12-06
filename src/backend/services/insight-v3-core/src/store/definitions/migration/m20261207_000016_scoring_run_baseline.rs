use sea_orm::DbErr;
use sea_orm_migration::prelude::*;

const STEPS: [&str; 2] = [
    "ALTER TABLE scoring_run
    ADD COLUMN IF NOT EXISTS run_from VARCHAR(10) AS (JSON_UNQUOTE(JSON_EXTRACT(document, '$.from'))) VIRTUAL,
    ADD COLUMN IF NOT EXISTS run_to VARCHAR(10) AS (JSON_UNQUOTE(JSON_EXTRACT(document, '$.to'))) VIRTUAL,
    ADD COLUMN IF NOT EXISTS run_kind VARCHAR(16) AS (JSON_UNQUOTE(JSON_EXTRACT(document, '$.kind'))) VIRTUAL,
    ADD COLUMN IF NOT EXISTS run_compat_id VARCHAR(128) AS (JSON_UNQUOTE(JSON_EXTRACT(document, '$.scoring_compat_id'))) VIRTUAL",
    "CREATE INDEX IF NOT EXISTS scoring_run_baseline ON scoring_run (run_compat_id, run_from, run_to)",
];

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &'static str {
        "m20261207_000016_scoring_run_baseline"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for step in STEPS {
            db.execute_unprepared(step).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS scoring_run_baseline ON scoring_run")
            .await?;
        db.execute_unprepared(
            "ALTER TABLE scoring_run DROP COLUMN IF EXISTS run_compat_id, DROP COLUMN IF EXISTS run_kind, DROP COLUMN IF EXISTS run_to, DROP COLUMN IF EXISTS run_from",
        )
        .await?;
        Ok(())
    }
}
