"""A day's member activity arrives whole, or carries what shows it came back short.

`claude_team_member_activity` asks for one day sorted by `days_active`, and on a
one-day read every member ties on that sort, so a page walk is not exact. The
connector walks every page the vendor says exists, by `has_more` rather than by
page length, and stores the envelope's `total` beside it; the staging gate
compares the two.
"""

from __future__ import annotations

import json
import time

import pytest
from config import MEMBER_ACTIVITY_URL, ClaudeTeamConfigBuilder
from connector_tests import (
    HttpMocker,
    HttpRequest,
    HttpResponse,
    assert_records_conform,
    load_fixture,
    read_stream,
    read_streams,
)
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


def _params(page: int, day: str = _DAY) -> dict[str, str]:
    return {
        "sort": "days_active",
        "order": "desc",
        "page": str(page),
        "page_size": str(_PAGE_SIZE),
        "start_date": day,
        "end_date": day,
    }


def _refused(message: str) -> HttpResponse:
    body = {"type": "error", "error": {"type": "invalid_request_error", "message": message}}
    return HttpResponse(body=json.dumps(body), status_code=400)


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


def test_a_start_date_before_the_vendor_floor_asks_for_no_earlier_day(http_mocker: HttpMocker) -> None:
    """The endpoint holds nothing before 2026-01-01, so a start_date set for the Claude
    Code streams' older floor begins the member activity walk at 2026-01-01."""
    day = "2026-01-01"
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1, day)),
        _page([_member(1)], page=1, total=1, has_more=False),
    )
    config = ClaudeTeamConfigBuilder().with_start_date("2025-12-30").build()

    with freeze_time(f"{day}T23:50:00Z"):
        output = read_streams(_CONNECTOR, [_MEMBER_STREAM, _ORG_STREAM], config)

    assert not output.errors, f"the read failed: {output.errors}"
    assert {r.record.data["metric_date"] for r in output.records} == {day}


def test_a_day_the_vendor_refuses_as_before_its_floor_reads_as_empty(http_mocker: HttpMocker) -> None:
    """A floor the vendor moves later answers the days before it with a 400 naming the
    floor. Those days hold nothing, and the walk goes on to the days after them."""
    refused, served = "2026-03-01", "2026-03-02"
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1, refused)),
        _refused(f"Data is only available from {served} onwards."),
    )
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1, served)),
        _page([_member(1)], page=1, total=1, has_more=False),
    )
    config = ClaudeTeamConfigBuilder().with_start_date(refused).build()

    with freeze_time(f"{served}T23:50:00Z"):
        output = read_streams(_CONNECTOR, [_MEMBER_STREAM, _ORG_STREAM], config)

    assert not output.errors, f"the read failed: {output.errors}"
    assert {(r.record.stream, r.record.data["metric_date"]) for r in output.records} == {
        (_MEMBER_STREAM, served),
        (_ORG_STREAM, served),
    }


def test_any_other_400_still_fails_the_read(http_mocker: HttpMocker) -> None:
    """Only the floor refusal is an empty day; a 400 for anything else is a broken request."""
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)),
        _refused("page_size: Input should be less than or equal to 100"),
    )

    with freeze_time(_NOW):
        output = read_stream(_CONNECTOR, _MEMBER_STREAM, _config(), expecting_exception=True)

    assert output.errors, "a 400 that names no data floor must fail the read"
    assert output.records == []


@pytest.fixture
def no_backoff(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(time, "sleep", lambda *_: None)


@pytest.mark.parametrize(
    "body",
    [
        pytest.param("<html><body>Just a moment...</body></html>", id="an HTML page"),
        pytest.param(json.dumps({"total": 3, "page": 1, "has_more": False}), id="JSON without members"),
    ],
)
def test_a_200_without_a_member_list_fails_the_read(http_mocker: HttpMocker, no_backoff: None, body: str) -> None:
    """A 200 that is not the member list holds no records, and read as an empty day it
    would move the cursor past a day the vendor never served."""
    http_mocker.get(HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)), HttpResponse(body=body, status_code=200))

    with freeze_time(_NOW):
        output = read_streams(_CONNECTOR, [_MEMBER_STREAM, _ORG_STREAM], _config(), expecting_exception=True)

    failed = {e.trace.error.stream_descriptor.name for e in output.errors if e.trace.error.stream_descriptor}
    assert failed == {_MEMBER_STREAM, _ORG_STREAM}, f"both streams must fail: {output.errors}"
    assert output.records == []


@pytest.mark.parametrize("status", [429, 500])
def test_a_transient_error_is_retried_before_the_member_list_check(
    http_mocker: HttpMocker, no_backoff: None, status: int
) -> None:
    """A throttled or failed request carries no member list either; it is retried, not failed."""
    http_mocker.get(
        HttpRequest(MEMBER_ACTIVITY_URL, query_params=_params(1)),
        [HttpResponse(body="{}", status_code=status), _page([_member(1)], page=1, total=1, has_more=False)],
    )

    with freeze_time(_NOW):
        output = read_stream(_CONNECTOR, _MEMBER_STREAM, _config())

    assert not output.errors, f"the retry must succeed: {output.errors}"
    assert _uuids(output) == [_member(1)["account_uuid"]]
