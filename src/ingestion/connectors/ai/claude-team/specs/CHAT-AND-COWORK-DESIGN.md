# Claude Team chat and Cowork: design

PRD: [CHAT-AND-COWORK-PRD.md](CHAT-AND-COWORK-PRD.md).

One dashboard request serves both surfaces. Both land in `class_ai_assistant_usage`, as Enterprise does. Gold does not change.

## Source

`GET /api/organizations/{claude_org_id}/analytics/activity/users` through `proxy_url`, the prefix the existing streams use.

| Parameter | Value | Reason |
|---|---|---|
| `start_date`, `end_date` | the same day | The response then covers that day only. |
| `sort`, `order` | `days_active`, `desc` | Every other accepted sort drops members whose sorted field is zero. |
| `page`, `page_size` | from 1, 100 | 100 is the maximum. |

`members[]` holds one row per member active that day: `account_uuid`, `email`, `name`, `role`, `seat_tier`, and counters for chat, Cowork, Claude Code, projects, artifacts and spend. The envelope carries `total`, the members active that day, plus `total_basis`, `has_more`, `truncated` and `data_as_of`.

## Bronze

- `claude_team_member_activity`: one row per member per day with every field the row carries. Primary key `metric_date`, `account_uuid`. `unique_key` `{tenant}-{source}-{metric_date}-{account_uuid}`.
- `claude_team_member_activity_org`: the envelope per read, shaped like `claude_team_code_metrics_org`. It sends the member stream's first-page request and stores every envelope field, so `page`, `page_size` and `has_more` describe that first page.
- Both streams use `DatetimeBasedCursor` on `metric_date` with `step: P1D` and `lookback_window: P2D`.
- The member stream sends `page=1` on its first request and stops when `has_more` is false, not on a short page.

## Staging

- Admit a read only when its distinct members equal the same read's `total` and `truncated` is false, as `claude_team__ai_dev_usage` gates on `total_users`. The per-surface DAU series counts by its own definition, so the gate does not use it.
- `staging.claude_team__ai_assistant_usage` emits `claude_enterprise__ai_assistant_usage`'s columns in the same order, one CTE per surface.
- `tool` `claude`, `source` `claude_team`, `surface` `chat` or `cowork`.
- Chat: `chat_count` to `conversation_count`, `message_count` to `message_count`.
- Cowork: `cowork_session_count` to `session_count`, `cowork_message_count` to `message_count`. The source has no Cowork action, dispatch or skills counter, so those stay NULL.
- Raw row to `surface_metrics_json`.
- Emit a surface row only when one of its counters is above zero and the row has an email and a date.
- `class_ai_assistant_usage.sql` gains `-- depends_on: {{ ref('claude_team__ai_assistant_usage') }}`, so dbt sees the `union_by_tag` dependency.
- `silver/ai/schema.yml`: add `claude_team` to the `source` accepted values and description, and add the model to the class description's list of staging models that gate emission.
- No new column, no warehouse heal. A MINOR `descriptor.yaml` bump per ADR-0015.

## Rules

1. No accepted sort is a total order, since every member ties on a one-day read. Page by 100 and let the gate reject a read that skipped or repeated a member (#3172).
2. Reject a short read whole, per `_airbyte_meta.sync_id`, against the same read's `total` (#3172).
3. The member and `_org` streams keep identical cursors. Store the envelope only on days with member rows (#4296).
4. Read up to today and re-read the revision tail through `lookback_window`. The `ai_usage` source's `revision` in the metric registry stays at least `lookback_window` (#2682).
5. Gate emission on activity, never on seat state.
6. Bound staging increments by extraction time per instance, never by business date (#752, #4297).
7. Treat a 403 as an empty stream. A 403 leaves no read and no envelope, so the gate never sees it. A check like `assert_ai_overage_stream_not_silent` flags an instance that stored no `claude_team_member_activity_org` read in the seven days up to its newest `claude_team_code_metrics_org` read.

## Tests

- Data-path specs: each counter lands on its surface, and a short read never becomes the day's state on either surface.
- `connector_quality` check: reports days the gate held back.
- `connector_quality` check: flags a silent source, as in rule 7.
- Both checks read bronze, so they carry `connector_quality` and `claude-team` and run after each claude-team sync. The install-wide `data_quality` catalog may read only silver and gold.
- `test_claude_team_stream_cursors_agree.py` covers the new pair.

## Open question

How long does the vendor revise a day's counts? If longer than `lookback_window`, raise it and the `ai_usage` source's `revision`.
