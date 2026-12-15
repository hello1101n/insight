from __future__ import annotations

import re
from typing import Protocol

_DATABASE_NAME = re.compile(r"[a-zA-Z0-9_]{1,64}")
_ACCOUNT_NAME = re.compile(r"[a-zA-Z0-9_]{1,80}")


class SQLCursor(Protocol):
    def execute(self, query: str, args: tuple[object, ...] | None) -> object: ...


def quote_identifier(name: str, *, account: bool = False) -> str:
    pattern = _ACCOUNT_NAME if account else _DATABASE_NAME
    if pattern.fullmatch(name) is None:
        raise ValueError("invalid identifier")
    # INVARIANT: the regex admits no backtick. The replace still doubles one.
    return "`" + name.replace("`", "``") + "`"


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


def create_database_statement(name: str) -> str:
    return "CREATE DATABASE " + quote_identifier(name)


def use_database_statement(name: str) -> str:
    return "USE " + quote_identifier(name)


def drop_database_statement(name: str, *, if_exists: bool = False) -> str:
    prefix = "DROP DATABASE IF EXISTS " if if_exists else "DROP DATABASE "
    return prefix + quote_identifier(name)


def drop_role_statement(role: str) -> str:
    return "DROP ROLE IF EXISTS " + quote_identifier(role, account=True)
