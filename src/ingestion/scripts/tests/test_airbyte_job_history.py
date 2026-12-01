from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import airbyte_sync_trigger as trigger
from test_airbyte_launch import BASE, CONNECTION, Workflow


def history_page(*job_ids: int) -> bytes:
    return json.dumps(
        {
            "previous": "",
            "next": f"{BASE}/api/public/v1/jobs?jobType=sync&connectionId={CONNECTION}&limit=2&offset=2",
            "data": [
                {"jobId": job_id, "connectionId": str(CONNECTION), "jobType": "sync", "status": "succeeded"}
                for job_id in job_ids
            ],
        }
    ).encode()


@pytest.mark.parametrize(
    ("page", "expected_ids"),
    [
        pytest.param(history_page(), (), id="empty"),
        pytest.param(history_page(19), (19,), id="one-job"),
        pytest.param(history_page(20, 19), (20, 19), id="two-jobs"),
    ],
)
def test_history_returns_all_listed_job_ids_in_newest_first_order(
    monkeypatch: pytest.MonkeyPatch, page: bytes, expected_ids: tuple[int, ...]
) -> None:
    monkeypatch.setattr(trigger, "request", lambda *_: page)

    assert trigger.jobs(BASE, CONNECTION, "fixture") == expected_ids


def test_launch_uses_the_only_prior_job_as_its_previous_job(monkeypatch: pytest.MonkeyPatch) -> None:
    workflow = Workflow()

    def response(url: str, _token: str, body: bytes | None = None) -> bytes:
        if url.startswith(f"{BASE}/api/public/v1/jobs?"):
            return history_page(19)
        assert url == f"{BASE}/api/v1/connections/sync"
        assert body is not None and json.loads(body) == {"connectionId": str(CONNECTION)}
        return b'{"job":{"id":20}}'

    monkeypatch.setattr(trigger, "oauth_token", lambda: "fixture")
    monkeypatch.setattr(trigger, "request", response)
    result = trigger.launch(workflow, BASE, CONNECTION, 600, 1800)

    assert (result.previous_job, result.job_id) == (19, 20)
    assert workflow.value == result


def test_first_launch_recovers_its_job_when_the_sync_reply_is_lost(monkeypatch: pytest.MonkeyPatch) -> None:
    workflow = Workflow()
    history = iter((b'{"previous":"","next":"","data":[]}', history_page(19)))
    calls: list[str] = []

    def response(url: str, _token: str, body: bytes | None = None) -> bytes:
        if url.startswith(f"{BASE}/api/public/v1/jobs?"):
            calls.append("jobs")
            return next(history)
        assert url == f"{BASE}/api/v1/connections/sync"
        assert body is not None and json.loads(body) == {"connectionId": str(CONNECTION)}
        assert workflow.value is not None and workflow.value.outcome == "pending"
        calls.append("sync")
        raise TimeoutError

    monkeypatch.setattr(trigger, "oauth_token", lambda: "fixture")
    monkeypatch.setattr(trigger, "request", response)
    result = trigger.launch(workflow, BASE, CONNECTION, window=600, unreadable_window=0)

    assert (result.outcome, result.previous_job, result.job_id) == ("accepted", 0, 19)
    assert workflow.value == result
    assert calls == ["jobs", "sync", "jobs"]
