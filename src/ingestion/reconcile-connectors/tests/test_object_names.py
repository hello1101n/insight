"""The sync CronWorkflow name of an instance, and the rename to it.

`testdata/object-names.json` holds the vectors that reconcile and the
connectors service both read. A change to one copy of the rule fails here or in
the Rust test `workflow_names_match_the_vectors_reconcile_shares`.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest
import yaml
from reconcile_inputs import cron_workflow_name

ROOT = Path(__file__).resolve().parents[1]
ARGO = ROOT / "lib" / "argo.sh"
VECTORS = json.loads((ROOT / "testdata" / "object-names.json").read_text(encoding="utf-8"))
TENANT = VECTORS[0]["tenant"]


def _bash(script: str, *args: str, **env: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", "-c", f'source "{ARGO}"\n{script}', "argo-test", *args],
        env={
            **{key: value for key, value in os.environ.items() if not key.startswith("CONNECTOR_SCHEDULES_DB_")},
            "INSIGHT_NAMESPACE": "example",
            "ARGO_SERVICE_ACCOUNT": "example-reconcile",
            "ARGO_INSTANCE_ID": "",
            "PATH": f"{Path(sys.executable).parent}{os.pathsep}{os.environ['PATH']}",
            **env,
        },
        capture_output=True,
        text=True,
        check=False,
    )


@pytest.mark.parametrize("vector", VECTORS, ids=[vector["case"] for vector in VECTORS])
def test_reconcile_names_each_instance_as_the_shared_vectors_say(vector: dict[str, str | None]) -> None:
    result = _bash('argo_cron_workflow_name "$@"', vector["connector"], vector["tenant"], vector["source_id"])

    if vector["cron_workflow"] is None:
        assert result.returncode == 1, result.stdout
        assert "Argo accepts at most 52" in result.stderr
    else:
        assert result.returncode == 0, result.stderr
        assert result.stdout == vector["cron_workflow"]
        assert cron_workflow_name(vector["connector"], vector["tenant"], vector["source_id"]) == result.stdout


def test_the_vectors_that_collided_under_the_tenant_prefix_rule_give_distinct_names() -> None:
    names = [vector["cron_workflow"] for vector in VECTORS if vector["cron_workflow"] is not None]

    assert len(set(names)) == len(names), names


def test_two_instances_that_render_one_name_are_refused() -> None:
    result = _bash(
        'argo_instance_key() { printf 0000000000; }\nargo_assert_distinct_cron_names "$@"',
        "jira",
        TENANT,
        "main",
        "second",
    )

    assert result.returncode == 1
    assert "both name their CronWorkflow jira-0000000000-sync" in result.stderr


def test_main_and_a_source_id_that_repeats_the_connector_pass_the_guard() -> None:
    result = _bash('argo_assert_distinct_cron_names "$@"', "jira", TENANT, "main", "jira-main")

    assert result.returncode == 0, result.stderr


class TestRename:
    """A fake cluster that keeps the CronWorkflows reconcile applies and deletes."""

    @pytest.fixture(autouse=True)
    def _cluster(self, tmp_path: Path) -> None:
        self.store = tmp_path / "cronworkflows"
        self.store.mkdir()
        #: One file per Workflow: `<cron-workflow label> <owner, or -> <completed>`.
        self.workflows = tmp_path / "workflows"
        self.workflows.mkdir()
        kubectl = tmp_path / "bin" / "kubectl"
        kubectl.parent.mkdir()
        kubectl.write_text(
            f"""#!/usr/bin/env bash
set -euo pipefail
store={self.store}
workflows={self.workflows}
case "$*" in
  'apply -f -')
    manifest="$(cat)"
    name="$(printf '%s' "$manifest" | python3 -c 'import sys, yaml; print(yaml.safe_load(sys.stdin)["metadata"]["name"])')"
    printf '%s' "$manifest" > "$store/$name"
    printf 'cronworkflow.argoproj.io/%s configured\\n' "$name" ;;
  *' get cronworkflow.argoproj.io/'*' --ignore-not-found -o name')
    name="${{4#cronworkflow.argoproj.io/}}"
    [[ ! -f "$store/$name" ]] || printf 'cronworkflow.argoproj.io/%s\\n' "$name" ;;
  *' delete workflows.argoproj.io -l workflows.argoproj.io/cron-workflow='*',workflows.argoproj.io/completed=true')
    selected="${{6#workflows.argoproj.io/cron-workflow=}}"
    for workflow in "$workflows"/*; do
      [[ -f "$workflow" ]] || continue
      read -r label _ completed < "$workflow"
      [[ "$label" != "${{selected%%,*}}" || "$completed" != true ]] || rm "$workflow"
    done ;;
  *' delete cronworkflow.argoproj.io/'*)
    name="${{4#cronworkflow.argoproj.io/}}"
    [[ -f "$store/$name" ]] || exit 0
    rm "$store/$name"
    printf 'cronworkflow.argoproj.io "%s" deleted\\n' "$name"
    # The garbage collector: the default cascade deletes the dependents, an orphan delete frees them.
    for workflow in "$workflows"/*; do
      [[ -f "$workflow" ]] || continue
      read -r label owner completed < "$workflow"
      [[ "$owner" == "$name" ]] || continue
      if [[ "$*" == *' --cascade=orphan'* ]]; then printf '%s - %s\\n' "$label" "$completed" > "$workflow"; else rm "$workflow"; fi
    done ;;
  *) printf 'unexpected kubectl call: %s\\n' "$*" >&2; exit 1 ;;
esac
""",
            encoding="utf-8",
        )
        kubectl.chmod(0o755)
        self.path = f"{kubectl.parent}{os.pathsep}{Path(sys.executable).parent}{os.pathsep}{os.environ['PATH']}"

    def _seed(self, *names: str) -> None:
        for name in names:
            (self.store / name).write_text("kind: CronWorkflow\n", encoding="utf-8")

    def _seed_workflow(self, name: str, cron_workflow: str, *, completed: bool) -> None:
        """A Workflow that the CronWorkflow started, with an owner reference to it."""
        (self.workflows / name).write_text(f"{cron_workflow} {cron_workflow} {str(completed).lower()}\n")

    def _apply(self, source_id: str) -> subprocess.CompletedProcess[str]:
        return _bash(
            'argo_apply_cronworkflow "$@"',
            "jira",
            f"jira-{source_id}-{TENANT}-conn",
            "0 4 * * *",
            TENANT,
            source_id,
            "",
            "descriptor",
            PATH=self.path,
        )

    def test_an_instance_ends_with_exactly_one_sync_cronworkflow_named_by_its_key(self) -> None:
        self._seed("jira-main-0f6b3c2e-sync", f"jira-{TENANT}-sync", "jira-0f6b3c2e-sync")

        for _ in range(2):
            result = self._apply("main")
            assert result.returncode == 0, result.stderr

        assert sorted(path.name for path in self.store.iterdir()) == ["jira-9df6d4da4e-sync"]
        labels = yaml.safe_load((self.store / "jira-9df6d4da4e-sync").read_text())["metadata"]["labels"]
        assert {key: labels[key] for key in labels if key.startswith("insight.cyberfabric.com/")} == {
            "insight.cyberfabric.com/tenant": TENANT,
            "insight.cyberfabric.com/connector": "jira",
            "insight.cyberfabric.com/source-id": "main",
        }

    def test_a_sync_that_runs_during_the_rename_finishes(self) -> None:
        """The default cascade deletes every Workflow of a deleted CronWorkflow,
        and so stops a sync that runs. The completed Workflows go as before."""
        self._seed("jira-main-0f6b3c2e-sync")
        self._seed_workflow("running", "jira-main-0f6b3c2e-sync", completed=False)
        self._seed_workflow("finished", "jira-main-0f6b3c2e-sync", completed=True)
        self._seed_workflow("of-a-sibling", "jira-second-0f6b3c2e-sync", completed=True)

        result = self._apply("main")

        assert result.returncode == 0, result.stderr
        assert sorted(path.name for path in self.store.iterdir()) == ["jira-9df6d4da4e-sync"]
        assert sorted(path.name for path in self.workflows.iterdir()) == ["of-a-sibling", "running"]

    def test_the_rename_of_one_instance_leaves_its_sibling_alone(self) -> None:
        sibling = cron_workflow_name("jira", TENANT, "second")
        self._seed("jira-main-0f6b3c2e-sync", "jira-second-0f6b3c2e-sync", sibling)

        result = self._apply("main")

        assert result.returncode == 0, result.stderr
        assert sorted(path.name for path in self.store.iterdir()) == sorted(
            ["jira-9df6d4da4e-sync", "jira-second-0f6b3c2e-sync", sibling]
        )

    def test_removing_an_instance_deletes_its_current_and_its_former_name(self) -> None:
        sibling = cron_workflow_name("jira", TENANT, "second")
        self._seed("jira-main-0f6b3c2e-sync", "jira-9df6d4da4e-sync", sibling)

        result = _bash('argo_delete_instance_cronworkflow "$@"', "jira", TENANT, "main", PATH=self.path)

        assert result.returncode == 0, result.stderr
        assert sorted(path.name for path in self.store.iterdir()) == [sibling]
