"""`/api/v3/v1/scoring` — one published score for each role.

    GET  /v1/scoring          200 after a run · 404 before one · 403 for a hidden person
    GET  /v1/scoring/config   200 for a signed-in caller
    PUT  /v1/scoring/config   403 for a caller who is not an administrator
    POST /v1/scoring/runs     200 for an administrator · 400 when the body names a window · 403 otherwise
    GET  /v1/scoring/records  200 for a visible person · 403 for a person in another tenant
    tool recalculate_scores   a run id for an administrator · no token for a member

The run has no caller-chosen window. The records page reads the same window the
score used. A caller who cannot see the person gets no rows. The next run uses
the formula saved last.
"""

from __future__ import annotations

import copy

import pytest
from insight_stand import ApiClient, Manifest, PersonaSession, v3_path

from .scoring_admin import call_with_session, mcp_consent, scoring_admin

pytestmark = pytest.mark.requires_seed("admin_operator", "dev_lead", "other_tenant_lead")

SCORING = v3_path("/v1/scoring")
CONFIG = v3_path("/v1/scoring/config")
RUNS = v3_path("/v1/scoring/runs")
RECORDS = v3_path("/v1/scoring/records")


def _slow(session: PersonaSession) -> ApiClient:
    """A scoring run reads every built-in metric. The default client stops too soon."""
    return ApiClient(
        base_url=session.client.base_url,
        session=session.client.session,
        timeout_s=180.0,
    )


def _scored_person(body: dict) -> dict:
    scored = [
        person
        for person in body["people"]
        if person.get("scored") and (person.get("main_role") or {}).get("name") == "IC"
    ]
    assert scored, body["people"]
    return scored[0]


def _publish(admin: PersonaSession) -> None:
    response = _slow(admin).post(RUNS, json_body={})
    assert response.status_code == 200, f"status={response.status_code} {response.text[:400]}"


def _run_id(session: PersonaSession) -> str:
    listing = session.client.get(SCORING)
    assert listing.status_code == 200, f"status={listing.status_code} {listing.text[:400]}"
    return listing.json()["run_id"]


def _ic_page(session: PersonaSession) -> dict:
    listing = session.client.get(SCORING)
    assert listing.status_code == 200, f"status={listing.status_code} {listing.text[:400]}"
    ic = next(role["id"] for role in listing.json()["roles"] if role["name"] == "IC")

    role_page = session.client.get(SCORING, params={"role": ic})
    assert role_page.status_code == 200, f"status={role_page.status_code} {role_page.text[:400]}"
    return role_page.json()


def _scores(page: dict) -> dict[str, int]:
    return {row["person_id"]: row["score"] for row in page["people"] if row["scored"]}


@pytest.mark.security
def test_a_member_cannot_publish_a_run_or_save_a_formula(lead_session: PersonaSession) -> None:
    refused = lead_session.client.post(RUNS, json_body={})
    assert refused.status_code == 403, f"status={refused.status_code} {refused.text[:300]}"
    # An empty object never reaches the administrator check. The saved formula
    # does, and a caller who is not an administrator is refused.
    current = lead_session.client.get(CONFIG)
    assert current.status_code == 200, f"status={current.status_code} {current.text[:300]}"
    saved = lead_session.client.put(CONFIG, json_body=current.json()["config"])
    assert saved.status_code == 403, f"status={saved.status_code} {saved.text[:300]}"


@pytest.mark.reliability
def test_an_administrator_saves_the_current_formula(admin_operator_session: PersonaSession) -> None:
    current = admin_operator_session.client.get(CONFIG)
    assert current.status_code == 200, f"status={current.status_code} {current.text[:300]}"
    saved = admin_operator_session.client.put(CONFIG, json_body=current.json()["config"])
    assert saved.status_code == 200, f"status={saved.status_code} {saved.text[:300]}"
    assert "version" in saved.json()


@pytest.mark.reliability
def test_an_administrator_recalculates_over_mcp_and_the_list_reads_that_run(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
) -> None:
    admin = scoring_admin(admin_operator_session)

    published = admin.call("recalculate_scores")

    assert published["run_id"], published
    listing = lead_session.client.get(SCORING)
    assert listing.status_code == 200, f"status={listing.status_code} {listing.text[:400]}"
    body = listing.json()
    assert body["run_id"] == published["run_id"], body
    assert (body["from"], body["to"]) == (published["from"], published["to"]), body


@pytest.mark.security
def test_a_member_cannot_recalculate_over_mcp(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
    member_session: PersonaSession,
) -> None:
    _publish(admin_operator_session)
    before = _run_id(lead_session)

    consent = mcp_consent(member_session)
    called = call_with_session(member_session, "recalculate_scores")

    assert consent.status_code == 302, f"status={consent.status_code} {consent.text[:300]}"
    assert "error=access_denied" in consent.headers["location"], consent.headers["location"]
    assert called.status_code == 401, f"status={called.status_code} {called.text[:300]}"
    assert _run_id(lead_session) == before


@pytest.mark.reliability
def test_the_next_score_uses_a_saved_formula_change(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
) -> None:
    operator = _slow(admin_operator_session)
    current = operator.get(CONFIG)
    assert current.status_code == 200, f"status={current.status_code} {current.text[:300]}"
    original = current.json()["config"]
    changed = copy.deepcopy(original)
    weights = (80, 10, 10)
    for pillar, weight in zip(changed["pillars"], weights, strict=True):
        pillar["weight"] = weight

    _publish(admin_operator_session)
    before = _ic_page(lead_session)
    try:
        saved = operator.put(CONFIG, json_body=changed)
        assert saved.status_code == 200, f"status={saved.status_code} {saved.text[:300]}"
        _publish(admin_operator_session)
        after = _ic_page(lead_session)
    finally:
        restored = operator.put(CONFIG, json_body=original)
        assert restored.status_code == 200, f"status={restored.status_code} {restored.text[:300]}"
        _publish(admin_operator_session)

    heads = {pillar["id"]: pillar["weight"] for pillar in after["pillars"]}
    assert tuple(heads.values()) == weights, after["pillars"]

    scored = [row for row in after["people"] if row["scored"]]
    assert scored, after["people"]
    for person in scored:
        expected = sum(pillar["level"] * heads[pillar["id"]] for pillar in person["pillars"]) / 100
        assert abs(person["score"] - expected) <= 1, person

    assert _scores(after).keys() == _scores(before).keys()
    assert _scores(after) != _scores(before), _scores(after)


@pytest.mark.reliability
def test_a_run_refuses_a_window(admin_operator_session: PersonaSession) -> None:
    response = admin_operator_session.client.post(
        RUNS,
        json_body={"from": "2026-06-06", "to": "2026-07-06"},
    )
    assert response.status_code == 400, f"status={response.status_code} {response.text[:300]}"


@pytest.mark.reliability
def test_a_published_run_lists_roles_and_pages_records(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
) -> None:
    _publish(admin_operator_session)

    config = lead_session.client.get(CONFIG)
    assert config.status_code == 200, f"status={config.status_code} {config.text[:300]}"
    assert "config" in config.json()

    listing = lead_session.client.get(SCORING)
    assert listing.status_code == 200, f"status={listing.status_code} {listing.text[:400]}"
    body = listing.json()
    names = [role["name"] for role in body["roles"]]
    assert "IC" in names, body["roles"]
    assert "Manager" in names, body["roles"]
    assert body["pillars"] == []
    assert body["people"], "the published run has nobody the caller can see"

    person = _scored_person(body)
    detail = lead_session.client.get(SCORING, params={"person": person["person_id"]})
    assert detail.status_code == 200, f"status={detail.status_code} {detail.text[:400]}"
    viewed = detail.json()
    assert viewed["main_role"]["name"] == "IC"
    metric = viewed["person"]["pillars"][0]["metrics"][0]["metric_id"]

    records = lead_session.client.get(
        RECORDS,
        params={"person": person["person_id"], "metric": metric, "limit": "5"},
    )
    assert records.status_code == 200, f"status={records.status_code} {records.text[:400]}"
    page = records.json()
    assert isinstance(page["count"], int)
    assert isinstance(page["records"], list)
    for row in page["records"]:
        assert set(row) == {"ref", "title", "date"}


@pytest.mark.security
def test_another_tenant_cannot_read_the_records(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
    other_tenant_session: PersonaSession,
    stand_manifest: Manifest,
) -> None:
    _publish(admin_operator_session)
    listing = lead_session.client.get(SCORING)
    assert listing.status_code == 200, f"status={listing.status_code} {listing.text[:300]}"
    person = _scored_person(listing.json())["person_id"]
    detail = lead_session.client.get(SCORING, params={"person": person})
    metric = detail.json()["person"]["pillars"][0]["metrics"][0]["metric_id"]

    hidden = other_tenant_session.client.get(
        RECORDS,
        params={"person": person, "metric": metric},
    )
    assert hidden.status_code == 403, f"status={hidden.status_code} {hidden.text[:300]}"
    assert stand_manifest.fixture("other_tenant_lead").uuid != person
