from __future__ import annotations

import json
import os
from contextlib import ExitStack
from datetime import date, timedelta
from pathlib import Path

import httpx
import pytest
from insight_stand import ApiClient, Manifest, PersonaSession, v3_path
from insight_stand.stand import parse_env_file

from .scoring_admin import scoring_admin

pytestmark = [
    pytest.mark.requires_custom_catalogue,
    pytest.mark.requires_seed("admin_operator", "dev_lead"),
]

DATASETS = v3_path("/v1/datasets/example_lines")
METRICS = v3_path("/v1/metrics")
CONFIG = v3_path("/v1/scoring/config")
RUNS = v3_path("/v1/scoring/runs")
RECORDS = v3_path("/v1/scoring/records")
NOTE = "Example lines row"


def _slow(session: PersonaSession) -> ApiClient:
    return ApiClient(
        base_url=session.client.base_url,
        session=session.client.session,
        timeout_s=180.0,
    )


def _clickhouse(sql: str) -> str:
    path = os.environ.get("INSIGHT_STAND_ENV_FILE", "")
    assert path, "INSIGHT_STAND_ENV_FILE names the stand env file"
    values = parse_env_file(Path(path))
    port = values["CLICKHOUSE_HTTP_PORT"]
    user = values["CLICKHOUSE_USER"]
    password = values["CLICKHOUSE_PASSWORD"]
    response = httpx.post(
        f"http://localhost:{port}/",
        params={"user": user, "password": password},
        content=sql.encode(),
        timeout=30.0,
    )
    assert response.status_code == 200, f"{response.status_code} {response.text[:400]}"
    return response.text


def _dataset_tables() -> list[str]:
    return _clickhouse(
        "SELECT name FROM system.tables "
        "WHERE database = 'insight_datasets' AND startsWith(name, 'ds_example_lines_')"
    ).split()


def _write_line(table: str, author: str, day: str) -> None:
    raw = (
        json.dumps(
            {
                "occurred_at": f"{day}T10:00:00Z",
                "author": author,
                "lines": 12,
                "title": NOTE,
            },
            separators=(",", ":"),
        )
        .replace("\\", "\\\\")
        .replace("'", "\\'")
    )
    _clickhouse(
        "INSERT INTO insight_datasets."
        f"{table} (id, table_name, raw_data, received_at) VALUES "
        f"(generateUUIDv4(), 'example_lines', '{raw}', now64(3))"
    )


def _day_before(day: str) -> str:
    return (date.fromisoformat(day) - timedelta(days=1)).isoformat()


def _remove_dataset(operator: ApiClient) -> None:
    removed = operator.delete(DATASETS)
    assert removed.status_code in (204, 404), removed.text[:400]
    assert _dataset_tables() == []


def _delete_metric(operator: ApiClient, metric_id: str) -> None:
    deleted = operator.delete(v3_path(f"/v1/metrics/{metric_id}"))
    assert deleted.status_code == 204, deleted.text[:400]


def _put_back(operator: ApiClient, formula: dict) -> None:
    restored = operator.put(CONFIG, json_body=formula)
    assert restored.status_code == 200, restored.text[:300]
    published = operator.post(RUNS, json_body={})
    assert published.status_code == 200, published.text[:300]


def _dataset() -> dict:
    return {
        "title": "Example lines",
        "description": "Synthetic lines for one person.",
        "fields": [
            {
                "name": "occurred_at",
                "path": "occurred_at",
                "type": "datetime",
                "role": "time",
                "default_clock": True,
            },
            {"name": "author", "path": "author", "type": "string", "person": "email"},
            {"name": "lines", "path": "lines", "type": "int"},
            {"name": "title", "path": "title", "type": "string"},
        ],
    }


def _metric() -> dict:
    return {
        "dataset": "example_lines",
        "time": {"field": "occurred_at"},
        "fields": [
            {"field": "author", "type": "string", "as_name": "author"},
            {"field": "lines", "type": "int", "agg": "sum", "as_name": "lines"},
            {"field": "title", "type": "string", "as_name": "title"},
        ],
        "group_by": ["author", "title"],
    }


@pytest.mark.reliability
def test_a_personal_metric_record_is_read_from_clickhouse(
    admin_operator_session: PersonaSession,
    lead_session: PersonaSession,
    stand_manifest: Manifest,
) -> None:
    del stand_manifest
    operator = _slow(admin_operator_session)
    admin = scoring_admin(admin_operator_session)

    with ExitStack() as restore:
        restore.callback(_remove_dataset, operator)
        declared = operator.put(DATASETS, json_body=_dataset())
        assert declared.status_code == 200, declared.text[:400]
        ready = operator.get(DATASETS)
        assert ready.status_code == 200, ready.text[:400]

        tables = _dataset_tables()
        assert len(tables) == 1, tables

        created = operator.post(METRICS, json_body={"name": "Example lines", "body": _metric()})
        assert created.status_code == 201, created.text[:400]
        metric_id = created.json()["id"]
        restore.callback(_delete_metric, operator, metric_id)

        admin.call(
            "make_metric_personal",
            {
                "metric": metric_id,
                "settings": {
                    "person_field": "author",
                    "value_field": "lines",
                    "unit": "lines",
                    "format": "number",
                    "direction": "higher_is_better",
                    "description": "Lines in the example.",
                },
            },
        )
        admin.call("share_metric", {"metric": metric_id, "grantee": "everyone"})
        restore.callback(admin.call, "unshare_metric", {"metric": metric_id, "grantee": "everyone"})

        current = operator.get(CONFIG)
        assert current.status_code == 200, current.text[:400]
        document = current.json()["config"]
        restore.callback(_put_back, operator, json.loads(json.dumps(document)))
        entry = document["pillars"][0]["metrics"][0]
        formula_metric = entry["metric_id"]
        entry["source"] = {"kind": "personal", "metric_id": metric_id}
        saved = operator.put(CONFIG, json_body=document)
        assert saved.status_code == 200, saved.text[:400]
        published = operator.post(RUNS, json_body={})
        assert published.status_code == 200, published.text[:400]
        day = _day_before(published.json()["to"])
        _write_line(tables[0], lead_session.email, day)

        page = lead_session.client.get(
            RECORDS,
            params={"person": lead_session.person.uuid, "metric": formula_metric},
        )
        assert page.status_code == 200, page.text[:400]
        assert set(page.json()) == {"records", "next_cursor"}, page.text[:600]
        rows = page.json()["records"]
        match = [row for row in rows if row["title"] == NOTE and row["date"] == day]
        assert match, page.text[:600]

        found = lead_session.client.get(
            RECORDS,
            params={
                "person": lead_session.person.uuid,
                "metric": formula_metric,
                "q": NOTE.upper(),
            },
        )
        assert found.status_code == 200, found.text[:400]
        titles = {row["title"] for row in found.json()["records"]}
        assert titles == {NOTE}, found.text[:600]

        nothing = lead_session.client.get(
            RECORDS,
            params={
                "person": lead_session.person.uuid,
                "metric": formula_metric,
                "q": "no such text",
            },
        )
        assert nothing.status_code == 200, nothing.text[:400]
        assert nothing.json() == {"records": [], "next_cursor": None}, nothing.text[:600]
