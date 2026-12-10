use chrono::{Duration, Utc};
use toolkit_security::SecurityContext;
use uuid::Uuid;

use super::{Grain, Series, Window, read_points};

type R = Result<(), Box<dyn std::error::Error>>;

const URL_VAR: &str = "INTEGRATION_TESTS_CLICKHOUSE_URL";

const TENANT: Uuid = Uuid::from_u128(0x0004_4a01);
const OTHER_TENANT: Uuid = Uuid::from_u128(0x0004_4a02);

const MODEL: &str = include_str!("../../../../../../ingestion/gold/bronze_insert_events.sql");

/// The model's two SELECTs: over bronze, and the empty stub for a cluster with none.
fn model_branches() -> Result<(&'static str, &'static str), Box<dyn std::error::Error>> {
    let (_, branches) = MODEL
        .split_once("{% if bronze_tables > 0 %}")
        .ok_or("the model has no bronze branch")?;
    let (bronze, rest) = branches
        .split_once("{% else %}")
        .ok_or("the model has no stub branch")?;
    let (stub, _) = rest
        .split_once("{% endif %}")
        .ok_or("the model has no endif")?;
    Ok((bronze, stub))
}

fn view_ddl() -> Result<String, Box<dyn std::error::Error>> {
    let (bronze, _) = model_branches()?;
    Ok(format!(
        "CREATE OR REPLACE VIEW insight.bronze_insert_events AS {bronze}"
    ))
}

fn client_or_skip() -> Option<insight_clickhouse::Client> {
    let url = std::env::var(URL_VAR).unwrap_or_default();
    if url.is_empty() {
        eprintln!("skipping: {URL_VAR} not set");
        return None;
    }
    let mut config = insight_clickhouse::Config::new(url, "default");
    if let (Ok(user), Ok(password)) = (
        std::env::var("INTEGRATION_TESTS_CLICKHOUSE_USER"),
        std::env::var("INTEGRATION_TESTS_CLICKHOUSE_PASSWORD"),
    ) && !user.is_empty()
    {
        config = config.with_auth(user, password);
    }
    Some(insight_clickhouse::Client::new(config))
}

fn ctx(tenant: Uuid) -> Result<SecurityContext, Box<dyn std::error::Error>> {
    Ok(SecurityContext::builder()
        .subject_id(Uuid::from_u128(1))
        .subject_tenant_id(tenant)
        .build()?)
}

async fn run(ch: &insight_clickhouse::Client, sql: &str) -> Result<(), insight_clickhouse::Error> {
    ch.system_query(sql).execute().await?;
    Ok(())
}

async fn rows_seen(
    ch: &insight_clickhouse::Client,
    tenant: Uuid,
    scope: Option<&str>,
    window: &Window,
) -> Result<u64, Box<dyn std::error::Error>> {
    let from = Window::bound(window.from);
    let to = Window::bound(window.to);
    let points = read_points(
        ch,
        &ctx(tenant)?,
        Grain::FifteenMinutes,
        Series::Total,
        scope,
        &from,
        &to,
    )
    .await?;
    Ok(points.iter().map(|point| point.rows).sum())
}

#[test]
fn both_branches_of_the_view_model_project_the_tenant_column() -> R {
    let (bronze, stub) = model_branches()?;
    for (branch, sql) in [("bronze", bronze), ("stub", stub)] {
        assert!(
            sql.contains("AS insight_tenant_id"),
            "the {branch} branch should project insight_tenant_id"
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires INTEGRATION_TESTS_CLICKHOUSE_URL"]
async fn the_intensity_read_counts_only_the_callers_tenant() -> R {
    let Some(ch) = client_or_skip() else {
        return Ok(());
    };
    let database = format!("bronze_scopetest_{}", Uuid::new_v4().simple());
    let now = Utc::now();
    let window = Window {
        from: now - Duration::hours(1),
        to: now + Duration::minutes(1),
    };

    run(&ch, &format!("CREATE DATABASE {database}")).await?;
    let outcome = async {
        run(
            &ch,
            &format!(
                "CREATE TABLE {database}.events \
                 (insight_tenant_id Nullable(String), _airbyte_extracted_at DateTime64(3)) \
                 ENGINE = MergeTree ORDER BY tuple()"
            ),
        )
        .await?;
        run(&ch, "CREATE DATABASE IF NOT EXISTS insight").await?;
        run(&ch, &view_ddl()?).await?;
        run(
            &ch,
            &format!(
                "INSERT INTO {database}.events VALUES \
                 ('{TENANT}', now64(3)), (upper('{TENANT}'), now64(3)), \
                 ('{OTHER_TENANT}', now64(3)), ('{OTHER_TENANT}', now64(3)), \
                 ('{OTHER_TENANT}', now64(3)), (NULL, now64(3))"
            ),
        )
        .await?;

        let cases: [(Uuid, Option<&str>, u64); 3] = [
            (TENANT, Some(database.as_str()), 2),
            (OTHER_TENANT, Some(database.as_str()), 3),
            (TENANT, None, 2),
        ];
        for (tenant, scope, expected) in cases {
            let seen = rows_seen(&ch, tenant, scope, &window).await?;
            if seen != expected {
                return Err(format!(
                    "should count only the {expected} rows of {tenant} (scope {scope:?}), \
                     counted {seen}"
                )
                .into());
            }
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    }
    .await;

    run(&ch, &format!("DROP DATABASE IF EXISTS {database}")).await?;
    outcome
}
