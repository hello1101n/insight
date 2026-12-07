use serde::Deserialize;

use super::{Error, Instance};

const CONFIGURED_INSTANCE_SQL: &str = "SELECT connector \
    FROM ingestion_history.sync_events \
    CROSS JOIN (SELECT tick_id AS completed_tick \
        FROM ingestion_history.sync_events WHERE event = 'sweep.completed' \
        ORDER BY ts DESC LIMIT 1) AS latest_completed_pass \
    WHERE event = 'connector.configured' AND tick_id = completed_tick \
        AND connector = ? AND source_id = ?";

#[derive(Debug, Deserialize, clickhouse::Row)]
struct ConfiguredInstanceRecord {
    connector: String,
}

pub(super) async fn require(
    ch: &insight_clickhouse::Client,
    instance: &Instance,
) -> Result<(), Error> {
    find(ch, instance, None).await
}

pub(super) async fn require_for_tenant(
    ch: &insight_clickhouse::Client,
    instance: &Instance,
    tenant: &str,
) -> Result<(), Error> {
    find(ch, instance, Some(tenant)).await
}

async fn find(
    ch: &insight_clickhouse::Client,
    instance: &Instance,
    tenant: Option<&str>,
) -> Result<(), Error> {
    let tenant_predicate = tenant.map_or("", |_| "AND tenant_id = ?");
    let sql = format!("{CONFIGURED_INSTANCE_SQL} {tenant_predicate} ORDER BY ts DESC LIMIT 1");
    let mut query = ch
        .system_query(&sql)
        .bind(instance.connector.as_str())
        .bind(instance.source_id.as_str());
    if let Some(tenant) = tenant {
        query = query.bind(tenant);
    }
    let record = query
        .fetch_optional::<ConfiguredInstanceRecord>()
        .await?
        .ok_or_else(|| Error::NotFound {
            connector: instance.connector.as_str().to_owned(),
            source_id: instance.source_id.as_str().to_owned(),
        })?;
    drop(record.connector);
    Ok(())
}
