"""The invoiced-seat price check skips invoice months before a seat population's first sync.

Bronze: three bound seat populations of one tenant, each with one invoice month in the
window. claude-team-late first synced in December and is invoiced for October.
claude-team-gap reported seats in October and December and is invoiced for November.
claude-team-never reported no seat and is invoiced for December. The window ends on
2026-12-15, so the fixture's fixed dates stay inside it.
"""

from __future__ import annotations

import pytest
from insight_datapath import clickhouse
from insight_datapath.dbt_runner import DbtRunner
from insight_datapath.instance import InstanceConfig
from insight_datapath.spec_runner import SpecRun

pytestmark = pytest.mark.fixture

SPEC = "ai_seat_price_check"

CHECK = "assert_ai_invoiced_seats_receive_a_price"
WINDOW_END = {"data_quality_as_of": "2026-12-15"}


def _findings(dbt_runner: DbtRunner, instance_cfg: InstanceConfig) -> list[tuple[str, str]]:
    clickhouse.execute(instance_cfg, f"DROP TABLE IF EXISTS dbt_test__audit.{CHECK}")
    dbt_runner.build(CHECK, dbt_vars=WINDOW_END)
    rows = clickhouse.query(
        instance_cfg,
        f"SELECT toString(period_month), finding FROM dbt_test__audit.{CHECK} ORDER BY period_month",
    )
    return [(row[0], row[1]) for row in rows]


def test_the_check_skips_only_months_before_a_populations_first_sync(
    spec: SpecRun, dbt_runner: DbtRunner, instance_cfg: InstanceConfig
) -> None:
    """October precedes claude-team-late's first sync. November is a gap after
    claude-team-gap's first sync, and claude-team-never never reported a seat."""
    assert _findings(dbt_runner, instance_cfg) == [
        ("2026-11-01", "no_tiered_seats"),
        ("2026-12-01", "no_tiered_seats"),
    ]


def test_a_sync_the_seat_rows_lost_still_dates_the_first_sync(
    spec: SpecRun, dbt_runner: DbtRunner, instance_cfg: InstanceConfig
) -> None:
    """A rebuild of staging drops October's seat rows, and the sync history keeps
    October's sync, so October is reported. The spec seeds the table empty, which
    puts it in the ledger that clears it after this module."""
    clickhouse.execute(
        instance_cfg,
        "INSERT INTO ingestion_history.sync_events"
        " (connector, tenant_id, source_id, event, status, job_updated_at) VALUES"
        f" ('claude-team', {clickhouse.literal(spec.tenant)}, 'claude-team-late',"
        " 'sync.completed', 'succeeded', '2026-10-10 00:00:00')",
    )

    assert _findings(dbt_runner, instance_cfg) == [
        ("2026-10-01", "no_tiered_seats"),
        ("2026-11-01", "no_tiered_seats"),
        ("2026-12-01", "no_tiered_seats"),
    ]
