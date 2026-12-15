from __future__ import annotations

import re
from typing import Protocol

DATABASE_NAME = re.compile(r"[a-zA-Z0-9_]{1,64}")
ACCOUNT_NAME = re.compile(r"[a-zA-Z0-9_]{1,80}")


class SQLCursor(Protocol):
    def execute(self, query: str, args: tuple[object, ...] | None) -> object: ...


def quote_identifier(name: str, *, account: bool = False) -> str:
    pattern = ACCOUNT_NAME if account else DATABASE_NAME
    if pattern.fullmatch(name) is None:
        raise ValueError("invalid identifier")
    return "`" + name + "`"


def show_grants_statement(name: str, *, for_role: bool) -> str:
    principal = quote_identifier(name, account=True)
    if not for_role:
        principal = principal + "@`%`"
    return "SHOW GRANTS FOR " + principal


def create_role_statement(role: str) -> str:
    return "CREATE ROLE " + quote_identifier(role, account=True)


def revoke_select_statement(database: str, view: str, role: str) -> str:
    return (
        "REVOKE SELECT ON "
        + quote_identifier(database)
        + "."
        + quote_identifier(view)
        + " FROM "
        + quote_identifier(role, account=True)
    )


def grant_role_statement(role: str) -> str:
    return "GRANT " + quote_identifier(role, account=True) + " TO %s@'%%'"


def set_default_role_statement(role: str) -> str:
    return "SET DEFAULT ROLE " + quote_identifier(role, account=True) + " FOR %s@'%%'"


def create_user(cursor: SQLCursor, user: str, password: str) -> None:
    cursor.execute("CREATE USER %s@'%%' IDENTIFIED BY %s", (user, password))
