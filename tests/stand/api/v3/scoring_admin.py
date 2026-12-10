"""Call the scoring tools over the deployed MCP server.

The tools are the administrator path for roles. The server speaks stateless
JSON. A caller first takes an OAuth token whose scope is `mcp:author`.
"""

from __future__ import annotations

import base64
import hashlib
import json
from typing import Any

import httpx
from insight_stand import PersonaSession

VERIFIER = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~"
IC_ROLE = "00000000-0000-4000-8000-0000000000a1"
MANAGER_ROLE = "00000000-0000-4000-8000-0000000000a2"


class ScoringAdmin:
    def __init__(self, origin: str, token: str) -> None:
        self.origin = origin.rstrip("/")
        self.token = token

    def call(self, name: str, arguments: dict[str, Any] | None = None) -> Any:
        body = {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments or {}},
        }
        response = httpx.post(
            f"{self.origin}/mcp/v3",
            headers={
                "authorization": f"Bearer {self.token}",
                "content-type": "application/json",
                "accept": "application/json, text/event-stream",
            },
            json=body,
            timeout=180.0,
        )
        assert response.status_code == 200, f"{name} {response.status_code} {response.text[:400]}"
        payload = response.json()
        assert "error" not in payload, payload
        result = payload["result"]
        if result.get("isError"):
            raise AssertionError(f"{name} refused: {result}")
        structured = result.get("structuredContent")
        if structured is not None:
            return structured
        content = result.get("content") or []
        if content and isinstance(content[0], dict) and "text" in content[0]:
            text = content[0]["text"]
            try:
                return json.loads(text)
            except json.JSONDecodeError:
                return text
        return result


def scoring_admin(session: PersonaSession) -> ScoringAdmin:
    origin = session.client.base_url.rstrip("/")
    cookie = session.session.headers()["Cookie"]
    with httpx.Client(base_url=origin, timeout=30.0, follow_redirects=False) as http:
        metadata = http.get("/.well-known/oauth-protected-resource/mcp/v3")
        assert metadata.status_code == 200, metadata.text[:300]
        resource = metadata.json()["resource"]
        registered = http.post(
            "/auth/oauth/register",
            json={
                "client_name": "Example scoring client",
                "redirect_uris": ["http://127.0.0.1:3210/callback"],
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
            },
        )
        assert registered.status_code == 201, registered.text[:300]
        client_id = registered.json()["client_id"]
        csrf = http.get("/auth/csrf", headers={"cookie": cookie}).json()["csrf_token"]
        challenge = (
            base64.urlsafe_b64encode(hashlib.sha256(VERIFIER.encode()).digest())
            .rstrip(b"=")
            .decode()
        )
        consent = http.get(
            "/auth/oauth/authorize",
            headers={"cookie": cookie},
            params={
                "response_type": "code",
                "client_id": client_id,
                "redirect_uri": "http://127.0.0.1:3210/callback",
                "code_challenge": challenge,
                "code_challenge_method": "S256",
                "state": "scoring",
                "resource": resource,
                "scope": "mcp:author",
            },
        )
        assert consent.status_code == 200, consent.text[:400]
        page = consent.text
        marker = 'name="request_id" value="'
        start = page.find(marker)
        assert start >= 0, page[:400]
        start += len(marker)
        request_id = page[start : page.find('"', start)]
        decision = http.post(
            "/auth/oauth/decision",
            headers={"cookie": cookie, "x-csrf-token": csrf},
            data={"request_id": request_id, "decision": "approve"},
        )
        assert decision.status_code == 200, decision.text[:400]
        redirect_to = decision.json()["redirect_to"]
        code = httpx.URL(redirect_to).params["code"]
        token = http.post(
            "/auth/oauth/token",
            data={
                "grant_type": "authorization_code",
                "client_id": client_id,
                "code": code,
                "redirect_uri": "http://127.0.0.1:3210/callback",
                "code_verifier": VERIFIER,
                "resource": resource,
            },
        )
        assert token.status_code == 200, token.text[:400]
        return ScoringAdmin(origin, token.json()["access_token"])
