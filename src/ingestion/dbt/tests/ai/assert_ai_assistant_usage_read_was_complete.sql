{{ config(
    tags=['connector_quality', 'claude-team'],
    severity='warn',
    store_failures=true,
    meta={
        'title': 'every stored Claude Team chat and Cowork day came from a read that brought every active member',
        'domain': 'ai',
        'category': 'completeness',
        'tier': 'error',
        'remediation': 'A row here is a day whose newest read of claude_team_member_activity did not bring every member its own envelope counted as active, so claude_team__ai_assistant_usage held that read back and the day is served from an older read or not at all. Every member ties on the one-day sort the endpoint pages, so a member can fall between two pages while both requests succeed (#3172); the next scheduled sync re-reads the last three days and the row clears once a read comes back whole. verdict=short means fewer distinct members than total, which also happens when the vendor counts a member it no longer returns, such as one who left the organisation that day; such a day stays held back. verdict=truncated means the envelope said truncated. verdict=unreferenced means the read stored no envelope to judge it against. verdict=empty means the envelope counted members and the read stored none.'
    }
) }}

{#- Reads the reference the gate in claude_team__ai_assistant_usage reads and
    reports what it withheld. Candidates come from the envelopes AND the member
    reads, so a day whose envelope counted members while none arrived is still
    judged. -#}

WITH reference AS (

    SELECT
        coalesce(insight_tenant_id, '')                 AS insight_tenant_id,
        coalesce(insight_source_id, '')                 AS insight_source_id,
        toDate(metric_date)                             AS day,
        JSONExtractInt(_airbyte_meta, 'sync_id')        AS read_id,
        max(toInt64OrNull(toString(total)))             AS read_total,
        max(lower(ifNull(toString(truncated), '')) NOT IN ('false', '0')) AS read_truncated
    FROM {{ source('bronze_claude_team', 'claude_team_member_activity_org') }} FINAL
    WHERE metric_date IS NOT NULL
    GROUP BY insight_tenant_id, insight_source_id, day, read_id

),

member_reads AS (

    SELECT
        coalesce(insight_tenant_id, '')                 AS insight_tenant_id,
        coalesce(insight_source_id, '')                 AS insight_source_id,
        toDate(metric_date)                             AS day,
        JSONExtractInt(_airbyte_meta, 'sync_id')        AS read_id,
        uniqExactIf(lower(trim(email)),
                    email IS NOT NULL AND trim(email) != '') AS members,
        max(_airbyte_extracted_at)                      AS last_seen
    FROM {{ source('bronze_claude_team', 'claude_team_member_activity') }}
    WHERE metric_date IS NOT NULL
    GROUP BY insight_tenant_id, insight_source_id, day, read_id

),

newest_member_read AS (

    SELECT
        insight_tenant_id,
        insight_source_id,
        day,
        argMax(read_id, last_seen)                      AS read_id,
        argMax(members, last_seen)                      AS members,
        toUInt8(1)                                      AS had_rows
    FROM member_reads
    GROUP BY insight_tenant_id, insight_source_id, day

),

newest_reference_read AS (

    SELECT
        insight_tenant_id,
        insight_source_id,
        day,
        max(read_id)                                    AS read_id
    FROM reference
    GROUP BY insight_tenant_id, insight_source_id, day

),

candidates AS (

    SELECT insight_tenant_id, insight_source_id, day FROM reference
    UNION DISTINCT
    SELECT insight_tenant_id, insight_source_id, day FROM member_reads

),

judged AS (

    SELECT
        c.insight_tenant_id                             AS insight_tenant_id,
        c.insight_source_id                             AS insight_source_id,
        c.day                                           AS day,
        if(coalesce(m.had_rows, 0) = 1, m.read_id, nr.read_id) AS read_id,
        coalesce(m.members, 0)                          AS members,
        coalesce(m.had_rows, 0)                         AS had_rows
    FROM candidates AS c
    LEFT JOIN newest_member_read AS m
           ON m.insight_tenant_id = c.insight_tenant_id
          AND m.insight_source_id = c.insight_source_id
          AND m.day = c.day
    LEFT JOIN newest_reference_read AS nr
           ON nr.insight_tenant_id = c.insight_tenant_id
          AND nr.insight_source_id = c.insight_source_id
          AND nr.day = c.day

)

SELECT
    j.insight_tenant_id                                 AS insight_tenant_id,
    j.insight_source_id                                 AS insight_source_id,
    j.day                                               AS day,
    j.read_id                                           AS read_id,
    j.members                                           AS members_the_read_returned,
    r.read_total                                        AS members_the_vendor_counted,
    multiIf(r.read_total IS NULL, 'unreferenced',
            j.had_rows = 0, 'empty',
            r.read_truncated = 1, 'truncated',
            'short')                                    AS verdict
FROM judged AS j
LEFT JOIN reference AS r
       ON r.insight_tenant_id = j.insight_tenant_id
      AND r.insight_source_id = j.insight_source_id
      AND r.day = j.day
      AND r.read_id = j.read_id
WHERE r.read_total IS NULL
   OR j.members != r.read_total
   OR r.read_truncated = 1
