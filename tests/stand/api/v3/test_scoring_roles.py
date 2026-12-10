"""Administrator role tools, then the published score.

    tools  list_roles, list_person_roles, add_person_additional_role,
           set_person_main_role, clear_person_main_role, create_role,
           update_role, delete_role, recalculate_scores
    GET    /v1/scoring   the additional role is marked, and a person with no
                         main role is not scored

The tools are the only administrator path for a person's roles. The test takes
the same OAuth token a person grants in the browser, then reads the score
through the gateway. Each test puts back the role rows it changes and the roles
it creates, then publishes a run.
"""

from __future__ import annotations

import uuid
from contextlib import ExitStack

import pytest
from insight_stand import Manifest, PersonaSession, v3_path

from .scoring_admin import ScoringAdmin, scoring_admin

pytestmark = pytest.mark.requires_seed("admin_operator", "dev_lead", "development_ic")

SCORING = v3_path("/v1/scoring")


def _person(body: dict, person_id: str) -> dict:
    matches = [row for row in body["people"] if row["person_id"] == person_id]
    assert matches, body["people"]
    return matches[0]


def _read(session: PersonaSession, params: dict[str, str] | None = None) -> dict:
    response = session.client.get(SCORING, params=params)
    assert response.status_code == 200, response.text[:400]
    return response.json()


@pytest.fixture(scope="module")
def admin(admin_operator_session: PersonaSession) -> ScoringAdmin:
    return scoring_admin(admin_operator_session)


def _restored(admin: ScoringAdmin) -> ExitStack:
    restore = ExitStack()
    restore.callback(admin.call, "recalculate_scores")
    return restore


@pytest.mark.reliability
def test_an_additional_role_is_on_the_profile_and_no_main_role_is_not_scored(
    admin: ScoringAdmin,
    lead_session: PersonaSession,
    stand_manifest: Manifest,
) -> None:
    manager = admin.role_id("Manager")
    lead = stand_manifest.fixture("dev_lead").uuid
    cleared = stand_manifest.fixture("development_ic").uuid

    with _restored(admin) as restore:
        restore.callback(admin.drop_additional_role, lead, manager)
        admin.call("add_person_additional_role", {"person_id": lead, "role_id": manager})
        restore.callback(admin.send_back_to_rule, cleared)
        admin.call("set_person_main_role", {"person_id": cleared, "role_id": None})
        published = admin.call("recalculate_scores")
        assert published["run_id"], published

        listing = _read(lead_session)
        assert _person(listing, lead)["main_role"]["id"] == admin.role_id("IC")

        marked = _person(_read(lead_session, {"role": manager}), lead)
        assert marked["is_additional"] is True, marked

        additional = _read(lead_session, {"person": lead})["additional_roles"]
        assert any(role["id"] == manager for role in additional), additional

        profile = _read(lead_session, {"person": cleared})
        assert profile["person"]["scored"] is False, profile


@pytest.mark.reliability
def test_renaming_a_role_keeps_the_person_and_deleting_it_clears_the_main_role(
    admin: ScoringAdmin,
    lead_session: PersonaSession,
    stand_manifest: Manifest,
) -> None:
    person = stand_manifest.fixture("development_ic").uuid
    suffix = uuid.uuid4().hex[:8]

    with _restored(admin) as restore:
        restore.callback(admin.send_back_to_rule, person)
        role_id = admin.call("create_role", {"name": f"Example role {suffix}"})["id"]
        restore.callback(admin.delete_role_if_present, role_id)
        admin.call("set_person_main_role", {"person_id": person, "role_id": role_id})
        new_name = f"Example renamed {suffix}"
        renamed = admin.call("update_role", {"role_id": role_id, "name": new_name})
        assert renamed["name"] == new_name
        admin.call("recalculate_scores")

        before = _read(lead_session, {"person": person})
        assert before["main_role"]["name"] == new_name, before

        admin.call("delete_role", {"role_id": role_id})
        admin.call("recalculate_scores")
        after = _read(lead_session, {"person": person})
        assert after["person"]["scored"] is False, after
        assert after["main_role"] is None, after
