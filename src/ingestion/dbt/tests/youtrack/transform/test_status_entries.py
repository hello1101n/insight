import json

from conftest import SOURCE, TENANT, Warehouse
from test_history import state_value

DAY_MS = 86_400_000
FIRST_EVENT_MS = 1767312000000
CREATED_MS = FIRST_EVENT_MS - DAY_MS

OPEN = {"id": "state-open", "name": "Open", "$type": "StateBundleElement"}
PROGRESS = {"id": "state-progress", "name": "In Progress", "$type": "StateBundleElement"}
MERGED = {"id": "state-merged", "name": "Merged", "$type": "StateBundleElement"}
FIRST_USER = {"id": "user-1", "fullName": "Example User", "$type": "User"}
SECOND_USER = {"id": "user-2", "fullName": "Second User", "$type": "User"}


def state_change(case: Warehouse, event_id: str, before: dict[str, str], after: dict[str, str], day: int) -> None:
    case.insert(
        "youtrack_activities",
        {
            "id": event_id,
            "unique_key": TENANT + "-" + SOURCE + "-" + event_id,
            "_type": "CustomFieldActivityItem",
            "timestamp": str(FIRST_EVENT_MS + day * DAY_MS),
            "author_id": "user-1",
            "field_json": json.dumps({"id": "filter-state", "customField": {"id": "field-state"}, "name": "State"}),
            "target_json": '{"id":"issue-1","idReadable":"EX-1","$type":"Issue"}',
            "removed_json": json.dumps([before]),
            "added_json": json.dumps([after]),
            "activity_json": "{}",
        },
    )


def user(case: Warehouse, user_id: str, email: str, name: str) -> None:
    case.insert(
        "youtrack_users",
        {
            "unique_key": "synthetic-" + user_id,
            "id": user_id,
            "email": email,
            "fullName": name,
            "banned": False,
            "isAnonymized": False,
        },
    )


def test_each_entry_into_a_status_carries_the_assignee_of_that_moment(case: Warehouse) -> None:
    case.client.command(f"""INSERT INTO config.task_field_roles
        (insight_tenant_id, insight_source_id, data_source, field_id, valid_from, recorded_at, role)
        VALUES ('{TENANT}', '{SOURCE}', 'youtrack', 'field-1', toDateTime64(0, 3), now64(3), 'assignee'),
               ('{TENANT}', '{SOURCE}', 'youtrack', 'field-state', toDateTime64(0, 3), now64(3), 'status')""")
    state_value(case, "state-open", "Open", False)
    state_value(case, "state-progress", "In Progress", False)
    state_value(case, "state-merged", "Merged", False)
    state = {
        "id": "issue-state",
        "name": "State",
        "$type": "StateIssueCustomField",
        "projectCustomField": {"field": {"id": "field-state"}},
        "value": MERGED,
    }
    case.issue(SECOND_USER, "SingleUserIssueCustomField", extra_fields=[state])
    user(case, "user-1", "user@example.com", "Example User")
    user(case, "user-2", "second@example.com", "Second User")
    case.event("assign", None, FIRST_USER, at=CREATED_MS)
    state_change(case, "to-progress", OPEN, PROGRESS, day=0)
    state_change(case, "to-merged", PROGRESS, MERGED, day=1)
    state_change(case, "back-to-progress", MERGED, PROGRESS, day=2)
    case.event("reassign", FIRST_USER, SECOND_USER, at=FIRST_EVENT_MS + 3 * DAY_MS)
    state_change(case, "merged-again", PROGRESS, MERGED, day=4)

    case.build()
    case.build("class_task_field_history class_task_users class_task_statuses class_task_issuetypes")
    case.build("task_issue_state task_status_entries")

    rows = list(
        case.rows("""
            SELECT status_name, event_kind, entity_id, is_first_transition, project_key, id_readable
            FROM insight.task_status_entries
            ORDER BY event_order""")
    )
    assert rows == [
        {"status_name": "Open", "event_kind": "synthetic_initial", "entity_id": "",
         "is_first_transition": 0, "project_key": "EX", "id_readable": "EX-1"},
        {"status_name": "In Progress", "event_kind": "changelog", "entity_id": "user@example.com",
         "is_first_transition": 1, "project_key": "EX", "id_readable": "EX-1"},
        {"status_name": "Merged", "event_kind": "changelog", "entity_id": "user@example.com",
         "is_first_transition": 1, "project_key": "EX", "id_readable": "EX-1"},
        {"status_name": "In Progress", "event_kind": "changelog", "entity_id": "user@example.com",
         "is_first_transition": 0, "project_key": "EX", "id_readable": "EX-1"},
        {"status_name": "Merged", "event_kind": "changelog", "entity_id": "second@example.com",
         "is_first_transition": 0, "project_key": "EX", "id_readable": "EX-1"},
    ], f"should list each status entry with the assignee of its moment: {rows!r}"
