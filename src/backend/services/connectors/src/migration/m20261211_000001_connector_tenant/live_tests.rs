use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use sea_orm_migration::{MigrationTrait, MigratorTrait, SchemaManager};
use uuid::Uuid;

use super::{Migration, claim_unowned};
use crate::migration::Migrator;

type R = Result<(), Box<dyn std::error::Error>>;

const MIGRATIONS_BEFORE_TENANT: u32 = 4;
const INSTALL: Uuid = Uuid::from_u128(0xa000_0000_0000_4000_8000_0000_0000_0001);
const OTHER: Uuid = Uuid::from_u128(0xb000_0000_0000_4000_8000_0000_0000_0002);

#[tokio::test]
#[ignore = "requires INTEGRATION_TESTS_MARIADB_URL with CREATE DATABASE rights"]
async fn an_upgrade_keeps_every_row_and_gives_it_the_install_tenant() -> R {
    let url = std::env::var("INTEGRATION_TESTS_MARIADB_URL")?;
    let (server, _) = url.rsplit_once('/').ok_or("database URL has no path")?;
    let scratch = format!(
        "connectors_upgrade_{}",
        &Uuid::new_v4().simple().to_string()[..8]
    );
    let admin = connect(&url).await?;
    admin
        .execute_unprepared(&format!("CREATE DATABASE {scratch}"))
        .await?;
    let db = connect(&format!("{server}/{scratch}")).await?;

    let result = upgrade(&db).await;
    db.close().await?;
    admin
        .execute_unprepared(&format!("DROP DATABASE {scratch}"))
        .await?;
    result
}

async fn upgrade(db: &DatabaseConnection) -> R {
    Migrator::up(db, Some(MIGRATIONS_BEFORE_TENANT)).await?;
    db.execute_unprepared(
        "INSERT INTO connector_schedules (connector, source_id, crons, revision, updated_by, updated_at)
         VALUES ('example', 'main', '[\"0 3 * * *\"]', 2, UNHEX(REPEAT('11', 16)), UTC_TIMESTAMP(3))",
    )
    .await?;
    db.execute_unprepared(
        "INSERT INTO connector_suspensions (connector, source_id, manual_paused) VALUES ('example', 'main', TRUE)",
    )
    .await?;

    Migrator::up(db, None).await?;
    claim_unowned(db, INSTALL).await?;
    Migration.up(&SchemaManager::new(db)).await?;
    claim_unowned(db, OTHER).await?;

    for table in ["connector_schedules", "connector_suspensions"] {
        assert_eq!(
            tenants(db, table).await?,
            [INSTALL],
            "{table} keeps its one row in the install tenant"
        );
        assert_eq!(
            columns(
                db,
                "KEY_COLUMN_USAGE",
                table,
                "AND CONSTRAINT_NAME = 'PRIMARY'"
            )
            .await?,
            ["insight_tenant_id", "connector", "source_id"],
            "{table} has the tenant in its primary key"
        );
    }
    assert_eq!(
        columns(db, "COLUMNS", "connector_schedule_requests_v3", "").await?,
        [
            "insight_tenant_id",
            "connector",
            "source_id",
            "revision",
            "crons",
            "resources"
        ]
    );
    assert_eq!(
        columns(db, "COLUMNS", "connector_schedule_requests_v1", "").await?,
        ["connector", "source_id", "revision", "crons"]
    );

    let untenanted = db
        .execute_unprepared(
            "INSERT INTO connector_suspensions (connector, source_id, manual_paused) VALUES ('example', 'second', TRUE)",
        )
        .await;
    assert!(
        untenanted.is_err(),
        "a row without a tenant must be refused"
    );
    Ok(())
}

async fn connect(url: &str) -> Result<DatabaseConnection, sea_orm::DbErr> {
    let mut options = ConnectOptions::new(url);
    options.max_connections(1).sqlx_logging(false);
    Database::connect(options).await
}

async fn tenants(db: &DatabaseConnection, table: &str) -> Result<Vec<Uuid>, sea_orm::DbErr> {
    db.query_all_raw(Statement::from_string(
        DbBackend::MySql,
        format!("SELECT insight_tenant_id FROM {table}"),
    ))
    .await?
    .iter()
    .map(|row| row.try_get("", "insight_tenant_id"))
    .collect()
}

async fn columns(
    db: &DatabaseConnection,
    view: &str,
    table: &str,
    filter: &str,
) -> Result<Vec<String>, sea_orm::DbErr> {
    db.query_all_raw(Statement::from_sql_and_values(
        DbBackend::MySql,
        format!(
            "SELECT COLUMN_NAME FROM information_schema.{view}
             WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? {filter} ORDER BY ORDINAL_POSITION"
        ),
        [table.into()],
    ))
    .await?
    .iter()
    .map(|row| row.try_get("", "COLUMN_NAME"))
    .collect()
}
