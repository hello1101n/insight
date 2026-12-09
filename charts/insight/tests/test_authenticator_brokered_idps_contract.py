from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest
import yaml

CHART = Path(__file__).resolve().parents[1]
TWO_TENANTS = CHART.parents[1] / "deploy/compose/keycloak/tests/two-tenants.values.yaml"
SECRET = "insight-authenticator-config"
BROKERED_IDPS_KEY = "APP__gears__authenticator__config__idp__brokered_idps"

TENANT = "00000000-0000-4000-8000-000000000001"
TENANT_A = "aaaaaaaa-0000-4000-8000-00000000000a"
TENANT_B = "bbbbbbbb-0000-4000-8000-00000000000b"
ENTRA_AND_GITHUB = {
    TENANT: {
        "entra": {"sourceType": "ms-entra", "externalIdClaim": "idp_sub"},
        "github": {"sourceType": "github", "externalIdClaim": "idp_sub"},
    }
}


def helm_template(oidc: dict, *values_files: Path) -> subprocess.CompletedProcess[str]:
    overrides: list[str] = []
    for values_file in values_files:
        overrides += ["-f", str(values_file)]
    for key, value in oidc.items():
        overrides += ["--set-json", f"authenticator.oidc.{key}={json.dumps(value)}"]
    return subprocess.run(
        [
            "helm",
            "template",
            "contract-test",
            str(CHART),
            "--namespace",
            "synthetic",
            "-f",
            str(CHART / "tests/values.yaml"),
            *overrides,
        ],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


def authenticator_config(oidc: dict) -> dict[str, str]:
    result = helm_template(oidc)
    assert result.returncode == 0, result.stderr
    documents = [doc for doc in yaml.safe_load_all(result.stdout) if doc]
    secret = next(doc for doc in documents if doc["kind"] == "Secret" and doc["metadata"]["name"] == SECRET)
    return secret["stringData"]


def test_each_brokered_idp_reaches_the_gear_with_its_source_type_and_claim() -> None:
    config = authenticator_config({"sourceType": "", "brokeredIdps": ENTRA_AND_GITHUB})

    assert json.loads(config[BROKERED_IDPS_KEY]) == {
        TENANT: {
            "entra": {"source_type": "ms-entra", "external_id_claim": "idp_sub"},
            "github": {"source_type": "github", "external_id_claim": "idp_sub"},
        }
    }
    assert config["APP__gears__authenticator__config__idp__source_type"] == ""


def test_an_install_without_brokered_idps_keeps_one_source_type() -> None:
    config = authenticator_config({})

    assert BROKERED_IDPS_KEY not in config
    assert config["APP__gears__authenticator__config__idp__source_type"] == "ms-entra"


@pytest.mark.parametrize(
    ("case", "oidc", "message"),
    [
        (
            "install-wide source type beside the map",
            {"sourceType": "ms-entra", "brokeredIdps": ENTRA_AND_GITHUB},
            "sourceType must be empty",
        ),
        (
            "entry without a claim",
            {"sourceType": "", "brokeredIdps": {TENANT: {"entra": {"sourceType": "ms-entra"}}}},
            f"brokeredIdps.{TENANT}.entra needs sourceType and externalIdClaim",
        ),
        (
            "aliases not keyed by tenant",
            {"sourceType": "", "brokeredIdps": ENTRA_AND_GITHUB[TENANT]},
            'key "entra" must be a lowercase tenant UUID',
        ),
        (
            "tenant without aliases",
            {"sourceType": "", "brokeredIdps": {TENANT: {}}},
            f"brokeredIdps.{TENANT} must map at least one IdP alias",
        ),
        (
            "email mode",
            {"sourceType": "", "resolveBy": "email", "brokeredIdps": ENTRA_AND_GITHUB},
            "cannot be used with resolveBy=email",
        ),
        ("neither a source type nor a map", {"sourceType": ""}, "authenticator.oidc.sourceType is required"),
    ],
)
def test_the_chart_refuses_an_ambiguous_login_source(case: str, oidc: dict, message: str) -> None:
    result = helm_template(oidc)

    assert result.returncode != 0, f"should refuse: {case}"
    assert message in result.stderr, f"wrong refusal for {case}: {result.stderr}"


def test_every_tenant_identity_provider_has_a_source_type_of_its_own_tenant() -> None:
    upstream = {"sourceType": "corp-directory", "externalIdClaim": "idp_sub"}
    partner = {"sourceType": "partner-directory", "externalIdClaim": "idp_sub"}
    github = {"sourceType": "github", "externalIdClaim": "idp_sub"}
    tenant_b = {"upstream": upstream, "partner": partner, "github": github}
    complete = {TENANT_A: {"upstream": upstream}, TENANT_B: tenant_b}
    assert helm_template({"sourceType": "", "brokeredIdps": complete}, TWO_TENANTS).returncode == 0

    for case, by_tenant, missing in [
        (
            "an alias left out",
            {TENANT_A: {"upstream": upstream}, TENANT_B: {"upstream": upstream, "github": github}},
            "partner",
        ),
        ("an alias mapped only in another tenant", {TENANT_B: tenant_b}, "upstream"),
    ]:
        result = helm_template({"sourceType": "", "brokeredIdps": by_tenant}, TWO_TENANTS)
        assert result.returncode != 0, f"should refuse: {case}"
        assert f'brokers the identity provider "{missing}"' in result.stderr, f"{case}: {result.stderr}"
