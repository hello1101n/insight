from __future__ import annotations

from theme_harness import SUBCHART, SUBCHART_BASE, one, render


def test_old_keycloak_stops_before_the_new_one_starts() -> None:
    deployment = one(render(SUBCHART, *SUBCHART_BASE), "Deployment", "keycloak")
    assert deployment["spec"]["strategy"] == {"type": "Recreate"}
