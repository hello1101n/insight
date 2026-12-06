use sea_orm::DbErr;
use sea_orm_migration::prelude::*;

const STEPS: [&str; 2] = [
    "CREATE TABLE IF NOT EXISTS scoring_active_plan (
    id TINYINT UNSIGNED NOT NULL,
    plan_version BIGINT UNSIGNED NOT NULL,
    activated_at DATETIME(6) NOT NULL,
    activated_by CHAR(36) NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    "INSERT INTO scoring_active_plan (id, plan_version, activated_at, activated_by)
SELECT 1, version, created_at, created_by
FROM scoring_config_version
ORDER BY version DESC
LIMIT 1
ON DUPLICATE KEY UPDATE id = id",
];

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &'static str {
        "m20261206_000015_scoring_active_plan"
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

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Custom(
            "dropping the active scoring plan would forget which plan is in use".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::STEPS;

    #[test]
    fn the_pointer_is_created_again_and_keeps_an_existing_row() {
        assert!(STEPS[0].contains("CREATE TABLE IF NOT EXISTS scoring_active_plan"));
        assert!(STEPS[1].contains("ON DUPLICATE KEY UPDATE id = id"));
        assert!(STEPS[1].contains("ORDER BY version DESC"));
        assert!(STEPS[1].contains("LIMIT 1"));
    }
}
