"""AI assistant messages: a Claude Team read that did not bring every member active that
day never becomes that day's state, and the connector checks report what was held back.

Bronze: per-member daily rows, plus one envelope per read carrying the members the vendor
counted as active and whether it truncated the answer. Silver admits a read's rows only
when its distinct members equal its own envelope's count and the envelope is not
truncated. Gold sums what silver admitted, so a rejected day serves nothing.
"""

from __future__ import annotations

from typing import Any

import pytest
from insight_datapath import clickhouse
from insight_datapath.dbt_runner import DbtRunner
from insight_datapath.instance import InstanceConfig
from insight_datapath.metric_expect import MetricResponse, approx, one
from insight_datapath.spec_runner import SpecRun

pytestmark = pytest.mark.fixture

SPEC = "ai_assistant_claude_team_incomplete_read"

ALICE = "alice@example.com"
BOB = "bob@example.com"

READ_CHECK = "assert_ai_assistant_usage_read_was_complete"
SILENCE_CHECK = "assert_ai_assistant_usage_stream_not_silent"

ALICE_DAYS = [
    ("2026-11-15", 1.0, "a read returning everyone its envelope counted is admitted"),
    ("2026-11-16", 0.0, "a read short of its own count is rejected whole"),
    ("2026-11-17", 0.0, "a read with no envelope is rejected"),
    ("2026-11-18", 0.0, "a read whose envelope says truncated is rejected"),
    ("2026-11-19", 0.0, "the short read of a twice-read day is rejected"),
    ("2026-11-21", 0.0, "a day whose envelope counted members but stored none serves nothing"),
]

BOB_DAYS = [
    ("2026-11-15", 1.0, "a read returning everyone its envelope counted is admitted"),
    ("2026-11-19", 16.0, "the sound read of a twice-read day is judged on its own envelope"),
]


def _messages_by_day(spec: SpecRun, email: str) -> MetricResponse:
    r = spec.call(
        {
            "url": "/v1/metric-results",
            "method": "POST",
            "body": {
                "entity": {"type": "person", "ids": [email]},
                "period": {"from": "2026-11-01", "to": "2026-11-30"},
                "metrics": [
                    {
                        "metric_key": "ai.assistant_messages",
                        "views": [{"view": "period"}, {"view": "timeseries", "bucket": "day"}],
                    }
                ],
            },
        }
    )
    assert r.status == 200
    return r


def _served_on(points: list[dict[str, Any]], day: str) -> float:
    return sum(float(p["value"] or 0) for p in points if p["bucket_start"] == day)


def test_only_complete_untruncated_reads_reach_the_window(spec: SpecRun) -> None:
    """alice's chat window is 1; with the gate removed it would be 47."""
    r = _messages_by_day(spec, ALICE)
    r.row("ai.assistant_messages", "period", entity_id=ALICE).equals(value=1)

    points = one(r.series("ai.assistant_messages"), entity_id=ALICE)["points"]
    for day, expected, rule in ALICE_DAYS:
        assert _served_on(points, day) == approx(expected), f"{rule}: {day} should serve {expected}"


def test_each_read_of_a_day_is_judged_against_its_own_envelope(spec: SpecRun) -> None:
    """Nov 19 was read twice; read 19 matched its count and read 20 did not. bob's sound
    Cowork read stands, so his window is 1 + 16."""
    r = _messages_by_day(spec, BOB)
    r.row("ai.assistant_messages", "period", entity_id=BOB).equals(value=17)

    points = one(r.series("ai.assistant_messages"), entity_id=BOB)["points"]
    for day, expected, rule in BOB_DAYS:
        assert _served_on(points, day) == approx(expected), f"{rule}: {day} should serve {expected}"


def test_the_read_check_reports_every_day_the_gate_held_back(
    spec: SpecRun, dbt_runner: DbtRunner, instance_cfg: InstanceConfig
) -> None:
    """Nov 15 is whole and goes unreported; every other day names why it was held back."""
    dbt_runner.build(READ_CHECK)

    rows = clickhouse.query(
        instance_cfg,
        f"SELECT toString(day), read_id, members_the_read_returned, members_the_vendor_counted, verdict"
        f" FROM dbt_test__audit.{READ_CHECK} ORDER BY day",
    )

    assert [tuple(row) for row in rows] == [
        ("2026-11-16", 16, 1, 2, "short"),
        ("2026-11-17", 17, 1, None, "unreferenced"),
        ("2026-11-18", 18, 1, 1, "truncated"),
        ("2026-11-19", 20, 1, 2, "short"),
        ("2026-11-21", 22, 0, 2, "empty"),
    ]


def test_the_silence_check_reports_only_the_instance_without_member_activity(
    spec: SpecRun, dbt_runner: DbtRunner, instance_cfg: InstanceConfig
) -> None:
    """claude-team-silent lands Claude Code reads and no member activity read; claude-team-test
    read member activity two days before its newest Claude Code read."""
    dbt_runner.build(SILENCE_CHECK)

    rows = clickhouse.query(
        instance_cfg, f"SELECT insight_source_id FROM dbt_test__audit.{SILENCE_CHECK}"
    )

    assert [row[0] for row in rows] == ["claude-team-silent"]
