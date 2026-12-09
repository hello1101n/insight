"""Static tenant contract of one broker realm file (ADR-0003, #4455).

A realm belongs to exactly one tenant: `attributes.insightTenantId` holds its
UUID, and every identity provider of the realm pins that UUID as the
`tenant_id` user attribute. No mapper takes the tenant from upstream claims,
no group carries one, and no flow redirects the login page to one provider.
Each provider stamps its upstream ID as `idp_sub` and its own alias as
`idp_sub_alias` on every login, so a token pairs the ID with its provider.
"""

import re

UUID = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
PIN_MAPPER = "hardcoded-attribute-idp-mapper"
TENANT_ATTRIBUTE = "tenant_id"


def _writes_tenant(mapper: dict) -> bool:
    config = mapper.get("config") or {}
    return TENANT_ATTRIBUTE in (config.get("attribute"), config.get("user.attribute"))


def _is_pin(mapper: dict) -> bool:
    return (
        mapper.get("identityProviderMapper") == PIN_MAPPER
        and (mapper.get("config") or {}).get("attribute") == TENANT_ATTRIBUTE
    )


def _stamped_attribute(mapper: dict) -> str | None:
    config = mapper.get("config") or {}
    return config.get("user.attribute") or config.get("userAttribute")


def _stamps_own_alias(mapper: dict, alias: str) -> bool:
    config = mapper.get("config") or {}
    return (
        mapper.get("identityProviderMapper") == PIN_MAPPER
        and config.get("attribute") == "idp_sub_alias"
        and config.get("attribute.value") == alias
        and config.get("syncMode") == "FORCE"
    )


def _idp_violations(alias: str, mappers: list[dict], tenant: str | None) -> list[str]:
    problems = []
    pins = [m for m in mappers if _is_pin(m)]
    if len(pins) != 1:
        problems.append(f"idp '{alias}': expected exactly one tenant pin mapper, found {len(pins)}")
    for pin in pins:
        value = (pin.get("config") or {}).get("attribute.value")
        if tenant is not None and value != tenant:
            problems.append(f"idp '{alias}': pins tenant {value!r}, the realm tenant is {tenant!r}")
    for mapper in mappers:
        if _writes_tenant(mapper) and not _is_pin(mapper):
            problems.append(f"idp '{alias}': mapper '{mapper.get('name')}' takes the tenant from the upstream")
    if not any(_stamped_attribute(m) == "idp_sub" for m in mappers):
        problems.append(f"idp '{alias}': no mapper stamps the idp_sub attribute")
    if not any(_stamps_own_alias(m, alias) for m in mappers):
        problems.append(f"idp '{alias}': no mapper stamps its alias as the idp_sub_alias attribute")
    return problems


def realm_violations(realm: dict) -> list[str]:
    problems = []

    tenant = (realm.get("attributes") or {}).get("insightTenantId")
    if not isinstance(tenant, str) or not UUID.match(tenant):
        problems.append(f"realm pins no lowercase UUID tenant in attributes.insightTenantId: {tenant!r}")
        tenant = None

    mappers = realm.get("identityProviderMappers") or []
    aliases = {idp.get("alias", "?") for idp in realm.get("identityProviders") or []}
    for alias in sorted(aliases):
        mine = [m for m in mappers if m.get("identityProviderAlias") == alias]
        problems += _idp_violations(alias, mine, tenant)
    for mapper in mappers:
        if mapper.get("identityProviderAlias") not in aliases:
            problems.append(f"mapper '{mapper.get('name')}': names no identity provider of the realm")

    for group in realm.get("groups") or []:
        if (group.get("attributes") or {}).get(TENANT_ATTRIBUTE):
            problems.append(f"group '{group.get('name')}': carries a tenant_id attribute")

    for config in realm.get("authenticatorConfig") or []:
        if (config.get("config") or {}).get("defaultProvider"):
            problems.append(f"authenticator config '{config.get('alias')}': redirects the login page to one provider")

    return problems
