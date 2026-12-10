"""How the UI journeys sign in: a Keycloak password, or a personal API token.

A stand whose tenant realm has no password form gives a token instead, in
`INSIGHT_STAND_LOGIN_TOKEN`. The authenticator then serves `/auth/token-login`
and opens a session for the owner of the token.
"""

import os
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

TOKEN_ENV = "INSIGHT_STAND_LOGIN_TOKEN"
TOKEN_LOGIN_PATH = "/auth/token-login"


def login_token() -> str | None:
    return (os.environ.get(TOKEN_ENV) or "").strip() or None


def password_form_url(authorize_url: str) -> str:
    parts = urlsplit(authorize_url)
    query = [
        (key, value)
        for key, value in parse_qsl(parts.query, keep_blank_values=True)
        if key != "kc_idp_hint"
    ]
    query.append(("kc_idp_hint", ""))
    return urlunsplit(parts._replace(query=urlencode(query)))
