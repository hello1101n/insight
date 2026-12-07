from __future__ import annotations

import pytest
from insight_stand import PersonaSession, connectors_path

from ..operations import SOME_CONNECTOR, SOME_SOURCE_ID
from ..schemas import ProblemDocument

START = connectors_path(f"/v1/connectors/{SOME_CONNECTOR}/{SOME_SOURCE_ID}/syncs")


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
def test_start_requires_an_idempotency_key(admin_operator_session: PersonaSession) -> None:
    response = admin_operator_session.client.request("POST", START)
    assert response.status_code == 400, response.text
    assert response.parse(ProblemDocument).status == 400


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
def test_cancellation_requires_a_run_uuid(admin_operator_session: PersonaSession) -> None:
    response = admin_operator_session.client.request(
        "POST",
        f"{START}/not-a-run-id/cancel",
        json_body={"execution_started_at": "2026-01-15T12:00:00Z"},
    )
    assert response.status_code == 400, response.text
    assert response.parse(ProblemDocument).status == 400
