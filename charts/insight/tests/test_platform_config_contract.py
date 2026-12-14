from __future__ import annotations

import subprocess
from pathlib import Path

import pytest
import yaml

CHART = Path(__file__).resolve().parents[1]


@pytest.mark.parametrize(
    ("deploy", "overrides", "expected_database"),
    [
        ("true", [], "insight_v3"),
        ("false", [], None),
        pytest.param("true", ["--set", "insightV3Core.databaseName=example_v3"], "example_v3", id="custom-database"),
    ],
)
def test_platform_config_names_the_v3_database_only_when_v3_core_is_deployed(
    deploy: str, overrides: list[str], expected_database: str | None
) -> None:
    result = subprocess.run(
        [
            "helm",
            "template",
            "contract",
            str(CHART),
            "-f",
            str(CHART / "tests/values.yaml"),
            "--set",
            f"global.insightV3Core.deploy={deploy}",
            *overrides,
            "--show-only",
            "templates/platform-config.yaml",
        ],
        check=True,
        capture_output=True,
        text=True,
        timeout=60,
    )
    data = yaml.safe_load(result.stdout)["data"]

    if expected_database is None:
        assert "MARIADB_V3_DATABASE" not in data
    else:
        assert data["MARIADB_V3_DATABASE"] == expected_database
