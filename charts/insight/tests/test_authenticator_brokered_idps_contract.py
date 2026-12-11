from __future__ import annotations

import copy
import json
import subprocess
from pathlib import Path

import pytest
import yaml

CHART = Path(__file__).resolve().parents[1]
TWO_TENANTS = CHART.parents[1] / "deploy/compose/keycloak/tests/two-tenants.values.yaml"
SECRET = "insight-authenticator-config"
BROKERED_IDPS_KEY = "APP__gears__authenticator__config__idp__brokered_idps"

TENANT_A = "aaaaaaaa-0000-4000-8000-00000000000a"
TENANT_B = "bbbbbbbb-0000-4000-8000-00000000000b"
SOURCE_TYPES = {
    "upstream": "corp-directory",
    "partner": "partner-directory",
    "outsider": "outsider-directory",
    "github": "github",
}


def brokered_tenants() -> list[dict]:
    tenants = copy.deepcopy(yaml.safe_load(TWO_TENANTS.read_text())["tenants"])
    for tenant in tenants:
        for idp in tenant["identityProviders"]:
            idp["sourceType"] = SOURCE_TYPES[idp["alias"]]
            idp["externalIdClaim"] = "idp_sub"
    return tenants


def helm_template(oidc: dict, tenants: list[dict] | None = None) -> subprocess.CompletedProcess[str]:
    overrides = ["-f", str(TWO_TENANTS)]
    if tenants is not None:
        overrides += ["--set-json", f"tenants={json.dumps(tenants)}"]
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


def authenticator_config(oidc: dict, tenants: list[dict] | None = None) -> dict[str, str]:
    result = helm_template(oidc, tenants)
    assert result.returncode == 0, result.stderr
    documents = [doc for doc in yaml.safe_load_all(result.stdout) if doc]
    secret = next(doc for doc in documents if doc["kind"] == "Secret" and doc["metadata"]["name"] == SECRET)
    return secret["stringData"]


def test_each_tenant_identity_provider_reaches_the_gear_under_its_own_tenant() -> None:
    config = authenticator_config({"sourceType": ""}, brokered_tenants())

    assert json.loads(config[BROKERED_IDPS_KEY]) == {
        TENANT_A: {"upstream": {"source_type": "corp-directory", "external_id_claim": "idp_sub"}},
        TENANT_B: {
            "upstream": {"source_type": "corp-directory", "external_id_claim": "idp_sub"},
            "partner": {"source_type": "partner-directory", "external_id_claim": "idp_sub"},
            "outsider": {"source_type": "outsider-directory", "external_id_claim": "idp_sub"},
            "github": {"source_type": "github", "external_id_claim": "idp_sub"},
        },
    }
    assert config["APP__gears__authenticator__config__idp__source_type"] == ""


def test_an_install_without_provider_source_types_keeps_one_source_type() -> None:
    config = authenticator_config({})

    assert BROKERED_IDPS_KEY not in config
    assert config["APP__gears__authenticator__config__idp__source_type"] == "ms-entra"


def _without(field: str, tenant: int, idp: int) -> list[dict]:
    tenants = brokered_tenants()
    del tenants[tenant]["identityProviders"][idp][field]
    return tenants


@pytest.mark.parametrize(
    ("case", "oidc", "tenants", "message"),
    [
        (
            "install-wide source type beside provider source types",
            {"sourceType": "ms-entra"},
            brokered_tenants(),
            "sourceType must be empty",
        ),
        (
            "a provider without a claim",
            {"sourceType": ""},
            _without("externalIdClaim", 1, 1),
            'tenants[1].identityProviders[1] (alias "partner") needs sourceType and externalIdClaim',
        ),
        (
            "a provider of another tenant without a source type",
            {"sourceType": ""},
            _without("sourceType", 0, 0),
            'tenants[0].identityProviders[0] (alias "upstream") needs sourceType and externalIdClaim',
        ),
        ("email mode", {"sourceType": "", "resolveBy": "email"}, brokered_tenants(), "cannot be used with"),
        (
            "neither a source type nor provider source types",
            {"sourceType": ""},
            None,
            "authenticator.oidc.sourceType is required",
        ),
    ],
)
def test_the_chart_refuses_an_ambiguous_login_source(
    case: str, oidc: dict, tenants: list[dict] | None, message: str
) -> None:
    result = helm_template(oidc, tenants)

    assert result.returncode != 0, f"should refuse: {case}"
    assert message in result.stderr, f"wrong refusal for {case}: {result.stderr}"
