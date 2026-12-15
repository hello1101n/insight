"""The gateway, the frontend, and the ClickHouse test pod stay above uid 10000.

Trivy KSV-0020 and KSV-0021 flag a user id or a group id at or below 10000.
The image user and the chart user are the same id. Each image has its own id.
"""

from __future__ import annotations

import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# Distinct from 10001, which the other service images already use.
GATEWAY_ID = 10002
FRONTEND_ID = 10003
CLICKHOUSE_ID = 10004

HELM_FLAGS = [
    "--set", "existingSecret=dummy",
    "--set", "signingKeysSecret=dummy",
    "--set", "tlsDiscovery.issuerRef.name=dummy",
    "--set", "issuer=http://idp.invalid",
    "--set", "hostname=http://kc.invalid",
    "--set", "image.repository=ghcr.io/example/image",
    "--set", "image.tag=scan",
    "--set", "oidc.scopes=openid",
]

ID_FIELDS = ("runAsUser", "runAsGroup", "fsGroup")


def _field_values(text: str, field: str) -> list[int]:
    return [int(value) for value in re.findall(rf"{field}:\s*(\d+)", text)]


def _last_user(dockerfile: str) -> str:
    users = re.findall(r"^USER\s+(\S+)\s*$", dockerfile, re.M)
    if not users:
        raise AssertionError("Dockerfile has no USER instruction")
    return users[-1]


def _render(chart: Path) -> str:
    command = ["helm", "template", "scan", str(chart), *HELM_FLAGS]
    completed = subprocess.run(command, check=True, capture_output=True, text=True)
    return completed.stdout


def _service_block(compose: str, name: str) -> str:
    match = re.search(rf"^  {name}:\n(.*?)(?=^  \S|\Z)", compose, re.M | re.S)
    if match is None:
        raise AssertionError(f"compose has no service {name}")
    return match.group(1)


class HighUidTests(unittest.TestCase):
    def test_gateway_image_and_chart_use_one_id_above_10000(self) -> None:
        dockerfile = (ROOT / "src/backend/services/gateway/Dockerfile").read_text()
        chart = (ROOT / "src/backend/services/gateway/helm/templates/deployment.yaml").read_text()
        rendered = _render(ROOT / "src/backend/services/gateway/helm")

        self.assertEqual(_last_user(dockerfile), str(GATEWAY_ID))
        for field in ID_FIELDS:
            self.assertEqual(_field_values(chart, field), [GATEWAY_ID], field)
            self.assertEqual(_field_values(rendered, field), [GATEWAY_ID], field)

    def test_frontend_image_and_chart_use_one_id_above_10000(self) -> None:
        dockerfile = (ROOT / "src/frontend/Dockerfile").read_text()
        chart = (ROOT / "src/frontend/helm/templates/deployment.yaml").read_text()
        rendered = _render(ROOT / "src/frontend/helm")

        self.assertEqual(_last_user(dockerfile), str(FRONTEND_ID))
        for field in ID_FIELDS:
            self.assertEqual(_field_values(chart, field), [FRONTEND_ID], field)
            self.assertEqual(_field_values(rendered, field), [FRONTEND_ID], field)

    def test_clickhouse_test_pod_uses_an_id_above_10000(self) -> None:
        manifest = (
            ROOT / "src/ingestion/reconcile-connectors/tests/live/clickhouse.yaml"
        ).read_text()
        for field in ID_FIELDS:
            self.assertEqual(_field_values(manifest, field), [CLICKHOUSE_ID], field)

    def test_the_three_images_use_different_ids(self) -> None:
        ids = {GATEWAY_ID, FRONTEND_ID, CLICKHOUSE_ID}
        self.assertEqual(len(ids), 3)
        self.assertTrue(all(value > 10000 for value in ids))
        self.assertNotIn(10001, ids)

    def test_compose_does_not_override_the_image_user(self) -> None:
        compose = (ROOT / "docker-compose.yml").read_text()
        for name in ("gateway", "insight-front-ghcr"):
            block = _service_block(compose, name)
            self.assertNotIn("\n    user:", "\n" + block, name)

    def test_comments_name_the_frontend_uid(self) -> None:
        for relative in (
            "dev-compose.sh",
            "docker-compose.yml",
            "deploy/compose/front-ghcr-patch-conf.sh",
        ):
            text = (ROOT / relative).read_text()
            self.assertIn("uid 10003", text, f"{relative} does not name uid 10003")
            self.assertNotIn("uid 101", text, f"{relative} still names uid 101")


if __name__ == "__main__":
    unittest.main()
