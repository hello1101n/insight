from __future__ import annotations

from unittest.mock import MagicMock

import provision_schedule_account as account
import pytest
from mysql_statement import (
    create_role_statement,
    create_user,
    grant_role_statement,
    quote_identifier,
    revoke_select_statement,
    set_default_role_statement,
    show_grants_statement,
)


@pytest.mark.parametrize("for_role", [False, True])
def test_grant_reads_preserve_principals_with_pymysql_parameter_formatting(database: MagicMock, for_role: bool) -> None:
    principal = "`example_role`" if for_role else "`example`@`%`"
    grant = f"GRANT USAGE ON *.* TO {principal}"
    database.__iter__.side_effect = [iter([("Y" if for_role else "N",)]), iter([(grant,)])]
    queries = []

    def execute(query: str, args: tuple[str, ...] | None = None) -> int:
        formatted = query % args if args is not None else query
        queries.append(formatted)
        return 1

    database.execute.side_effect = execute

    result = account.existing_grants(database, "example_role" if for_role else "example", for_role=for_role)

    assert result == [grant]
    assert queries[-1] == f"SHOW GRANTS FOR {principal}"


def test_a_valid_identifier_is_wrapped_in_backticks() -> None:
    assert quote_identifier("example_role") == "`example_role`"
    assert quote_identifier("a" * 80, account=True) == "`" + ("a" * 80) + "`"


@pytest.mark.parametrize("name", ["", "bad`role", "a%b", "a-b", "a" * 81])
def test_an_identifier_outside_the_account_regex_is_rejected(name: str) -> None:
    with pytest.raises(ValueError, match="invalid identifier"):
        quote_identifier(name, account=True)


@pytest.mark.parametrize("name", ["", "bad`role", "a%b", "a-b", "a" * 65])
def test_an_identifier_outside_the_database_regex_is_rejected(name: str) -> None:
    with pytest.raises(ValueError, match="invalid identifier"):
        quote_identifier(name)


def test_show_grants_create_role_and_revoke_quote_each_identifier() -> None:
    assert show_grants_statement("example_role", for_role=True) == "SHOW GRANTS FOR `example_role`"
    assert show_grants_statement("example", for_role=False) == "SHOW GRANTS FOR `example`@`%`"
    assert create_role_statement("example_role") == "CREATE ROLE `example_role`"
    assert (
        revoke_select_statement("example", "connector_schedule_requests_v1", "example_role")
        == "REVOKE SELECT ON `example`.`connector_schedule_requests_v1` FROM `example_role`"
    )


def test_grant_and_default_role_bind_the_account_name() -> None:
    assert grant_role_statement("example_role") == "GRANT `example_role` TO %s@'%%'"
    assert set_default_role_statement("example_role") == "SET DEFAULT ROLE `example_role` FOR %s@'%%'"


def test_create_user_binds_the_name_and_the_secret() -> None:
    secret = "a'b%c`d"
    cursor = MagicMock()
    create_user(cursor, "example", secret)
    rendered, args = cursor.execute.call_args.args
    assert rendered == "CREATE USER %s@'%%' IDENTIFIED BY %s"
    assert args == ("example", secret)
    assert secret not in rendered


def test_a_database_name_outside_the_regex_never_reaches_grant_text() -> None:
    with pytest.raises(ValueError, match="invalid identifier"):
        account.table_grants("bad`db", quote_identifier("role"))
