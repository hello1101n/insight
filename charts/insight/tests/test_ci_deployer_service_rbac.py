from __future__ import annotations

import subprocess
from pathlib import Path

import yaml

CHART = Path(__file__).resolve().parents[1]
RBAC = CHART.parents[1] / "deploy/gitops/environments/test-stand/ci-deployer-rbac.yaml"
WRITE_VERBS = {"update", "patch", "delete"}


def test_ci_deployer_can_write_every_rendered_service() -> None:
    subprocess.run(["helm", "dependency", "build", str(CHART), "--skip-refresh"], check=True, capture_output=True)
    result = subprocess.run(
        [
            "helm",
            "template",
            "insight",
            str(CHART),
            "--namespace",
            "insight",
            "-f",
            str(CHART / "tests/values.yaml"),
            "--set",
            "global.insightV3Core.deploy=true",
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    rendered = sorted(
        doc["metadata"]["name"]
        for doc in yaml.safe_load_all(result.stdout)
        if doc and doc.get("kind") == "Service"
    )
    assert rendered, "the umbrella rendered no Service"

    core = next(
        doc
        for doc in yaml.safe_load_all(RBAC.read_text())
        if doc and doc.get("kind") == "Role" and doc["metadata"]["name"] == "ci-deployer-core"
    )
    service_rules = [rule for rule in core["rules"] if "services" in rule["resources"]]
    named = [rule for rule in service_rules if "resourceNames" in rule]
    open_rules = [rule for rule in service_rules if "resourceNames" not in rule]

    assert len(named) == 1, named
    assert len(open_rules) == 1, open_rules
    assert set(named[0]["verbs"]) == WRITE_VERBS
    assert set(named[0]["resources"]) == {"services"}
    missing = sorted(set(rendered) - set(named[0]["resourceNames"]))
    assert not missing, f"should name every rendered Service: {missing}"
    assert set(open_rules[0]["verbs"]) == {"get", "list", "watch", "create"}
    assert not WRITE_VERBS & set(open_rules[0]["verbs"])
