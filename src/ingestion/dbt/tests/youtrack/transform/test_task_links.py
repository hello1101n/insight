"""`youtrack__task_links` holds memory per issue in proportion to its input, not to its square.

Over all issues the link history stays in memory once, so the model must also let
ClickHouse spill it to disk. The observations are written straight into the staging
relation the model reads, so one test can give an issue more snapshots and links
than the rig builds by hand.
"""

from __future__ import annotations

from dataclasses import dataclass

from conftest import DBT, SOURCE, TENANT, Warehouse
from dbt.cli.main import dbtRunner

MODEL = "youtrack__task_links"
ISSUES = 4
SNAPSHOTS_PER_ISSUE = 150
LINKS_PER_SNAPSHOT = 150
PADDING_BYTES = 200_000
MEMORY_LIMIT_BYTES = 120_000_000
SPILL_SETTINGS = ("max_bytes_before_external_group_by", "max_bytes_before_external_sort")


@dataclass(frozen=True)
class CompiledModel:
    sql: str
    query_settings: dict[str, object]


def compiled_model(case: Warehouse) -> CompiledModel:
    result = dbtRunner().invoke(
        ["compile", "--project-dir", str(DBT), "--profiles-dir", str(case.profile), "--quiet", "--select", MODEL]
    )
    assert result.success, result.exception
    node = result.result.results[0].node
    return CompiledModel(node.compiled_code, node.config.get("query_settings") or {})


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


def test_one_issue_with_many_snapshots_and_links_fits_a_small_memory_limit(case: Warehouse) -> None:
    case.issue([])
    case.build()
    write_snapshots(case)

    rows = case.client.query(
        f"SELECT count(), countIf(valid_to IS NULL) FROM ({compiled_model(case).sql})",
        settings={"max_memory_usage": MEMORY_LIMIT_BYTES},
    ).result_rows

    spans = ISSUES * LINKS_PER_SNAPSHOT
    assert rows == [(spans, spans)], (
        f"should build {spans} open spans from {ISSUES} issues of {SNAPSHOTS_PER_ISSUE} snapshots "
        f"within {MEMORY_LIMIT_BYTES} bytes: {rows}"
    )


def test_the_link_history_of_all_issues_can_spill_to_disk(case: Warehouse) -> None:
    settings = compiled_model(case).query_settings

    missing = [name for name in SPILL_SETTINGS if name not in settings]

    assert not missing, f"should let ClickHouse spill the link history to disk, but query_settings has no {missing}"
