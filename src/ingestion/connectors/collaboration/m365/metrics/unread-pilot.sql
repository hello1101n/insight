CREATE TABLE IF NOT EXISTS silver.m365_unread_pilot_daily
(
    insight_tenant_id String,
    received_day Date,
    observed_at DateTime64(3, 'UTC'),
    observation_state Enum8('Preliminary' = 1, 'Seven-day checkpoint' = 2, 'Late' = 3),
    received UInt64,
    unread UInt64,
    CONSTRAINT unread_is_within_cohort CHECK unread <= received
)
ENGINE = ReplacingMergeTree(observed_at)
ORDER BY (insight_tenant_id, received_day);
