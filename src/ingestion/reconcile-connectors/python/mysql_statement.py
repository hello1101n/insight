from __future__ import annotations

from typing import Protocol

from sqlalchemy import text
from sqlalchemy.dialects.mysql.pymysql import MySQLDialect_pymysql

_DIALECT = MySQLDialect_pymysql()


class SQLCursor(Protocol):
    def execute(self, query: str, args: tuple[object, ...]) -> object: ...


def quote_identifier(name: str) -> str:
    quoted = _DIALECT.identifier_preparer.quote_identifier(name)
    # INVARIANT: quote_identifier doubles each % for the DBAPI. Server SQL keeps one %.
    # text().compile() doubles % again. PyMySQL restores one % when args is a tuple.
    return quoted.replace("%%", "%")


def account_binds(user: str, secret: str) -> dict[str, str]:
    binds: dict[str, str] = {}
    binds["user"] = user
    binds["password"] = secret
    return binds


def execute(cursor: SQLCursor, statement: str, **binds: object) -> None:
    clause = text(statement)
    if binds:
        clause = clause.bindparams(**binds)
    compiled = clause.compile(dialect=_DIALECT)
    parameters = compiled.construct_params()
    keys = compiled.positiontup or ()
    args = tuple(parameters[key] for key in keys)
    cursor.execute(compiled.string, args)
