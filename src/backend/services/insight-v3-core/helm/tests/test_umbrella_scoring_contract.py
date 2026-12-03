"""Umbrella render-contract for the scoring half of insight-v3-core.

The nightly scoring job reads its own Redis setting, so it runs on an install
with metric alerts off. The scoring credential is three settings that only
work together with the mounted key: a token endpoint without the key stops the
pod at start, so the three render only when the key Secret is named.
"""

from __future__ import annotations

from pathlib import Path

from test_umbrella_alerts_contract import TENANT, config_secret, rendered, umbrella  # noqa: F401

PREFIX = "APP__gears__insight_v3_core__config__"
CREDENTIAL = (f"{PREFIX}service_token_endpoint", f"{PREFIX}service_private_key_path", f"{PREFIX}tenant_id")
SERVICE_KEY = {"insightV3Core.serviceKey.secret": "insight-v3-service-key"}


def test_the_nightly_job_gets_the_platform_redis_with_alerts_off(umbrella: Path) -> None:
    docs = rendered(umbrella)
    data = config_secret(docs)
    (analytics,) = [
        doc for doc in docs if doc.get("kind") == "Secret" and doc["metadata"]["name"] == "insight-analytics-config"
    ]

    platform_redis = analytics["stringData"]["APP__gears__analytics__config__redis_url"]
    assert platform_redis.endswith("@redis:6379")
    assert data[f"{PREFIX}scoring_nightly__redis_url"] == platform_redis
    assert f"{PREFIX}alerts__enabled" not in data


def test_a_named_service_key_renders_the_scoring_credential(umbrella: Path) -> None:
    data = config_secret(rendered(umbrella, **SERVICE_KEY))

    assert data[f"{PREFIX}service_token_endpoint"] == (
        "http://contract-test-authenticator.default.svc.cluster.local:8093/internal/token"
    )
    assert data[f"{PREFIX}service_private_key_path"] == "/keys/insight-v3.key.pem"
    assert data[f"{PREFIX}tenant_id"] == TENANT


def test_without_a_service_key_no_scoring_credential_renders(umbrella: Path) -> None:
    data = config_secret(rendered(umbrella))

    assert [key for key in CREDENTIAL if key in data] == []
