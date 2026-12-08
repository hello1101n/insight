{{ config(materialized='view', schema='silver', tags=['m365']) }}
{% set rsvp_source = adapter.get_relation(database=none, schema='bronze_m365', identifier='calendar_rsvp') %}

WITH pages AS (
    {% if rsvp_source %}
    SELECT
        insight_tenant_id, insight_source_id, toDate(day) AS day, mailbox, attempt,
        expected_mailboxes, collection_status, replies, robot_addresses, personal_addresses
    FROM {{ source('bronze_m365', 'calendar_rsvp') }} FINAL
    {% else %}
    SELECT
        '' AS insight_tenant_id, '' AS insight_source_id, today() AS day, '' AS mailbox,
        '' AS attempt, toUInt64(0) AS expected_mailboxes, '' AS collection_status,
        '[]' AS replies, '[]' AS robot_addresses, '[]' AS personal_addresses
    WHERE 0
    {% endif %}
),
attempts AS (
    SELECT
        insight_tenant_id, insight_source_id, day, mailbox, attempt,
        max(expected_mailboxes) AS configured,
        multiIf(
            countIf(collection_status = 'permission_skipped') > 0, 'permission_skipped',
            countIf(collection_status = 'incomplete') > 0, 'incomplete',
            countIf(collection_status = 'complete') = 1, 'complete',
            'incomplete'
        ) AS outcome
    FROM pages
    GROUP BY insight_tenant_id, insight_source_id, day, mailbox, attempt
),
latest AS (
    SELECT *
    FROM attempts
    WHERE (insight_tenant_id, insight_source_id, day, attempt) IN (
        SELECT insight_tenant_id, insight_source_id, day, max(attempt)
        FROM attempts
        GROUP BY insight_tenant_id, insight_source_id, day
    )
),
coverage AS (
    SELECT
        insight_tenant_id, insight_source_id, day,
        max(configured) AS expected_mailboxes,
        countIf(outcome = 'complete') AS checked_mailboxes,
        countIf(outcome = 'permission_skipped') AS denied_mailboxes,
        max(attempt) AS collected_at
    FROM latest
    GROUP BY insight_tenant_id, insight_source_id, day
),
last_success AS (
    SELECT insight_tenant_id, insight_source_id, day, maxIf(attempt, outcome = 'complete') AS last_success_at
    FROM attempts
    GROUP BY insight_tenant_id, insight_source_id, day
),
expanded AS (
    SELECT
        p.insight_tenant_id AS insight_tenant_id,
        p.insight_source_id AS insight_source_id,
        p.day AS day,
        p.mailbox AS mailbox,
        lowerUTF8(JSONExtractString(reply, 'from', 'emailAddress', 'address')) AS responder,
        lowerUTF8(JSONExtractString(reply, 'sender', 'emailAddress', 'address')) AS sender,
        JSONExtractString(reply, 'event', 'iCalUId') AS meeting,
        JSONExtractBool(reply, 'event', 'isOrganizer') AS is_organizer,
        JSONExtractString(reply, 'responseType') AS outcome,
        parseDateTime64BestEffortOrNull(JSONExtractString(reply, 'receivedDateTime'), 7, 'UTC') AS received_at,
        has(JSONExtract(ifNull(p.robot_addresses, '[]'), 'Array(String)'), responder) AS is_robot,
        has(JSONExtract(ifNull(p.personal_addresses, '[]'), 'Array(String)'), responder) AS is_personal,
        multiIf(
            responder = '' OR sender != responder OR (is_robot AND is_personal), 'Other',
            is_robot, 'Robot',
            is_personal, 'Personal mailbox',
            'Other'
        ) AS actor
    FROM pages AS p
    INNER JOIN latest AS l
        ON l.insight_tenant_id = p.insight_tenant_id AND l.insight_source_id = p.insight_source_id
        AND l.day = p.day AND l.mailbox = p.mailbox AND l.attempt = p.attempt
    ARRAY JOIN JSONExtractArrayRaw(ifNull(p.replies, '[]')) AS reply
    WHERE l.outcome = 'complete'
),
unlinked AS (
    SELECT insight_tenant_id, insight_source_id, day, count() AS unlinked_replies
    FROM expanded
    WHERE meeting = '' OR responder = '' OR NOT is_organizer OR received_at IS NULL
    GROUP BY insight_tenant_id, insight_source_id, day
),
ranked AS (
    SELECT
        *,
        dense_rank() OVER (
            PARTITION BY insight_tenant_id, insight_source_id, day, mailbox, meeting, responder
            ORDER BY received_at DESC
        ) AS reply_rank
    FROM expanded
    WHERE meeting != '' AND responder != '' AND is_organizer AND received_at IS NOT NULL
        AND outcome IN ('accepted', 'declined', 'tentativelyAccepted')
),
per_invitee AS (
    SELECT insight_tenant_id, insight_source_id, day, mailbox, meeting, responder,
        if(uniqExact(actor) = 1, any(actor), 'Other') AS reply_actor,
        any(outcome) AS reply_outcome, uniqExact(outcome) AS distinct_outcomes
    FROM ranked
    WHERE reply_rank = 1
    GROUP BY insight_tenant_id, insight_source_id, day, mailbox, meeting, responder
),
totals AS (
    SELECT insight_tenant_id, insight_source_id, day, reply_actor AS actor,
        countIf(reply_outcome = 'accepted' AND distinct_outcomes = 1) AS accepted,
        countIf(reply_outcome = 'declined' AND distinct_outcomes = 1) AS declined,
        countIf(reply_outcome = 'tentativelyAccepted' AND distinct_outcomes = 1) AS tentative,
        uniqExactIf(responder, distinct_outcomes = 1) AS unique_responders,
        countIf(distinct_outcomes > 1) AS conflicting_replies
    FROM per_invitee
    GROUP BY insight_tenant_id, insight_source_id, day, reply_actor
),
display_rows AS (
    SELECT *, arrayJoin(['Robot', 'Personal mailbox', 'Other']) AS actor
    FROM coverage
)
SELECT
    c.insight_tenant_id AS insight_tenant_id,
    c.insight_source_id AS insight_source_id,
    c.day AS day,
    c.actor AS actor,
    if(c.checked_mailboxes = 0, NULL, coalesce(t.accepted, 0)) AS accepted,
    if(c.checked_mailboxes = 0, NULL, coalesce(t.declined, 0)) AS declined,
    if(c.checked_mailboxes = 0, NULL, coalesce(t.tentative, 0)) AS tentative,
    accepted + declined + tentative AS replies,
    if(c.checked_mailboxes = 0, NULL, coalesce(t.unique_responders, 0)) AS unique_responders,
    c.expected_mailboxes AS expected_mailboxes,
    c.checked_mailboxes AS checked_mailboxes,
    c.denied_mailboxes AS denied_mailboxes,
    multiIf(
        c.checked_mailboxes = c.expected_mailboxes, 'Complete',
        c.denied_mailboxes = c.expected_mailboxes, 'No access',
        c.checked_mailboxes > 0, 'Partial coverage',
        'Incomplete'
    ) AS coverage_status,
    if(c.checked_mailboxes = 0, NULL, coalesce(u.unlinked_replies, 0)) AS unlinked_replies,
    if(c.checked_mailboxes = 0, NULL, coalesce(t.conflicting_replies, 0)) AS conflicting_replies,
    c.collected_at AS collected_at,
    nullIf(s.last_success_at, '') AS last_success_at
FROM display_rows AS c
LEFT JOIN totals AS t
    ON t.insight_tenant_id = c.insight_tenant_id AND t.insight_source_id = c.insight_source_id
    AND t.day = c.day AND t.actor = c.actor
LEFT JOIN unlinked AS u
    ON u.insight_tenant_id = c.insight_tenant_id AND u.insight_source_id = c.insight_source_id AND u.day = c.day
LEFT JOIN last_success AS s
    ON s.insight_tenant_id = c.insight_tenant_id AND s.insight_source_id = c.insight_source_id AND s.day = c.day
