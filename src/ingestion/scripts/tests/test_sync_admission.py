from __future__ import annotations

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from sync_admission import ADMISSION, Workflow, overlaps

CANDIDATE = "00000000-0000-4000-8000-000000000001"
EARLIER = "00000000-0000-4000-8000-000000000002"


def workflow(uid: str, created: str, finished: str | None = None, admission: str | None = None) -> Workflow:
    return Workflow.model_validate(
        {
            "metadata": {
                "uid": uid,
                "name": f"example-{uid[-1]}",
                "resourceVersion": "1",
                "creationTimestamp": created,
                "annotations": {ADMISSION: admission} if admission else {},
            },
            "status": {"finishedAt": finished},
        }
    )


@pytest.mark.parametrize(
    ("finished", "admission", "expected"),
    [
        (None, "admitted", True),
        ("2026-01-15T12:00:06Z", "admitted", True),
        ("2026-01-15T12:00:04Z", "admitted", True),
        ("2026-01-15T12:00:02Z", "admitted", False),
        (None, "coalesced", False),
        (None, None, False),
    ],
)
def test_a_previous_admitted_run_only_replaces_an_overlapping_sync(
    finished: str | None, admission: str | None, expected: bool
) -> None:
    candidate = workflow(CANDIDATE, "2026-01-15T12:00:04Z")
    earlier = workflow(EARLIER, "2026-01-15T12:00:00Z", finished, admission)
    assert overlaps(candidate, earlier) is expected
    assert not overlaps(candidate, candidate)
