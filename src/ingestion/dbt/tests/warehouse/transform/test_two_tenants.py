"""Two tenants with the same bronze ids stay apart in the silver unions, the identity layer and gold."""

from __future__ import annotations

from collections import Counter
from collections.abc import Mapping

import pytest
from conftest import Builds
from scenario import DATABASES, Ignored, Snapshot
from two_tenants import OTHER_TENANT, TENANT

# INVARIANT: models hash the tenant into unique_key, so the two tenants' values differ by design.
# Availability events are dated by the build that first saw the issue, and the clone arrives a build later.
ACROSS_TENANTS_IGNORED: Ignored = {
    "*": frozenset({"unique_key"}),
    "silver.class_task_field_history": frozenset({"event_id", "event_at", "event_order"}),
}

GOLD_FAMILIES = ("ai", "ai_cost", "ci", "collab", "git", "task", "wiki")


def _differences(
    snapshot: Snapshot,
    expected: Mapping[str, Counter[tuple[str, ...]]],
    found: Mapping[str, Counter[tuple[str, ...]]],
    ignore: Ignored = None,
) -> dict[str, dict[str, object]]:
    """Per relation: how many rows are missing and extra, and the columns where the first pair differs."""
    differences = {}
    for relation in sorted(expected.keys() | found.keys()):
        missing = expected.get(relation, Counter()) - found.get(relation, Counter())
        extra = found.get(relation, Counter()) - expected.get(relation, Counter())
        if not missing and not extra:
            continue
        columns = snapshot.compared_columns(relation, ignore=ignore)
        first_missing = min(missing, default=())
        first_extra = min(extra, default=())
        differences[relation] = {
            "missing": missing.total(),
            "extra": extra.total(),
            "columns": {
                column: (want, got)
                for column, want, got in zip(columns, first_missing, first_extra, strict=False)
                if want != got
            },
        }
    return differences


def _layer(snapshot: dict[str, Counter[tuple[str, ...]]], database: str) -> dict[str, Counter[tuple[str, ...]]]:
    return {relation: rows for relation, rows in snapshot.items() if relation.startswith(f"{database}.")}


def test_the_seed_reaches_every_gold_family_and_resolves_people(builds: Builds) -> None:
    alone = builds.alone.of(TENANT)

    empty = [
        family
        for family in GOLD_FAMILIES
        if not alone.get(f"insight.{family}_metric_observations") or not alone.get(f"insight.{family}_metric_evidence")
    ]

    assert not empty, f"the seed builds no gold rows for {empty}"
    assert alone["identity.person_map"], "the seed resolves no person"
    assert builds.alone.of(OTHER_TENANT) == {relation: Counter() for relation in alone}


@pytest.mark.parametrize("database", DATABASES)
@pytest.mark.parametrize("build", ["added", "rebuilt"])
def test_a_second_tenant_changes_no_row_of_the_first(builds: Builds, build: str, database: str) -> None:
    together: Snapshot = getattr(builds, build)

    differences = _differences(
        together, _layer(builds.alone.of(TENANT), database), _layer(together.of(TENANT), database)
    )

    assert not differences, differences


@pytest.mark.parametrize("database", DATABASES)
@pytest.mark.parametrize("build", ["added", "rebuilt"])
def test_the_same_bronze_gives_each_tenant_the_same_rows_with_its_own_people(
    builds: Builds, build: str, database: str
) -> None:
    together: Snapshot = getattr(builds, build)

    differences = _differences(
        together,
        _layer(together.of(TENANT, ignore=ACROSS_TENANTS_IGNORED), database),
        _layer(together.of(OTHER_TENANT, ignore=ACROSS_TENANTS_IGNORED), database),
        ACROSS_TENANTS_IGNORED,
    )

    assert not differences, differences
