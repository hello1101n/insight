{{ config(materialized='table', schema='staging', tags=['youtrack', 'staging', 'silver:class_task_links'], engine=insight_engine('ReplacingMergeTree', '_version'), order_by=['unique_key'], settings={'allow_nullable_key': 1}) }}

WITH observations AS (
    SELECT insight_tenant_id, insight_source_id, issue_id, id_readable, observed_at,
        arrayFlatten(arrayMap(l -> arrayMap(t -> (
            concat(JSONExtractString(l, 'linkType', 'id'), ':', JSONExtractString(l, 'direction')),
            JSONExtractString(t, 'id'), JSONExtractString(t, 'idReadable')),
            JSONExtractArrayRaw(l, 'issues')), JSONExtractArrayRaw(payload, 'links'))) AS links
    FROM {{ ref('youtrack__issue_observations') }} FINAL
    -- WORKAROUND: YouTrack fills trimmedIssues as a preview beside the full `issues`; only a longer preview means a trimmed set.
    WHERE JSONHas(payload, 'links') AND NOT arrayExists(
        l -> length(JSONExtractArrayRaw(l, 'trimmedIssues')) > length(JSONExtractArrayRaw(l, 'issues')),
        JSONExtractArrayRaw(payload, 'links'))
), timelines AS (
    SELECT insight_tenant_id, insight_source_id, issue_id,
        argMax(id_readable, observed_at) AS id_readable,
        max(observed_at) AS collected_at,
        arraySort(x -> x.1, groupArray((observed_at, links))) AS versions
    FROM observations
    GROUP BY insight_tenant_id, insight_source_id, issue_id
), numbered AS (
    SELECT insight_tenant_id, insight_source_id, issue_id, id_readable, collected_at, n,
        version.1 AS observed_at, version.2 AS links, next_observed_at
    FROM timelines
    ARRAY JOIN versions AS version, arrayEnumerate(versions) AS n,
        arrayPushBack(arrayPopFront(arrayMap(x -> toNullable(x.1), versions)), NULL) AS next_observed_at
), presence AS (
    SELECT insight_tenant_id, insight_source_id, issue_id, id_readable, collected_at, n, observed_at, next_observed_at,
        (entry.1, entry.2) AS link,
        argMax(entry.3, position) AS readable,
        max(position) AS last_position
    FROM numbered
    ARRAY JOIN links AS entry, arrayEnumerate(links) AS position
    GROUP BY insight_tenant_id, insight_source_id, issue_id, id_readable, collected_at, n, observed_at, next_observed_at, link
), islands AS (
    SELECT *,
        n - row_number() OVER link_order AS island,
        argMax(readable, (n, last_position)) OVER link_all AS target_readable
    FROM presence
    WINDOW link_order AS (PARTITION BY insight_tenant_id, insight_source_id, issue_id, link ORDER BY n),
        link_all AS (PARTITION BY insight_tenant_id, insight_source_id, issue_id, link)
), spans AS (
    SELECT insight_tenant_id, insight_source_id, issue_id, link,
        any(id_readable) AS id_readable,
        any(collected_at) AS collected_at,
        any(target_readable) AS target_readable,
        min(observed_at) AS valid_from,
        argMax(tuple(next_observed_at), n).1 AS valid_to
    FROM islands
    GROUP BY insight_tenant_id, insight_source_id, issue_id, link, island
)
SELECT assumeNotNull(concat(ifNull(insight_tenant_id, ''), '-', insight_source_id, '-youtrack-', issue_id, '-', link.1, '-',
                            link.2, '-', toString(valid_from))) AS unique_key,
    ifNull(insight_tenant_id, '') AS insight_tenant_id, insight_source_id, 'youtrack' AS data_source, id_readable,
    link.1 AS link_type, CAST('issue' AS Enum8('issue' = 1, 'pull_request' = 2)) AS target_type,
    target_readable,
    CAST(splitByChar('-', id_readable)[1] != splitByChar('-', target_readable)[1] AS Bool) AS is_cross_repository,
    valid_from, toUInt8(0) AS valid_from_known,
    valid_to,
    CAST(NULL AS Nullable(String)) AS added_by, CAST(NULL AS Nullable(String)) AS removed_by,
    CAST('observation' AS Enum8('event' = 1, 'observation' = 2)) AS evidence,
    CAST(NULL AS Nullable(String)) AS origin_event_id,
    collected_at, toUInt64(toUnixTimestamp64Milli(now64(3))) AS _version,
    CAST(issue_id AS Nullable(String)) AS issue_id,
    CAST(link.2 AS Nullable(String)) AS target_id
FROM spans
