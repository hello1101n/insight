"""Administrator role tools, then the published score.

    tools  list_roles, add_person_additional_role, set_person_main_role,
           create_role, update_role, delete_role, recalculate_scores
    GET    /v1/scoring   the additional role is marked, and a person with no
                         main role is not scored

The tools are the only administrator path for a person's roles. The test takes
the same OAuth token a person grants in the browser, then reads the score
through the gateway.
"""

from __future__ import annotations

import pytest
from insight_stand import Manifest, PersonaSession, v3_path

from .scoring_admin import IC_ROLE, MANAGER_ROLE, scoring_admin

pytestmark = pytest.mark.requires_seed("admin_operator", "dev_lead", "development_ic")

SCORING = v3_path("/v1/scoring")
RUNS = v3_path("/v1/scoring/runs")


def _person(body: dict, person_id: str) -> dict:
    matches = [row for row in body["people"] if row["person_id"] == person_id]
    assert matches, body["people"]
    return matches[0]


@pytest.mark.reliability
def test_an_additional_role_is_on_the_profile_and_no_main_role_is_not_scored(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
    stand_manifest: Manifest,
) -> None:
    admin = scoring_admin(admin_operator_session)
    roles = admin.call("list_roles")
    names = {role["name"] for role in roles["roles"]}
    assert {"IC", "Manager"} <= names, roles

    lead = stand_manifest.fixture("dev_lead").uuid
    admin.call("recalculate_scores")
    before = lead_session.client.get(SCORING)
    assert before.status_code == 200, before.text[:400]
    others = [row["person_id"] for row in before.json()["people"] if row["person_id"] != lead]
    assert others, before.text[:400]
    ic = others[0]
    admin.call("add_person_additional_role", {"person_id": lead, "role_id": MANAGER_ROLE})
    admin.call("set_person_main_role", {"person_id": ic, "role_id": None})
    published = admin.call("recalculate_scores")
    assert published.get("run_id") or published.get("scored") is not None, published

    listing = lead_session.client.get(SCORING)
    assert listing.status_code == 200, listing.text[:400]
    body = listing.json()
    assert _person(body, lead)["main_role"]["id"] == IC_ROLE

    role_page = lead_session.client.get(SCORING, params={"role": MANAGER_ROLE})
    assert role_page.status_code == 200, role_page.text[:400]
    marked = _person(role_page.json(), lead)
    assert marked["is_additional"] is True, marked

    detail = lead_session.client.get(SCORING, params={"person": lead})
    assert detail.status_code == 200, detail.text[:400]
    additional = detail.json()["additional_roles"]
    assert any(role["name"] == "Manager" for role in additional), additional

    cleared = lead_session.client.get(SCORING, params={"person": ic})
    assert cleared.status_code == 200, cleared.text[:400]
    assert cleared.json()["person"]["scored"] is False, cleared.text[:400]


@pytest.mark.reliability
def test_renaming_a_role_keeps_the_person_and_deleting_it_clears_the_main_role(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
    stand_manifest: Manifest,
) -> None:
    admin = scoring_admin(admin_operator_session)
    created = admin.call(
        "create_role", {"name": f"Example role {stand_manifest.fixture('dev_lead').uuid[:8]}"}
    )
    role_id = created["id"]
    admin.call("recalculate_scores")
    current = lead_session.client.get(SCORING)
    assert current.status_code == 200, current.text[:300]
    lead = stand_manifest.fixture("dev_lead").uuid
    others = [row["person_id"] for row in current.json()["people"] if row["person_id"] != lead]
    assert others, current.text[:300]
    ic = others[0]
    admin.call("set_person_main_role", {"person_id": ic, "role_id": role_id})
    new_name = f"Example renamed {stand_manifest.fixture('dev_lead').uuid[:8]}"
    renamed = admin.call("update_role", {"role_id": role_id, "name": new_name})
    assert renamed["name"] == new_name
    admin.call("recalculate_scores")

    before = lead_session.client.get(SCORING, params={"person": ic})
    assert before.status_code == 200, before.text[:300]
    assert before.json()["main_role"]["name"] == new_name, before.text[:300]

    admin.call("delete_role", {"role_id": role_id})
    admin.call("recalculate_scores")
    after = lead_session.client.get(SCORING, params={"person": ic})
    assert after.status_code == 200, after.text[:300]
    assert after.json()["person"]["scored"] is False, after.text[:300]
    assert after.json()["main_role"] is None
