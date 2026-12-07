"""MS Entra and Active Directory emit a job title into identity inputs.

Assignment reads the `job_title` claim of one HR source. The people profile
reads `person_job_title`. Both connectors must emit both, as BambooHR does.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

CONNECTORS = Path(__file__).resolve().parents[2] / "connectors" / "hr-directory"

SOURCES = ("ms-entra", "active-directory")


def model_sql(source: str) -> str:
    slug = source.replace("-", "_")
    path = CONNECTORS / source / "dbt" / f"{slug}__identity_inputs.sql"
    return path.read_text()


def schema_text(source: str) -> str:
    return (CONNECTORS / source / "dbt" / "schema.yml").read_text()


def declared_value_types(sql: str) -> set[str]:
    return set(re.findall(r"'value_type':\s*'([^']+)'", sql))


def profile_fields(sql: str) -> set[str]:
    match = re.search(r"person_profile_fields\s*=\s*\[([^\]]*)\]", sql)
    if match is None:
        return set()
    return set(re.findall(r"'([^']+)'", match.group(1)))


def accepted_value_types(schema: str) -> set[str]:
    blocks = re.findall(
        r"name: value_type\n(?:.*\n)*?\s+values: \[([^\]]+)\]",
        schema,
    )

    found: set[str] = set()
    for block in blocks:
        found.update(re.findall(r"'([^']+)'", block))

    return found


@pytest.mark.parametrize("source", SOURCES)
def test_hr_identity_inputs_emit_job_title_and_the_person_profile_claim(source: str) -> None:
    sql = model_sql(source)

    assert "job_title" in declared_value_types(sql), f"{source} must emit value_type job_title"
    assert "job_title" in profile_fields(sql), f"{source} must emit person_job_title"
    assert re.search(r"'field':\s*'jobTitle'", sql), f"{source} must read the source field jobTitle"


@pytest.mark.parametrize("source", SOURCES)
def test_hr_identity_schema_accepts_the_job_title_claims(source: str) -> None:
    accepted = accepted_value_types(schema_text(source))

    assert {"job_title", "person_job_title", "roster_membership"} <= accepted, (
        f"{source} schema must accept the job title claims, got {sorted(accepted)}"
    )
