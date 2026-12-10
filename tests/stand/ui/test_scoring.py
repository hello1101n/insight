"""The work-profile page paints the published score.

Why this is a browser test and not an HTTP test: the chip bar, the sentence
"Main role · name", and the records drawer are drawn by the app after it reads
the scoring document. An HTTP client can receive that document and still miss
a page that never paints them. An anonymous GET of
`/people/{id}/team/score` answers 200, `text/html`, and 6907 bytes. That body
is the app shell. It does not contain "Main role" or "Work profiles".

The seeded rule gives every person the main role IC. The additional-role page
and the "Not scored" row need an assignment this HTTP API does not offer. The
view tests cover those two screens. This journey covers the list, the main-role
profile, the role in the URL, and the records drawer.
"""

from __future__ import annotations

import re
from collections.abc import Callable

import pytest
from insight_stand import ApiClient, PersonaSession, v3_path
from playwright.sync_api import Page, expect

from .pages.portal_shell import PortalShell

pytestmark = [
    pytest.mark.reliability,
    pytest.mark.requires_seed("admin_operator", "dev_lead"),
]

RUNS = v3_path("/v1/scoring/runs")


def _publish(admin: PersonaSession) -> None:
    client = ApiClient(
        base_url=admin.client.base_url,
        session=admin.client.session,
        timeout_s=180.0,
    )
    response = client.post(RUNS, json_body={})
    assert response.status_code == 200, f"status={response.status_code} {response.text[:400]}"


def test_the_list_opens_a_profile_and_the_records_drawer(
    session_for: Callable[[str], PersonaSession],
    browser_page_for: Callable[[str], Page],
) -> None:
    _publish(session_for("admin_operator"))
    lead = session_for("dev_lead")
    page = browser_page_for("dev_lead")
    PortalShell(page).go(f"/people/{lead.person.uuid}/team/score")

    expect(page.get_by_role("heading", name="Work profiles")).to_be_visible()
    expect(page.get_by_role("tab", name="All")).to_be_visible()
    expect(page.get_by_role("tab", name="IC")).to_be_visible()
    expect(page.get_by_role("tab", name="Manager")).to_be_visible()

    page.get_by_role("tab", name="IC").click()
    expect(page).to_have_url(re.compile(r"[?&]role="))

    page.get_by_role("tab", name="All").click()
    page.locator("tbody").get_by_role("button").first.click()
    expect(page.get_by_text(re.compile(r"Main role ·"))).to_be_visible()

    page.get_by_role("button", name="Delivery").click()
    page.get_by_role("button", name=re.compile(r"^Records behind ")).first.click()
    expect(page.get_by_text("Search records")).to_be_visible()
    expect(page.get_by_text(re.compile(r"No records|Ref"))).to_be_visible()
    expect(page.get_by_role("button", name="Export")).to_have_count(0)
