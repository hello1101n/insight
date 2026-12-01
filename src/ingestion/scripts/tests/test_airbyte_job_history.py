from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import airbyte_sync_trigger as trigger
from test_airbyte_launch import BASE, CONNECTION, Workflow


@pytest.fixture
def one_job_page() -> bytes:
    job = trigger.ListedJob(jobId=19, connectionId=CONNECTION, jobType="sync")
    return json.dumps(
        {
            "previous": "",
            "next": f"{BASE}/api/public/v1/jobs?jobType=sync&connectionId={CONNECTION}&limit=2&offset=2",
            "data": [job.model_dump(mode="json", by_alias=True) | {"status": "succeeded"}],
        }
    ).encode()


def test_history_reads_one_job_with_a_next_link(monkeypatch: pytest.MonkeyPatch, one_job_page: bytes) -> None:
    monkeypatch.setattr(trigger, "request", lambda *_: one_job_page)

    assert trigger.jobs(BASE, CONNECTION, "fixture") == (19,)


def test_launch_uses_the_only_job_with_a_next_link_as_the_previous_job(
    monkeypatch: pytest.MonkeyPatch, one_job_page: bytes
) -> None:
    workflow = Workflow()

    def response(url: str, _token: str, body: bytes | None = None) -> bytes:
        if url.startswith(f"{BASE}/api/public/v1/jobs?"):
            return one_job_page
        assert url == f"{BASE}/api/v1/connections/sync"
        assert body is not None and json.loads(body) == {"connectionId": str(CONNECTION)}
        return b'{"job":{"id":20}}'

    monkeypatch.setattr(trigger, "oauth_token", lambda: "fixture")
    monkeypatch.setattr(trigger, "request", response)
    result = trigger.launch(workflow, BASE, CONNECTION, 600, 1800)

    assert (result.previous_job, result.job_id) == (19, 20)
    assert workflow.value == result
