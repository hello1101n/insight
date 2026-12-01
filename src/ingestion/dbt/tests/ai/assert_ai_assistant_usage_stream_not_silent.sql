{{ config(
    tags=['connector_quality', 'claude-team'],
    severity='warn',
    store_failures=true,
    meta={
        'title': 'A Claude Team instance that lands Claude Code reads also lands member activity reads',
        'domain': 'ai',
        'category': 'coverage',
        'tier': 'error',
        'remediation': 'A row here is a connector instance that stored no claude_team_member_activity_org read in the seven days up to its newest claude_team_code_metrics_org read. Every Claude Code user is an active member, so a healthy instance lands both. The known cause is authorisation: /api/organizations/{org}/analytics/activity/users answers 403 when the session the proxy holds is not an organisation Owner or Admin, and the connector maps 403 to action: IGNORE, so the sync stays green while the stream yields nothing and chat and Cowork usage stops reaching the dashboards. Install a session key of an Owner or Admin on the proxy, then re-sync.'
    }
) }}

{#- A 403 leaves no read and no envelope, so the completeness check never sees
    it. The stream is judged against its sibling on the same proxy, measured
    from that sibling's newest read rather than from today, so an instance whose
    syncs stopped altogether is left to source freshness. -#}

WITH envelope_reads AS (

    SELECT
        coalesce(insight_tenant_id, '')                 AS insight_tenant_id,
        coalesce(insight_source_id, '')                 AS insight_source_id,
        CAST(_airbyte_extracted_at AS Nullable(DateTime64(3))) AS code_metrics_read,
        CAST(NULL AS Nullable(DateTime64(3)))           AS member_activity_read
    FROM {{ source('bronze_claude_team', 'claude_team_code_metrics_org') }}

    UNION ALL

    SELECT
        coalesce(insight_tenant_id, '')                 AS insight_tenant_id,
        coalesce(insight_source_id, '')                 AS insight_source_id,
        CAST(NULL AS Nullable(DateTime64(3)))           AS code_metrics_read,
        CAST(_airbyte_extracted_at AS Nullable(DateTime64(3))) AS member_activity_read
    FROM {{ source('bronze_claude_team', 'claude_team_member_activity_org') }}

)

SELECT
    insight_tenant_id,
    insight_source_id,
    max(code_metrics_read)                              AS newest_code_metrics_read,
    max(member_activity_read)                           AS newest_member_activity_read
FROM envelope_reads
GROUP BY insight_tenant_id, insight_source_id
HAVING newest_code_metrics_read IS NOT NULL
   AND (newest_member_activity_read IS NULL
        OR newest_member_activity_read < newest_code_metrics_read - INTERVAL 7 DAY)
