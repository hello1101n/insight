"""A day's member activity arrives whole, or carries what shows it came back short.

`claude_team_member_activity` asks for one day sorted by `days_active`, and on a
one-day read every member ties on that sort, so a page walk is not exact. The
connector walks every page the vendor says exists, by `has_more` rather than by
page length, and stores the envelope's `total` beside it; the staging gate
compares the two.
"""

from __future__ import annotations

import json

from config import MEMBER_ACTIVITY_URL, ClaudeTeamConfigBuilder
from connector_tests import HttpMocker, HttpRequest, HttpResponse, assert_records_conform, load_fixture, read_stream
from freezegun import freeze_time

_CONNECTOR = "ai/claude-team"
_MEMBER_STREAM = "claude_team_member_activity"
_ORG_STREAM = "claude_team_member_activity_org"
_DAY = "2026-08-19"
_NOW = f"{_DAY}T11:30:00Z"
_PAGE_SIZE = 100


def _member(index: int) -> dict:
    return load_fixture(
        __file__,
        "member_activity_user.json",
        account_uuid=f"00000000-0000-4000-8000-{index:012d}",
        email=f"user{index}@example.com",
    )


def _page(members: list[dict], *, page: int, total: int, has_more: bool, truncated: bool = False) -> HttpResponse:
    body = load_fixture(
        __file__,
        "member_activity_page.json",
        members=members,
        page=page,
        total=total,
        has_more=has_more,
        truncated=truncated,
        data_as_of=_DAY,
    )
    return HttpResponse(body=json.dumps(body), status_code=200)


def _params(page: int) -> dict[str, str]:
    return {
        "sort": "days_active",
        "order": "desc",
        "page": str(page),
        "page_size": str(_PAGE_SIZE),
        "start_date": _DAY,
        "end_date": _DAY,
    }


def _config() -> dict:
    return ClaudeTeamConfigBuilder().with_start_date(_DAY).build()


def _uuids(output) -> list[str]:
    return [r.record.data["account_uuid"] for r in output.records]


def test_the_walk_follows_has_more_past_a_short_page(http_mocker: HttpMocker) -> None:
    """A page can come back shorter than the page size while more remain, so the
    walk stops on `has_more`, not on the first short page."""
    first = [_member(i) for i in range(1, 99)]
    second = [_member(i) for i in range(99, 106)]
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)), _page(first, page=1, total=105, has_more=True)
    )
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(2)), _page(second, page=2, total=105, has_more=False)
    )

    with freeze_time(_NOW):
        output = read_stream(_CONNECTOR, _MEMBER_STREAM, _config())

    assert not output.errors, f"the read failed: {output.errors}"
    assert sorted(_uuids(output)) == sorted(m["account_uuid"] for m in first + second)


def test_each_member_row_is_keyed_by_day_and_account(http_mocker: HttpMocker) -> None:
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)), _page([_member(1)], page=1, total=1, has_more=False)
    )

    with freeze_time(_NOW):
        output = read_stream(_CONNECTOR, _MEMBER_STREAM, _config())

    row = output.records[0].record.data
    assert row["metric_date"] == _DAY
    assert row["unique_key"].endswith(f"-{_DAY}-00000000-0000-4000-8000-000000000001"), row["unique_key"]


def test_bronze_keeps_every_field_the_source_returns(http_mocker: HttpMocker) -> None:
    """Strict conformance fails on a response field the stream schema does not
    declare, which would never become a Bronze column."""
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)), _page([_member(1)], page=1, total=1, has_more=False)
    )

    with freeze_time(_NOW):
        members = read_stream(_CONNECTOR, _MEMBER_STREAM, _config())
        envelopes = read_stream(_CONNECTOR, _ORG_STREAM, _config())

    assert members.records and envelopes.records
    assert_records_conform(members.records, _CONNECTOR, _MEMBER_STREAM)
    assert_records_conform(envelopes.records, _CONNECTOR, _ORG_STREAM)


def test_the_envelope_carries_the_day_s_total_per_read(http_mocker: HttpMocker) -> None:
    """The gate needs the read's own `total` and `truncated`, the member rows
    stored once rather than again inside the envelope, and the read in the key so
    a later read of the day does not replace this one's reference."""
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)),
        _page([_member(1), _member(2)], page=1, total=3, has_more=False, truncated=True),
    )

    with freeze_time(_NOW):
        output = read_stream(_CONNECTOR, _ORG_STREAM, _config())

    assert not output.errors, f"the read failed: {output.errors}"
    assert len(output.records) == 1
    envelope = output.records[0].record.data
    assert envelope["total"] == 3
    assert envelope["truncated"] is True
    assert envelope["metric_date"] == _DAY
    assert "members" not in envelope
    assert envelope["unique_key"].endswith(f"-{_DAY}-{_NOW}"), envelope["unique_key"]


def test_a_403_leaves_both_streams_empty_and_the_sync_green(http_mocker: HttpMocker) -> None:
    """A session that is not an organisation Owner or Admin gets 403; the streams
    yield nothing instead of failing the sync."""
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)),
        HttpResponse(body=json.dumps({"error": "forbidden"}), status_code=403),
    )

    with freeze_time(_NOW):
        members = read_stream(_CONNECTOR, _MEMBER_STREAM, _config())
        envelopes = read_stream(_CONNECTOR, _ORG_STREAM, _config())

    assert not members.errors and not envelopes.errors
    assert members.records == [] and envelopes.records == []
