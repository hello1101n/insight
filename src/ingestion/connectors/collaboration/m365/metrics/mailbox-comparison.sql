CREATE TABLE IF NOT EXISTS silver.m365_mailbox_daily
(
    insight_tenant_id String,
    day Date,
    mailbox String,
    observed_at DateTime64(3, 'UTC'),
    received UInt64,
    marked_read UInt64,
    sent UInt64,
    CONSTRAINT marked_read_is_within_cohort CHECK marked_read <= received
)
ENGINE = ReplacingMergeTree(observed_at)
ORDER BY (insight_tenant_id, day, mailbox);

CREATE TABLE IF NOT EXISTS silver.m365_automated_marks_pilot
(
    insight_tenant_id String,
    day Date,
    mailbox String,
    mechanism Enum8('Graph update' = 1, 'Inbox rule' = 2),
    observed_at DateTime64(3, 'UTC'),
    marked_read UInt64
)
ENGINE = ReplacingMergeTree(observed_at)
ORDER BY (insight_tenant_id, day, mailbox, mechanism);

ALTER TABLE silver.m365_mailbox_daily
    ADD COLUMN IF NOT EXISTS robot_received Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS robot_marked_read Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS invitations_received Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS invitations_sent Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS responses_received Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS responses_sent Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS cancellations_received Nullable(UInt64),
    ADD COLUMN IF NOT EXISTS cancellations_sent Nullable(UInt64);

CREATE TABLE IF NOT EXISTS silver.m365_controlled_opens_pilot
(
    insight_tenant_id String,
    day Date,
    mailbox String,
    observed_at DateTime64(3, 'UTC'),
    manual_opens UInt64,
    unique_opened UInt64,
    CONSTRAINT unique_opens_are_within_test CHECK unique_opened <= manual_opens
)
ENGINE = ReplacingMergeTree(observed_at)
ORDER BY (insight_tenant_id, day, mailbox);

CREATE TABLE IF NOT EXISTS silver.m365_rsvp_pilot
(
    insight_tenant_id String,
    day Date,
    actor Enum8('Robot' = 1, 'Manual Outlook' = 2),
    observed_at DateTime64(3, 'UTC'),
    accepted UInt64,
    declined UInt64,
    tentative UInt64,
    unique_responders UInt64,
    CONSTRAINT responders_are_within_replies CHECK unique_responders <= accepted + declined + tentative
)
ENGINE = ReplacingMergeTree(observed_at)
ORDER BY (insight_tenant_id, day, actor);

CREATE OR REPLACE VIEW silver.m365_rsvp_pilot_current AS
SELECT
    insight_tenant_id, day, actor, accepted, declined, tentative, unique_responders,
    accepted + declined + tentative AS replies
FROM silver.m365_rsvp_pilot FINAL;

CREATE TABLE IF NOT EXISTS silver.m365_outlook_views_daily
(
    insight_tenant_id String,
    day Date,
    mailbox String,
    exported_at DateTime64(3, 'UTC'),
    unique_opened UInt64
)
ENGINE = ReplacingMergeTree(exported_at)
ORDER BY (insight_tenant_id, day, mailbox);

CREATE TABLE IF NOT EXISTS silver.m365_outlook_signals_daily
(
    insight_tenant_id String,
    day Date,
    mailbox String,
    exported_at DateTime64(3, 'UTC'),
    view_events UInt64,
    flag_events UInt64
)
ENGINE = ReplacingMergeTree(exported_at)
ORDER BY (insight_tenant_id, day, mailbox);

CREATE OR REPLACE VIEW silver.m365_mailbox_comparison AS
WITH exchange AS
(
    SELECT
        insight_tenant_id,
        date AS day,
        lowerUTF8(assumeNotNull(email)) AS mailbox,
        argMax(tuple(received_count, sent_count, read_count), tuple(collected_at, _version, insight_source_id)) AS counters
    FROM silver.class_collab_email_activity FINAL
    WHERE data_source = 'insight_m365' AND email IS NOT NULL AND date IS NOT NULL
    GROUP BY insight_tenant_id, day, mailbox
)
SELECT
    graph.insight_tenant_id AS insight_tenant_id,
    graph.day AS day,
    graph.mailbox AS mailbox,
    graph.observed_at AS observed_at,
    graph.received AS mailbox_received,
    toInt64(exchange.counters.1) AS exchange_received,
    toInt64(graph.received) - exchange_received AS received_delta,
    graph.sent AS sent_items,
    toInt64(exchange.counters.2) AS exchange_sent,
    toInt64(graph.sent) - exchange_sent AS sent_delta,
    graph.marked_read AS marked_read,
    toInt64(exchange.counters.3) AS read_events,
    if(ifNull(signals.mailbox, '') = '', NULL, signals.view_events) AS view_events,
    if(ifNull(signals.mailbox, '') = '', NULL, signals.flag_events) AS flag_events,
    multiIf(view_events = 0, 0, views.unique_opened > 0, views.unique_opened, NULL) AS unique_opened,
    graph.robot_received AS robot_received,
    graph.robot_marked_read AS robot_marked_read,
    toInt64(graph.robot_received) - toInt64(graph.robot_marked_read) AS robot_unread,
    graph.invitations_received AS invitations_received,
    graph.invitations_sent AS invitations_sent,
    graph.responses_received AS responses_received,
    graph.responses_sent AS responses_sent,
    graph.cancellations_received AS cancellations_received,
    graph.cancellations_sent AS cancellations_sent,
    invitations_received + invitations_sent + responses_received + responses_sent
        + cancellations_received + cancellations_sent AS calendar_mail_items
FROM silver.m365_mailbox_daily AS graph FINAL
LEFT JOIN exchange ON exchange.insight_tenant_id = graph.insight_tenant_id
    AND exchange.day = graph.day AND exchange.mailbox = graph.mailbox
LEFT JOIN silver.m365_outlook_views_daily AS views FINAL
    ON views.insight_tenant_id = graph.insight_tenant_id
    AND views.day = graph.day AND views.mailbox = graph.mailbox
LEFT JOIN silver.m365_outlook_signals_daily AS signals FINAL
    ON signals.insight_tenant_id = graph.insight_tenant_id
    AND signals.day = graph.day AND signals.mailbox = graph.mailbox;
