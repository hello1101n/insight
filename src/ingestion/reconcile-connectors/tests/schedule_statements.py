from __future__ import annotations

from mysql_statement import quote_identifier


def create_database_statement(name: str) -> str:
    return "CREATE DATABASE " + quote_identifier(name)


def use_database_statement(name: str) -> str:
    return "USE " + quote_identifier(name)


def drop_database_statement(name: str, *, if_exists: bool = False) -> str:
    prefix = "DROP DATABASE IF EXISTS " if if_exists else "DROP DATABASE "
    return prefix + quote_identifier(name)


def drop_role_statement(role: str) -> str:
    return "DROP ROLE IF EXISTS " + quote_identifier(role, account=True)
