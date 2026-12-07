use sea_orm_migration::prelude::*;

const STATEMENTS: &[&str] = &[
    "ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS hint VARCHAR(32) NOT NULL DEFAULT '' AFTER label",
    "ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS revoked_at DATETIME(3) NULL AFTER expires_at",
    "ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS revoked_by BINARY(16) NULL AFTER revoked_at",
    "ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS revoke_reason VARCHAR(32) NULL AFTER revoked_by",
    "ALTER TABLE api_tokens ADD INDEX IF NOT EXISTS idx_api_tokens_owner (insight_tenant_id, person_id, created_at, id)",
    "ALTER TABLE api_tokens ADD INDEX IF NOT EXISTS idx_api_tokens_expires (expires_at)",
    "ALTER TABLE api_tokens ADD INDEX IF NOT EXISTS idx_api_tokens_revoked (revoked_at)",
    "ALTER TABLE api_tokens DROP INDEX IF EXISTS idx_api_tokens_tenant_created",
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let connection = manager.get_connection();
        for statement in STATEMENTS {
            connection.execute_unprepared(statement).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Custom("we have only forward migrations".to_owned()))
    }
}
