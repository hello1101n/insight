from __future__ import annotations

import hashlib
import os
import re
import sys
from collections.abc import Mapping
from typing import TYPE_CHECKING

from mysql_statement import account_binds, execute, quote_identifier
from schedule_database import connect, setting
from schedule_failure import AccountConflict, ScheduleFailure

if TYPE_CHECKING:
    from pymysql.cursors import SSCursor


def bounded_name(name: str) -> str:
    if len(name) <= 80:
        return name
    suffix = hashlib.sha256(name.encode()).hexdigest()[:12]
    return f"{name[:67]}_{suffix}"


def account_name(env: Mapping[str, str]) -> str:
    return env.get("CONNECTOR_SCHEDULES_ACCOUNT_USER") or bounded_name(
        "insight_schedule_" + setting(env, "CONNECTOR_SCHEDULES_DB_NAME")
    )


TENANTLESS_VIEWS = ("connector_schedule_requests_v1", "connector_schedule_requests_v2")


def _qualified(database: str, relation: str) -> str:
    return quote_identifier(database) + "." + quote_identifier(relation)


def _columns(*names: str) -> str:
    return ", ".join(quote_identifier(name) for name in names)


def table_grants(database: str, principal: str) -> set[str]:
    schedule_columns = _columns("insight_tenant_id", "connector", "source_id")
    suspension_columns = _columns("insight_tenant_id", "connector", "source_id", "legacy_paused", "catalog_generation")
    return {
        f"GRANT SELECT ON {_qualified(database, 'connector_schedule_requests_v3')} TO {principal}",
        f"GRANT SELECT ({schedule_columns}), DELETE ON {_qualified(database, 'connector_schedules')} TO {principal}",
        # INVARIANT: MariaDB checks UPDATE on every inserted column of INSERT ... ON DUPLICATE KEY UPDATE.
        (
            f"GRANT SELECT, INSERT ({suspension_columns}), UPDATE ({suspension_columns}) "
            f"ON {_qualified(database, 'connector_suspensions')} TO {principal}"
        ),
        (f"GRANT SELECT, INSERT, UPDATE, DELETE ON {_qualified(database, 'connector_cutover_pause')} TO {principal}"),
    }


def view_grant(database: str, view: str, principal: str) -> str:
    return f"GRANT SELECT ON {_qualified(database, view)} TO {principal}"


def older_release_grants(database: str, principal: str) -> set[str]:
    # INVARIANT: the role grants of releases without #247 or #4386; provisioning widens the tables and revokes the
    # views. Delete once every install ran #4386.
    narrow_columns = _columns("connector", "source_id")
    inserted_columns = _columns("connector", "source_id", "legacy_paused", "catalog_generation")
    updated_columns = _columns("legacy_paused", "catalog_generation")
    suspensions = _qualified(database, "connector_suspensions")
    return {view_grant(database, view, principal) for view in TENANTLESS_VIEWS} | {
        f"GRANT SELECT ({narrow_columns}), DELETE ON {_qualified(database, 'connector_schedules')} TO {principal}",
        (f"GRANT SELECT, INSERT ({inserted_columns}), UPDATE ({updated_columns}) ON {suspensions} TO {principal}"),
        f"GRANT SELECT, INSERT ({inserted_columns}), UPDATE ({inserted_columns}) ON {suspensions} TO {principal}",
    }


def canonical_grant(grant: str) -> str:
    return re.sub(
        r"\((`[a-z_]+`(?:, `[a-z_]+`)*)\)", lambda columns: "(" + ", ".join(sorted(columns[1].split(", "))) + ")", grant
    )


def account_principal(user: str) -> str:
    return quote_identifier(user) + "@" + quote_identifier("%")


def allowed_grants(user: str, role: str, database: str, *, for_role: bool) -> set[str]:
    if for_role:
        principal = quote_identifier(role)
        return {
            canonical_grant(grant)
            for grant in table_grants(database, principal) | older_release_grants(database, principal)
        }
    principal = account_principal(user)
    role_name = quote_identifier(role)
    return {f"GRANT {role_name} TO {principal}", f"SET DEFAULT ROLE {role_name} FOR {principal}"}


def check_grants(grants: list[str], user: str, role: str, database: str, *, for_role: bool) -> None:
    principal = quote_identifier(role) if for_role else account_principal(user)
    usage = re.escape(f"GRANT USAGE ON *.* TO {principal}") + r"(?: IDENTIFIED BY PASSWORD '[*A-F0-9]+')?"
    allowed = allowed_grants(user, role, database, for_role=for_role)
    if any(canonical_grant(grant) not in allowed and not re.fullmatch(usage, grant) for grant in grants):
        raise AccountConflict


def existing_grants(cursor: SSCursor, name: str, *, for_role: bool) -> list[str] | None:
    cursor.execute("SELECT is_role FROM mysql.user WHERE User=%s AND Host=%s", (name, "" if for_role else "%"))
    rows = list(cursor)
    if not rows:
        return None
    if rows != [("Y" if for_role else "N",)]:
        raise AccountConflict
    if for_role:
        show_grants = "SHOW GRANTS FOR " + quote_identifier(name)
    else:
        show_grants = "SHOW GRANTS FOR " + account_principal(name)
    execute(cursor, show_grants)
    return [grant for (grant,) in cursor]


def check_credentials(env: Mapping[str, str], user: str, password: str) -> None:
    import pymysql

    runtime = dict(env)
    for name in ["USER", "PASSWORD", "NAME"]:
        runtime.pop(f"CONNECTOR_SCHEDULES_DB_{name}_FILE", None)
    runtime.update(
        CONNECTOR_SCHEDULES_DB_USER=user,
        CONNECTOR_SCHEDULES_DB_PASSWORD=password,
        CONNECTOR_SCHEDULES_DB_NAME="information_schema",
    )
    try:
        with connect(runtime) as connection, connection.cursor() as cursor:
            cursor.execute("SELECT CURRENT_USER()", None)
            if list(cursor) != [(f"{user}@%",)]:
                raise AccountConflict
    except pymysql.MySQLError as exc:
        if exc.args[0] == 1045:
            raise AccountConflict from None
        raise


def provision(env: Mapping[str, str]) -> None:
    user = account_name(env)
    password = setting(env, "CONNECTOR_SCHEDULES_ACCOUNT_PASSWORD")
    database = setting(env, "CONNECTOR_SCHEDULES_DB_NAME")
    if not re.fullmatch(r"[a-zA-Z0-9_]{1,64}", database) or not re.fullmatch(r"[a-zA-Z0-9_]{1,80}", user):
        raise ValueError("invalid schedule account configuration")
    role = bounded_name(user + "_role")
    role_name = quote_identifier(role)
    with connect(env) as connection, connection.cursor() as cursor:
        user_grants = existing_grants(cursor, user, for_role=False)
        role_grants = existing_grants(cursor, role, for_role=True)
        for grants, for_role in [(user_grants, False), (role_grants, True)]:
            if grants is not None:
                check_grants(grants, user, role, database, for_role=for_role)

        cursor.execute(
            "SELECT User, Host FROM mysql.roles_mapping WHERE Role=%s "
            "AND NOT (CONCAT(User, '@', Host)=CURRENT_USER() AND Admin_option='Y')",
            (role,),
        )
        if any(member != (user, "%") for member in cursor):
            raise AccountConflict
        if user_grants is not None:
            check_credentials(env, user, password)

        if user_grants is None:
            execute(cursor, "CREATE USER :user@'%' IDENTIFIED BY :password", **account_binds(user, password))
        if role_grants is None:
            execute(cursor, "CREATE ROLE " + role_name)
        for grant in sorted(table_grants(database, role_name)):
            cursor.execute(grant, None)
        for view in TENANTLESS_VIEWS:
            if view_grant(database, view, role_name) in (role_grants or []):
                execute(cursor, "REVOKE SELECT ON " + _qualified(database, view) + " FROM " + role_name)
        execute(cursor, "GRANT " + role_name + " TO :user@'%'", user=user)
        execute(cursor, "SET DEFAULT ROLE " + role_name + " FOR :user@'%'", user=user)


def main() -> int:
    try:
        provision(os.environ)
        return 0
    except Exception as exc:
        print(str(ScheduleFailure("account provisioning", exc)), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
