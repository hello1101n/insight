from __future__ import annotations

from unittest.mock import MagicMock

import provision_schedule_account as account
import pytest
from mysql_statement import account_binds, execute, quote_identifier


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


def test_a_quote_in_an_identifier_stays_inside_that_identifier() -> None:
    cursor = MagicMock()
    execute(cursor, "CREATE ROLE " + quote_identifier("bad`role"))
    rendered, args = cursor.execute.call_args.args
    assert args == ()
    assert rendered % args == "CREATE ROLE `bad``role`"


def test_a_percent_in_an_identifier_survives_the_driver_format_step() -> None:
    cursor = MagicMock()
    execute(cursor, "CREATE ROLE " + quote_identifier("a%b`c"))
    rendered, args = cursor.execute.call_args.args
    assert rendered % args == "CREATE ROLE `a%b``c`"


def test_create_user_binds_the_name_and_the_secret() -> None:
    secret = "a'b%c`d"
    cursor = MagicMock()
    execute(cursor, "CREATE USER :user@'%' IDENTIFIED BY :password", **account_binds("ex'ample", secret))
    rendered, args = cursor.execute.call_args.args
    assert rendered == "CREATE USER %s@'%%' IDENTIFIED BY %s"
    assert args == ("ex'ample", secret)
    assert secret not in rendered
    assert "ex'ample" not in rendered


def test_grant_text_quotes_a_database_name_that_contains_a_backtick() -> None:
    grants = account.table_grants("bad`db", quote_identifier("role"))
    assert grants
    assert all("`bad``db`" in grant for grant in grants)
    assert all("bad`db`.`" not in grant for grant in grants)
