"""One Keycloak realm per tenant, rendered from keycloakConfig.tenants (#4455).

Each realm pins its own tenant, serves its issuer on the tenant host and holds
only the identity providers of that tenant. The render refuses an entry that
would put two tenants in one realm or leave a realm without sign-in.

Run: pytest charts/insight/tests
"""

from __future__ import annotations

import subprocess
from pathlib import Path

import pytest
import yaml

CHART = Path(__file__).resolve().parents[1]
TWO_TENANTS = CHART.parents[1] / "deploy/compose/keycloak/tests/two-tenants.values.yaml"
REALMS = "templates/keycloak-tenant-realms.yaml"
JOB = "templates/keycloak-config-job.yaml"


@pytest.fixture(scope="session")
def chart_dependencies() -> None:
    result = subprocess.run(
        ["helm", "dependency", "update", str(CHART)], capture_output=True, text=True, timeout=300, check=False
    )
    assert result.returncode == 0, result.stderr


def _helm(template: str, *overrides: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            "helm", "template", "contract-test", str(CHART),
            "--values", str(CHART / "tests" / "values.yaml"),
            *overrides,
            "--show-only", template,
        ],
        capture_output=True, text=True, timeout=300, check=False,
    )  # fmt: skip


def _render(template: str, *overrides: str) -> dict:
    result = _helm(template, *overrides)
    assert result.returncode == 0, result.stderr
    return yaml.safe_load(result.stdout)


def _realms() -> dict[str, dict]:
    data = _render(REALMS, "--values", str(TWO_TENANTS))["data"]
    return {name.removesuffix(".yaml"): yaml.safe_load(body) for name, body in data.items()}


def _tenants() -> list[dict]:
    return yaml.safe_load(TWO_TENANTS.read_text())["keycloakConfig"]["tenants"]


def _container(job: dict) -> dict:
    return job["spec"]["template"]["spec"]["containers"][0]


def _env(job: dict) -> dict[str, str]:
    return {e["name"]: e.get("value", "") for e in _container(job)["env"]}


def test_each_tenant_gets_a_realm_that_pins_only_its_tenant(chart_dependencies: None) -> None:
    realms = _realms()

    assert sorted(realms) == sorted(t["realm"] for t in _tenants())
    for tenant in _tenants():
        realm = realms[tenant["realm"]]
        pins = {
            m["identityProviderAlias"]: m["config"]["attribute.value"]
            for m in realm["identityProviderMappers"]
            if m["identityProviderMapper"] == "hardcoded-attribute-idp-mapper"
        }
        aliases = [idp["alias"] for idp in tenant["identityProviders"]]
        assert realm["attributes"]["insightTenantId"] == tenant["tenantId"], tenant["realm"]
        assert pins == dict.fromkeys(aliases, tenant["tenantId"]), tenant["realm"]
        assert [idp["alias"] for idp in realm["identityProviders"]] == aliases, tenant["realm"]


def test_each_realm_serves_on_the_tenant_host(chart_dependencies: None) -> None:
    realms = _realms()

    for tenant in _tenants():
        realm = realms[tenant["realm"]]
        client = next(c for c in realm["clients"] if c["clientId"] == "insight-authenticator")
        assert realm["attributes"]["frontendUrl"] == f"https://{tenant['host']}/kc", tenant["realm"]
        assert client["redirectUris"] == [f"https://{tenant['host']}/auth/callback"], tenant["realm"]


def test_the_login_page_lists_every_provider_and_redirects_to_none(chart_dependencies: None) -> None:
    for realm in _realms().values():
        assert all(idp["hideOnLogin"] is False for idp in realm["identityProviders"]), realm["realm"]
        assert realm["browserFlow"] == "browser", realm["realm"]
        assert "authenticationFlows" not in realm, realm["realm"]
        assert "authenticatorConfig" not in realm, realm["realm"]


def test_each_tenant_names_its_own_authenticator_client_secret(chart_dependencies: None) -> None:
    realms = _realms()

    for tenant in _tenants():
        client = next(c for c in realms[tenant["realm"]]["clients"] if c["clientId"] == "insight-authenticator")
        name = tenant.get("clientSecretEnv", "INSIGHT_AUTHENTICATOR_CLIENT_SECRET")
        assert client["secret"] == f"$(env:{name})", tenant["realm"]


def test_a_provider_links_no_account_by_e_mail_unless_asked(chart_dependencies: None) -> None:
    for realm in _realms().values():
        assert all(idp["trustEmail"] is False for idp in realm["identityProviders"]), realm["realm"]

    realm = _render(
        REALMS, "--values", str(TWO_TENANTS), "--set", "keycloakConfig.tenants[0].identityProviders[0].trustEmail=true"
    )["data"]["tenant-a.yaml"]
    assert yaml.safe_load(realm)["identityProviders"][0]["trustEmail"] is True


def test_the_job_applies_the_tenant_realms_without_the_install_pin(chart_dependencies: None) -> None:
    job = _render(JOB, "--values", str(TWO_TENANTS))

    assert "INSIGHT_TENANT_ID" not in _env(job)
    assert _env(job)["IMPORT_FILES_LOCATIONS"] == "/config/*.yaml,/tenant-realms/*.yaml"
    mounts = {m["name"]: m["mountPath"] for m in _container(job)["volumeMounts"]}
    assert mounts == {"realms": "/config", "tenant-realms": "/tenant-realms"}


def test_tenant_realms_alone_need_no_env_realm_configmap(chart_dependencies: None) -> None:
    job = _render(JOB, "--values", str(TWO_TENANTS), "--set", "keycloakConfig.filesLocations=")

    assert _env(job)["IMPORT_FILES_LOCATIONS"] == "/tenant-realms/*.yaml"
    assert [v["name"] for v in job["spec"]["template"]["spec"]["volumes"]] == ["tenant-realms"]


def test_an_install_without_tenants_keeps_its_one_realm_pin(chart_dependencies: None) -> None:
    job = _render(JOB)

    assert _env(job)["INSIGHT_TENANT_ID"] == "00000000-0000-4000-8000-000000000001"
    assert _helm(REALMS).stdout.strip() == ""


TENANT_A = "keycloakConfig.tenants[0]"
TENANT_B = "keycloakConfig.tenants[1]"


@pytest.mark.parametrize(
    ("override", "message"),
    [
        (f"{TENANT_B}.realm=tenant-a", 'keycloakConfig.tenants[1].realm "tenant-a" is also in'),
        (f"{TENANT_B}.tenantId=aaaaaaaa-0000-4000-8000-00000000000a", "keycloakConfig.tenants[1].tenantId"),
        (f"{TENANT_B}.host=tenant-a.insight.example", "keycloakConfig.tenants[1].host"),
        (f"{TENANT_A}.tenantId=AAAAAAAA-0000-4000-8000-00000000000A", "must be a lowercase UUID"),
        (f"{TENANT_A}.realm=master", "must not be master"),
        (f"{TENANT_A}.host=https://tenant-a.insight.example", "without a scheme or a path"),
        (f"{TENANT_A}.identityProviders=null", "has no sign-in"),
        (f"{TENANT_B}.identityProviders[1].alias=upstream", "is used twice in realm"),
        (f"{TENANT_A}.identityProviders[0].providerId=", "providerId is required"),
        (f"{TENANT_A}.clientSecretEnv=not-a-name", "must be an environment variable name"),
        (f"{TENANT_A}.identityProviders[0].config.clientSecret=plain-text", "config.clientSecret must be a $(env:VAR)"),
        (
            f"{TENANT_A}.identityProviders[0].config.clientSecret=$(env:OK) tail",
            "config.clientSecret must be a $(env:VAR)",
        ),
    ],
)
def test_the_render_refuses_a_tenant_that_breaks_the_realm_contract(
    chart_dependencies: None, override: str, message: str
) -> None:
    result = _helm(REALMS, "--values", str(TWO_TENANTS), "--set", override)

    assert result.returncode != 0, f"should reject: {override}"
    assert message in result.stderr, f"{override}: {result.stderr}"
