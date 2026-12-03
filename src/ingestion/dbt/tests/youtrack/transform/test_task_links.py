"""`youtrack__task_links` holds memory in proportion to its input, not to its square.

The observations are written straight into the staging relation the model reads,
so one test can give an issue more snapshots and links than the rig builds by hand.
"""

from __future__ import annotations

from conftest import DBT, SOURCE, TENANT, Warehouse
from dbt.cli.main import dbtRunner

MODEL = "youtrack__task_links"
ISSUES = 4
SNAPSHOTS_PER_ISSUE = 150
LINKS_PER_SNAPSHOT = 150
PADDING_BYTES = 200_000
MEMORY_LIMIT_BYTES = 120_000_000


def compiled_model(case: Warehouse) -> str:
    result = dbtRunner().invoke(
        ["compile", "--project-dir", str(DBT), "--profiles-dir", str(case.profile), "--quiet", "--select", MODEL]
    )
    assert result.success, result.exception
    return result.result.results[0].node.compiled_code


def write_snapshots(case: Warehouse) -> None:
    targets = (
        f'arrayStringConcat(arrayMap(t -> concat(\'{{"id":"target-\', toString(t), \'","idReadable":"EX-\', '
        f"toString(t), '\"}}'), range({LINKS_PER_SNAPSHOT})), ',')"
    )
    payload = (
        f'concat(\'{{"pad":"\', repeat(\'x\', {PADDING_BYTES}), \'","links":[{{"linkType":{{"id":"depends"}},'
        f'"direction":"OUTWARD","issues":[\', {targets}, \']}}]}}\')'
    )
    observed = f"toDateTime64('2026-01-01 00:00:00', 3) + toIntervalHour(number % {SNAPSHOTS_PER_ISSUE})"
    issue = f"concat('issue-', toString(intDiv(number, {SNAPSHOTS_PER_ISSUE})))"
    case.client.command("TRUNCATE TABLE staging.youtrack__issue_observations")
    case.client.command(
        "INSERT INTO staging.youtrack__issue_observations "
        "(unique_key, insight_tenant_id, insight_source_id, issue_id, id_readable, observed_at, payload, _version) "
        f"SELECT concat({issue}, '-', toString(number)), '{TENANT}', '{SOURCE}', {issue}, "
        f"concat('EX-', toString(intDiv(number, {SNAPSHOTS_PER_ISSUE}))), {observed}, {payload}, "
        f"toUInt64(toUnixTimestamp64Milli({observed})) "
        f"FROM numbers({ISSUES * SNAPSHOTS_PER_ISSUE})"
    )


def test_many_snapshots_of_a_heavily_linked_issue_fit_a_small_memory_limit(case: Warehouse) -> None:
    case.issue([])
    case.build()
    write_snapshots(case)

    rows = case.client.query(
        f"SELECT count(), countIf(valid_to IS NULL) FROM ({compiled_model(case)})",
        settings={"max_memory_usage": MEMORY_LIMIT_BYTES},
    ).result_rows

    spans = ISSUES * LINKS_PER_SNAPSHOT
    assert rows == [(spans, spans)], (
        f"should build {spans} open spans from {ISSUES * SNAPSHOTS_PER_ISSUE} snapshots "
        f"within {MEMORY_LIMIT_BYTES} bytes: {rows}"
    )
