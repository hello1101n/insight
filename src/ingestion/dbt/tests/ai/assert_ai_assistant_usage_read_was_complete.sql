{{ config(
    tags=['connector_quality', 'claude-team'],
    severity='warn',
    store_failures=true,
    meta={
        'title': 'every Claude Team chat and Cowork day is served from a whole page walk that brought every member the vendor returns',
        'domain': 'ai',
        'category': 'completeness',
        'tier': 'error',
        'remediation': 'A row here is a Claude Team chat and Cowork day that is withheld or served short, judged by its newest admitted read, or by its newest read when none was admitted. verdict=shortfall: the day is served, but its newest admitted read serves fewer members than the vendor counted, because the vendor counts accounts it does not return (most likely members who have left) or a returned member has no email; nothing in the page walk can fix it. Every other verdict means no read of the day was admitted, so it serves nothing, and names what the newest read showed. unreferenced: member rows and no envelope, a read the envelope stream did not repeat. incomplete: the envelope pages do not run 1..n ending on has_more false, so a page failed or was refused part way through the walk. moving: the pages reported different totals, so the list changed during the walk. truncated: a page said truncated. unidentified: a member row had no account_uuid, so a repeated member cannot be told apart. mismatched: the distinct members stored differ from the members the pages returned, so the unstable one-day sort repeated one member and skipped another (#3172), or the two streams walked different lists. The next scheduled sync re-reads the last three days and the row clears once a read is admitted; a day outside that window needs a re-sync from a start_date before it.'
    }
) }}

{#- Judges reads exactly as the gate in claude_team__ai_assistant_usage does, so a
    day is reported withheld only when no read of it was admitted. -#}

WITH reads AS (

    {{ claude_team_member_activity_reads() }}

),

newest_read AS (

    SELECT
        insight_tenant_id,
        insight_source_id,
        day,
        max(read_id)                                    AS read_id
    FROM reads
    GROUP BY insight_tenant_id, insight_source_id, day

),

newest_admitted_read AS (

    SELECT
        insight_tenant_id,
        insight_source_id,
        day,
        max(read_id)                                    AS read_id,
        toUInt8(1)                                      AS admitted
    FROM reads
    WHERE verdict = 'admitted'
    GROUP BY insight_tenant_id, insight_source_id, day

),

judged AS (

    SELECT
        n.insight_tenant_id                             AS insight_tenant_id,
        n.insight_source_id                             AS insight_source_id,
        n.day                                           AS day,
        if(coalesce(a.admitted, 0) = 1, a.read_id, n.read_id) AS read_id
    FROM newest_read AS n
    LEFT JOIN newest_admitted_read AS a
           ON a.insight_tenant_id = n.insight_tenant_id
          AND a.insight_source_id = n.insight_source_id
          AND a.day = n.day

)

SELECT
    r.insight_tenant_id                                 AS insight_tenant_id,
    r.insight_source_id                                 AS insight_source_id,
    r.day                                               AS day,
    r.read_id                                           AS read_id,
    r.members_the_pages_returned                        AS members_the_pages_returned,
    r.members_the_read_stored                           AS members_the_read_stored,
    r.members_served                                    AS members_served,
    r.members_the_vendor_counted                        AS members_the_vendor_counted,
    if(r.verdict = 'admitted', 'shortfall', r.verdict)  AS verdict
FROM judged AS j
INNER JOIN reads AS r
        ON r.insight_tenant_id = j.insight_tenant_id
       AND r.insight_source_id = j.insight_source_id
       AND r.day = j.day
       AND r.read_id = j.read_id
WHERE r.verdict != 'admitted'
   OR r.members_the_vendor_counted > r.members_served
