"""Each per-member stream and its envelope stream must leave the same cursor.

The staging completeness gate admits a day's member rows only when the same read
stored the day's envelope with its headcount. The two streams keep separate
cursors and each re-reads its own lookback window from them, so a day the member
stream still re-reads while the envelope stream has moved past it is re-read
without its envelope, and the gate then holds that day back for good.
"""

from __future__ import annotations

import json
from collections.abc import Callable
from dataclasses import dataclass

import pytest
from config import MEMBER_ACTIVITY_URL, METRICS_URL, ORG_ID, ClaudeTeamConfigBuilder
from connector_tests import HttpMocker, HttpRequest, HttpResponse, load_fixture, read_streams
from freezegun import freeze_time

_CONNECTOR = "ai/claude-team"
_WORKED_DAY = "2026-08-18"
_EMPTY_DAY = "2026-08-19"
_JUST_AFTER_MIDNIGHT = f"{_EMPTY_DAY}T00:05:00Z"
_PEOPLE = ["a@example.com", "b@example.com"]


def _code_metrics_envelope(day: str, emails: list[str]) -> HttpResponse:
    body = load_fixture(__file__, "code_metrics_page.json")
    body["organization_id"] = ORG_ID
    body["start_date"] = day
    body["end_date"] = day
    body["total_users"] = len(emails)
    body["users"] = [load_fixture(__file__, "code_metrics_user.json", email=e, total_lines_accepted=10) for e in emails]
    body["pagination"] = {"limit": 200, "offset": 0, "total": len(emails), "has_next": False}
    return HttpResponse(body=json.dumps(body), status_code=200)


def _mock_code_metrics_day(http_mocker: HttpMocker, day: str, emails: list[str]) -> None:
    base = {
        "organization_uuid": ORG_ID,
        "customer_type": "claude_ai",
        "subscription_type": "team",
        "start_date": day,
        "end_date": day,
    }
    users = base | {"sort_by": "total_lines_accepted", "sort_order": "desc", "limit": "200"}
    http_mocker.get(HttpRequest(METRICS_URL, query_params=users), _code_metrics_envelope(day, emails))
    http_mocker.get(HttpRequest(METRICS_URL, query_params=base | {"limit": "1"}), _code_metrics_envelope(day, emails))


def _mock_member_activity_day(http_mocker: HttpMocker, day: str, emails: list[str]) -> None:
    members = [
        load_fixture(__file__, "member_activity_user.json", account_uuid=f"00000000-0000-4000-8000-{i:012d}", email=e)
        for i, e in enumerate(emails, start=1)
    ]
    body = load_fixture(__file__, "member_activity_page.json", members=members, total=len(emails), data_as_of=day)
    params = {
        "sort": "days_active",
        "order": "desc",
        "page": "1",
        "page_size": "100",
        "start_date": day,
        "end_date": day,
    }
    # Both streams send this one request, so the mock answers it as often as asked.
    http_mocker.get(HttpRequest(MEMBER_ACTIVITY_URL, query_params=params), HttpResponse(body=json.dumps(body)))


@dataclass(frozen=True)
class _Pair:
    member: str
    envelope: str
    mock_day: Callable[[HttpMocker, str, list[str]], None]


_PAIRS = [
    _Pair("claude_team_code_metrics", "claude_team_code_metrics_org", _mock_code_metrics_day),
    _Pair("claude_team_member_activity", "claude_team_member_activity_org", _mock_member_activity_day),
]


def _final_cursor(output, stream: str) -> dict:
    states = [
        m.state.stream.stream_state for m in output.state_messages if m.state.stream.stream_descriptor.name == stream
    ]
    assert states, f"{stream} emitted no state"
    return states[-1].__dict__


def _read_across_midnight(http_mocker: HttpMocker, pair: _Pair):
    pair.mock_day(http_mocker, _WORKED_DAY, _PEOPLE)
    pair.mock_day(http_mocker, _EMPTY_DAY, [])
    config = ClaudeTeamConfigBuilder().with_start_date(_WORKED_DAY).build()

    with freeze_time(_JUST_AFTER_MIDNIGHT):
        return read_streams(_CONNECTOR, [pair.member, pair.envelope], config)


@pytest.mark.parametrize("pair", _PAIRS, ids=[p.member for p in _PAIRS])
def test_a_day_with_no_people_moves_neither_cursor_ahead_of_the_other(http_mocker: HttpMocker, pair: _Pair) -> None:
    """A read that crosses midnight asks for the new, still-empty day. The vendor
    answers it with an envelope and no members, and both streams must leave the
    same cursor behind, or the next read re-reads members for a day it no longer
    re-reads the envelope for."""
    output = _read_across_midnight(http_mocker, pair)

    assert not output.errors, f"the read failed: {output.errors}"
    assert _final_cursor(output, pair.member) == _final_cursor(output, pair.envelope)


@pytest.mark.parametrize("pair", _PAIRS, ids=[p.member for p in _PAIRS])
def test_an_empty_day_stores_no_envelope(http_mocker: HttpMocker, pair: _Pair) -> None:
    """An envelope for a day with nobody on it has no member rows to vouch for, and
    storing it is what advances the envelope cursor past the member cursor."""
    output = _read_across_midnight(http_mocker, pair)

    envelope_days = [r.record.data["metric_date"] for r in output.records if r.record.stream == pair.envelope]
    assert not output.errors, f"the read failed: {output.errors}"
    assert envelope_days == [_WORKED_DAY]
