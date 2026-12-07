"""`/v1/api-tokens` — an admin's own personal API tokens, and what they open.

    GET  /v1/api-tokens                     200 · 400 limit/cursor · 403
    POST /v1/api-tokens                     201 · 400 label/lifetime_days · 409 label · 422 · 403
    GET  /v1/api-tokens/{token_id}          200 · 404 · 403
    POST /v1/api-tokens/{token_id}/revoke   200 · 404 · 409 not active · 403
    POST /api/sql/query                     200 · 400 mixed read · 401 revoked or unknown

A personal token is a bearer credential for the SQL API that outlives the
session that made it. The deployed path matters twice: the admin gate reads the
identity role through the gateway JWT, and a revoke must reach the gateway's
token cache, which only a real gateway has. A regression here either hands a
token to a caller without the admin role or leaves a revoked token working.

Every token belongs to its creator. No request names a holder, so the tokens in
this module are made by the admin operator for itself. The stand seeds one
admin, so the refusal of another admin's token stays with the service's own
tests.
"""

from __future__ import annotations

import os
import re
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Final

import pytest
from insight_stand import (
    ApiClient,
    ApiResponse,
    JsonValue,
    PersonaSession,
    authenticator_path,
    wait_until,
)
from insight_stand.stand import candidate_env_files, parse_env_file

from .. import scratch
from ..operations import AUTHENTICATOR_OPERATIONS, Operation
from ..schemas import (
    ApiTokenEntry,
    ApiTokenListResponse,
    CreatedApiToken,
    ProblemDocument,
    RevokeReason,
    TokenStatus,
)

_REPO_ROOT = Path(__file__).resolve().parents[4]
TOKENS: Final[str] = authenticator_path("/v1/api-tokens")
SQL_QUERY: Final[str] = "/api/sql/query"
READ_ONLY_QUERY: Final[str] = "SELECT 1 AS one"
SYSTEM_ONLY_QUERY: Final[str] = "SELECT name FROM system.tables LIMIT 1"
MIXED_QUERY: Final[str] = (
    "SELECT name FROM system.tables UNION ALL SELECT name FROM silver.example_absent"
)
REVOCATION_DEADLINE_S: Final[float] = 35.0
MAX_PAGES: Final[int] = 200
TOKEN_SHAPE: Final[re.Pattern[str]] = re.compile(r"iapi_v1_([0-9a-f]{32})\.[A-Za-z0-9_-]{43}")
UNKNOWN_TOKEN: Final[str] = "iapi_v1_" + "0" * 32 + "." + "A" * 43


def _token_path(token_id: str) -> str:
    return authenticator_path(f"/v1/api-tokens/{token_id}")


def _revoke_path(token_id: str) -> str:
    return authenticator_path(f"/v1/api-tokens/{token_id}/revoke")


def _create_body(label: str, lifetime_days: int = 1) -> dict[str, JsonValue]:
    return {"label": label, "lifetime_days": lifetime_days}


def _revoke_body(reason: RevokeReason = RevokeReason.no_longer_needed) -> dict[str, JsonValue]:
    return {"reason": reason.value}


def _create(client: ApiClient, label: str, lifetime_days: int = 1) -> CreatedApiToken:
    created = client.post(TOKENS, json_body=_create_body(label, lifetime_days))
    assert created.status_code == 201, f"create: {created.status_code} {created.text[:300]}"
    token = created.parse(CreatedApiToken)
    scratch.track(TOKENS, "token_id", token.token_id)
    return token


def _revoke(client: ApiClient, token_id: str, reason: RevokeReason) -> ApiResponse:
    return client.post(_revoke_path(token_id), json_body=_revoke_body(reason))


def _release(client: ApiClient, token_id: str) -> None:
    """Teardown revoke, unchecked: a revoke-case test already revoked its token."""
    _revoke(client, token_id, RevokeReason.no_longer_needed)


def _listed(client: ApiClient, *, include_inactive: bool = False) -> list[ApiTokenEntry]:
    response = client.get(TOKENS, params={"include_inactive": str(include_inactive).lower()})
    assert response.status_code == 200, f"list: {response.status_code} {response.text[:300]}"
    return response.parse(ApiTokenListResponse).items


def _problem(response: ApiResponse, status: int, what: str) -> ProblemDocument:
    assert response.status_code == status, (
        f"{what} answered {response.status_code}, expected {status}: {response.text[:300]}"
    )
    problem = response.parse(ProblemDocument)
    assert problem.status == status
    return problem


def _violated_fields(problem: ProblemDocument) -> set[str]:
    violations = problem.context.get("field_violations")
    assert isinstance(violations, list), f"no field_violations to act on: {problem.context}"
    return {str(entry.get("field")) for entry in violations if isinstance(entry, dict)}


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
def test_an_admin_creates_reads_lists_and_revokes_an_own_token(
    admin_operator_session: PersonaSession,
) -> None:
    client = admin_operator_session.client
    label = scratch.scratch_name("api-token")

    token = _create(client, f"  {label}  ", lifetime_days=30)
    try:
        shape = TOKEN_SHAPE.fullmatch(token.token)
        assert shape is not None, "the token does not have the iapi_v1_<key id>.<secret> shape"
        assert shape.group(1) == token.token_id.replace("-", "")
        assert token.hint == f"iapi_v1_...{token.token[-4:]}"
        assert token.label == label, "the label was not trimmed"

        read = client.get(_token_path(token.token_id))
        assert read.status_code == 200, f"get: {read.status_code} {read.text[:300]}"
        entry = read.parse(ApiTokenEntry)
        assert entry.status is TokenStatus.active
        assert (entry.label, entry.hint) == (label, token.hint)
        assert (entry.created_at, entry.expires_at) == (token.created_at, token.expires_at)
        assert (entry.revoked_at, entry.revoke_reason) == (None, None)

        assert entry in _listed(client), "the created token is not listed as it reads"
        listing = client.get(TOKENS, params={"include_inactive": "true"}).text
        assert token.token not in listing, "the list carries the token itself"

        revoked = _revoke(client, token.token_id, RevokeReason.superseded)
        assert revoked.status_code == 200, f"revoke: {revoked.status_code} {revoked.text[:300]}"
        after = revoked.parse(ApiTokenEntry)
        assert after.status is TokenStatus.revoked
        assert after.revoke_reason is RevokeReason.superseded
        assert after.revoked_at is not None

        assert token.token_id not in {e.token_id for e in _listed(client)}, (
            "a revoked token is still in the default list of active tokens"
        )
        assert after in _listed(client, include_inactive=True), (
            "the revoked token is missing from the list with include_inactive"
        )
    finally:
        _release(client, token.token_id)


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
def test_a_token_revokes_once_and_a_second_revoke_is_a_conflict(
    admin_operator_session: PersonaSession,
) -> None:
    client = admin_operator_session.client
    token = _create(client, scratch.scratch_name("api-token"))
    try:
        first = _revoke(client, token.token_id, RevokeReason.key_compromise)
        assert first.status_code == 200, f"revoke: {first.status_code} {first.text[:300]}"

        second = _revoke(client, token.token_id, RevokeReason.no_longer_needed)
        _problem(second, 409, "a second revoke")

        kept = client.get(_token_path(token.token_id)).parse(ApiTokenEntry)
        assert kept.revoke_reason is RevokeReason.key_compromise, (
            "the refused second revoke replaced the reason of the first"
        )
    finally:
        _release(client, token.token_id)


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
def test_a_label_is_unique_among_the_active_tokens_of_its_owner(
    admin_operator_session: PersonaSession,
) -> None:
    client = admin_operator_session.client
    label = scratch.scratch_name("api-token")
    first = _create(client, label)
    successor: CreatedApiToken | None = None
    try:
        clash = client.post(TOKENS, json_body=_create_body(f" {label} "))
        _problem(clash, 409, "a second active token with the same trimmed label")

        revoked = _revoke(client, first.token_id, RevokeReason.superseded)
        assert revoked.status_code == 200, f"revoke: {revoked.status_code} {revoked.text[:300]}"

        successor = _create(client, label)
        assert successor.label == label
    finally:
        _release(client, first.token_id)
        if successor is not None:
            _release(client, successor.token_id)


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
def test_the_list_pages_newest_first_through_next_cursor(
    admin_operator_session: PersonaSession,
) -> None:
    client = admin_operator_session.client
    older = _create(client, scratch.scratch_name("api-token"))
    newer: CreatedApiToken | None = None
    try:
        newer = _create(client, scratch.scratch_name("api-token"))

        seen: list[str] = []
        cursor: str | None = None
        for _ in range(MAX_PAGES):
            params = {"limit": "1"} if cursor is None else {"limit": "1", "cursor": cursor}
            response = client.get(TOKENS, params=params)
            assert response.status_code == 200, (
                f"page {len(seen)}: {response.status_code} {response.text[:300]}"
            )
            page = response.parse(ApiTokenListResponse)
            assert len(page.items) <= 1, f"limit=1 answered {len(page.items)} items"
            seen.extend(entry.token_id for entry in page.items)
            cursor = page.next_cursor
            if cursor is None:
                break
        else:
            pytest.fail(f"the list did not end within {MAX_PAGES} pages of one token")

        assert len(seen) == len(set(seen)), f"a token appeared on two pages: {seen}"
        assert newer.token_id in seen and older.token_id in seen, (
            f"paging lost a created token: {seen}"
        )
        assert seen.index(newer.token_id) < seen.index(older.token_id), (
            "the list is not newest first"
        )
    finally:
        _release(client, older.token_id)
        if newer is not None:
            _release(client, newer.token_id)


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
@pytest.mark.parametrize(
    ("params", "field"),
    [
        ({"limit": "0"}, "limit"),
        ({"limit": "101"}, "limit"),
        ({"cursor": "!!"}, "cursor"),
    ],
    ids=["limit-0", "limit-101", "cursor-not-base64"],
)
def test_a_list_request_outside_the_page_contract_is_refused(
    admin_operator_session: PersonaSession, params: dict[str, str], field: str
) -> None:
    response = admin_operator_session.client.get(TOKENS, params=params)

    problem = _problem(response, 400, f"list with {params}")
    assert field in _violated_fields(problem), f"should name {field}: {problem.context}"


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
@pytest.mark.parametrize(
    ("body", "status", "field"),
    [
        ({"label": "   ", "lifetime_days": 1}, 400, "label"),
        ({"label": "x" * 256, "lifetime_days": 1}, 400, "label"),
        ({"label": "stand-scratch-refused", "lifetime_days": 0}, 400, "lifetime_days"),
        ({"label": "stand-scratch-refused", "lifetime_days": 366}, 400, "lifetime_days"),
        ({"label": "stand-scratch-refused"}, 422, None),
        (
            {
                "label": "stand-scratch-refused",
                "lifetime_days": 1,
                "person_id": scratch.UNKNOWN_ID,
            },
            422,
            None,
        ),
    ],
    ids=[
        "blank-label",
        "label-too-long",
        "lifetime-0",
        "lifetime-366",
        "lifetime-missing",
        "person-id-named",
    ],
)
def test_a_create_request_outside_the_body_contract_is_refused(
    admin_operator_session: PersonaSession,
    body: dict[str, JsonValue],
    status: int,
    field: str | None,
) -> None:
    response = admin_operator_session.client.post(TOKENS, json_body=body)

    assert response.status_code == status, (
        f"should refuse {body} with {status}: {response.status_code} {response.text[:300]}"
    )
    if field is not None:
        problem = response.parse(ProblemDocument)
        assert field in _violated_fields(problem), f"should name {field}: {problem.context}"


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.reliability
@pytest.mark.parametrize("method", ["GET", "POST"])
def test_an_unknown_token_id_is_not_found(
    admin_operator_session: PersonaSession, method: str
) -> None:
    if method == "GET":
        response = admin_operator_session.client.get(_token_path(scratch.UNKNOWN_ID))
    else:
        response = _revoke(
            admin_operator_session.client, scratch.UNKNOWN_ID, RevokeReason.no_longer_needed
        )

    _problem(response, 404, f"{method} on an unknown token id")


def _valid_body(operation: Operation) -> dict[str, JsonValue] | None:
    if operation.method == "GET":
        return None
    if operation.template.endswith("/revoke"):
        return _revoke_body()
    return _create_body(scratch.scratch_name("api-token"))


@pytest.mark.requires_seed("dev_lead")
@pytest.mark.security
@pytest.mark.parametrize("operation", AUTHENTICATOR_OPERATIONS, ids=lambda op: op.label)
def test_a_caller_without_the_admin_role_cannot_manage_tokens(
    lead_session: PersonaSession, operation: Operation
) -> None:
    response = lead_session.client.request(
        operation.method, operation.path, json_body=_valid_body(operation)
    )

    problem = _problem(response, 403, f"{operation.label} for a caller without the admin role")
    assert problem.context.get("reason") == "admin_role_required", problem.context


@dataclass(frozen=True)
class PersonalToken:
    token: str
    token_id: str


@pytest.fixture
def instance_token() -> str:
    candidates = candidate_env_files(_REPO_ROOT, os.environ)
    env_file = next((path for path in candidates if path.is_file()), None)
    stand_env = parse_env_file(env_file) if env_file else {}
    if stand_env.get("SQL_API_ENABLED", "").strip().lower() != "true":
        pytest.skip("the stand has the SQL API off: bring it up with SQL_API_ENABLED=true")
    token = stand_env.get("SQL_API_TOKEN", "").strip()
    assert token, f"the stand has the SQL API on but {env_file} holds no SQL_API_TOKEN"
    return token


@pytest.fixture
def personal_token(
    admin_operator_session: PersonaSession, instance_token: str
) -> Iterator[PersonalToken]:
    client = admin_operator_session.client
    token = _create(client, scratch.scratch_name("api-token"))
    try:
        yield PersonalToken(token.token, token.token_id)
    finally:
        _release(client, token.token_id)


def _ask(client: ApiClient, token: str, sql: str = READ_ONLY_QUERY) -> ApiResponse:
    return client.post(
        SQL_QUERY, json_body={"sql": sql}, headers={"Authorization": f"Bearer {token}"}
    )


def _query(client: ApiClient, token: str) -> int:
    return _ask(client, token).status_code


def _rows(client: ApiClient, token: str, sql: str = READ_ONLY_QUERY) -> list[JsonValue]:
    response = _ask(client, token, sql)
    assert response.status_code == 200, f"query: {response.status_code} {response.text[:300]}"
    body = response.json()
    assert isinstance(body, dict), f"query answered a non-object body: {response.text[:300]}"
    rows = body["rows"]
    assert isinstance(rows, list), f"query answered non-list rows: {response.text[:300]}"
    return rows


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.versatility
def test_a_personal_token_returns_the_rows_the_instance_token_does(
    api_client: ApiClient, instance_token: str, personal_token: PersonalToken
) -> None:
    assert (
        _rows(api_client, personal_token.token) == _rows(api_client, instance_token) == [{"one": 1}]
    )


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.versatility
def test_a_personal_token_reads_the_system_tables_alone(
    api_client: ApiClient, personal_token: PersonalToken
) -> None:
    assert len(_rows(api_client, personal_token.token, SYSTEM_ONLY_QUERY)) == 1


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.security
def test_a_personal_token_cannot_read_system_tables_together_with_tenant_data(
    api_client: ApiClient, personal_token: PersonalToken
) -> None:
    response = _ask(api_client, personal_token.token, MIXED_QUERY)

    problem = _problem(response, 400, "a personal-token query that mixes system and tenant reads")
    assert "sql" in _violated_fields(problem), problem.context


@pytest.mark.requires_seed("admin_operator")
@pytest.mark.security
def test_a_revoked_token_gets_401_within_the_cache_window(
    admin_operator_session: PersonaSession,
    api_client: ApiClient,
    instance_token: str,
    personal_token: PersonalToken,
) -> None:
    assert _query(api_client, personal_token.token) == 200

    revoked = _revoke(
        admin_operator_session.client, personal_token.token_id, RevokeReason.key_compromise
    )
    assert revoked.status_code == 200, f"revoke: {revoked.status_code} {revoked.text[:300]}"

    wait_until(
        lambda: _query(api_client, personal_token.token) == 401,
        timeout_s=REVOCATION_DEADLINE_S,
        interval_s=1.0,
        description="the revoked personal token to get 401",
    )
    assert _query(api_client, instance_token) == 200


@pytest.mark.security
def test_an_unknown_well_formed_token_gets_401(api_client: ApiClient, instance_token: str) -> None:
    assert TOKEN_SHAPE.fullmatch(UNKNOWN_TOKEN) is not None
    assert _query(api_client, UNKNOWN_TOKEN) == 401
