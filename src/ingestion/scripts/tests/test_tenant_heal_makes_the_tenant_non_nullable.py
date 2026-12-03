"""The tenant heal moves every staging and silver insight_tenant_id that is still
Nullable(String) to String, and only those system.columns lists. A NULL tenant
or a tenant in the sort key stops the hook before any change, as does a probe
that did not answer.

The heal is lifted out of the deploy script and run against a stubbed
transport, since sourcing the script would run the deploy.
"""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

import pytest

SCRIPTS = Path(__file__).resolve().parents[1]
EXEC_LIB = SCRIPTS / "lib" / "ch-exec.sh"
HEALS = SCRIPTS / "apply-ch-migrations.sh"

HEAL = "heal_tenant_not_nullable"
REACHED_THE_END = "HOOK CONTINUED"
PROBE_FAILS = "FAILS"

TENANT_ID = "7e57a7e5-0000-4000-8000-000000000001"
SNAPSHOT = "staging\tzoom__users_snapshot\t0\t1\t0"
CLASS = "silver\tclass_git_ci_runs\t0\t1\t0"
TEMPORARY_DEFAULT = "silver\tclass_git_ci_runs\t0\t0\t1"


def function_body(name: str) -> str:
    match = re.search(rf"^{name}\(\) \{{\n.*?^\}}\n", HEALS.read_text(), re.MULTILINE | re.DOTALL)
    assert match, f"{HEALS.name} no longer defines {name}"
    return match.group(0)


def run(
    relations: str, null_rows: str, tmp_path: Path, *, pending_mutations: str = "0"
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    """`relations` answers the system.columns listing (PROBE_FAILS fails it),
    `null_rows` answers every NULL count; other statements are logged and
    answered with nothing."""
    log = tmp_path / "statements.log"
    log.touch()
    script = f"""
set -euo pipefail
export CLICKHOUSE_URL=http://127.0.0.1:1 CLICKHOUSE_USER=u CLICKHOUSE_PASSWORD=p
source "{EXEC_LIB}"
_ch_http_query() {{
  local sql
  sql="$(cat)"
  printf '%s\\n;;\\n' "$sql" >> "$LOG"
  case "$sql" in
    *"FROM system.columns"*)
      if [[ "$RELATIONS" == "{PROBE_FAILS}" ]]; then
        printf 'Code: 999. DB::Exception: Service unavailable\\n'; return 22
      fi
      [[ -z "$RELATIONS" ]] || printf '%b\\n' "$RELATIONS" ;;
    *"FROM system.mutations"*) printf '%s\\n' "$PENDING_MUTATIONS" ;;
    *"IS NULL"*) printf '%s\\n' "$NULL_ROWS" ;;
    *) ;;
  esac
}}
{function_body(HEAL)}
{HEAL}
echo '{REACHED_THE_END}'
"""
    result = subprocess.run(
        ["bash", "-c", script],
        capture_output=True,
        text=True,
        env={
            "PATH": "/usr/bin:/bin",
            "LOG": str(log),
            "RELATIONS": relations,
            "NULL_ROWS": null_rows,
            "INSIGHT_TENANT_ID": TENANT_ID,
            "PENDING_MUTATIONS": pending_mutations,
        },
        check=False,
    )
    statements = [s.strip() for s in log.read_text().split("\n;;\n") if s.strip()]
    return result, statements


def alters(statements: list[str]) -> list[str]:
    return [s for s in statements if s.startswith("ALTER TABLE")]


def modify(relation: str) -> str:
    return (
        f"ALTER TABLE {relation} MODIFY COLUMN insight_tenant_id String"
        f" DEFAULT replaceOne('heal_tenant_not_nullable:{TENANT_ID}', 'heal_tenant_not_nullable:', '')"
        " SETTINGS mutations_sync = 2"
    )


def remove_default(relation: str) -> str:
    return f"ALTER TABLE {relation} MODIFY COLUMN insight_tenant_id REMOVE DEFAULT"


def test_every_listed_nullable_tenant_becomes_string(tmp_path: Path) -> None:
    result, statements = run(f"{CLASS}\\n{SNAPSHOT}", "0", tmp_path)

    assert result.returncode == 0, result.stderr
    assert REACHED_THE_END in result.stdout
    assert alters(statements) == [
        modify("silver.class_git_ci_runs"),
        remove_default("silver.class_git_ci_runs"),
        modify("staging.zoom__users_snapshot"),
        remove_default("staging.zoom__users_snapshot"),
    ]


def test_a_retry_removes_the_temporary_default_after_conversion_completes(tmp_path: Path) -> None:
    result, statements = run(TEMPORARY_DEFAULT, "0", tmp_path)

    assert result.returncode == 0, result.stderr
    assert alters(statements) == [remove_default("silver.class_git_ci_runs")]


def test_a_retry_keeps_the_temporary_default_while_conversion_runs(tmp_path: Path) -> None:
    result, statements = run(TEMPORARY_DEFAULT, "0", tmp_path, pending_mutations="1")

    assert result.returncode != 0
    assert not alters(statements)


def test_the_listing_limits_its_scope_to_staging_and_silver_tables_outside_the_cutover_backups(tmp_path: Path) -> None:
    _, statements = run("", "0", tmp_path)

    listing = next(s for s in statements if "FROM system.columns" in s)
    for clause in (
        "c.database IN ('staging', 'silver')",
        "c.name = 'insight_tenant_id'",
        "c.type = 'Nullable(String)'",
        "c.type = 'String'",
        "c.default_expression =",
        "t.engine LIKE '%MergeTree'",
        r"c.table NOT LIKE '%\_\_tenant\_backup%'",
    ):
        assert clause in listing, f"the listing lost: {clause}"


def test_a_converged_warehouse_is_left_alone(tmp_path: Path) -> None:
    result, statements = run("", "0", tmp_path)

    assert result.returncode == 0, result.stderr
    assert REACHED_THE_END in result.stdout
    assert not alters(statements)


@pytest.mark.parametrize(
    ("relations", "null_rows", "reason"),
    [
        (SNAPSHOT, "3", "NULL tenant rows"),
        ("staging\tzoom__users_snapshot\t1\t1\t0", "0", "tenant in the sort key"),
        (SNAPSHOT, "<html>502 Bad Gateway</html>", "unreadable NULL count"),
        (PROBE_FAILS, "0", "unanswered listing"),
    ],
)
def test_a_tenant_the_heal_cannot_retype_stops_the_hook_before_any_change(
    relations: str, null_rows: str, reason: str, tmp_path: Path
) -> None:
    result, statements = run(relations, null_rows, tmp_path)

    assert result.returncode != 0, f"should stop on {reason}: {result}"
    assert REACHED_THE_END not in result.stdout, f"the hook carried on over {reason}"
    assert not alters(statements), f"the heal altered a column despite {reason}"
