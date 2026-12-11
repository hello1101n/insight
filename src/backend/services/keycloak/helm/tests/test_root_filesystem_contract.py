from __future__ import annotations

from theme_harness import SUBCHART, SUBCHART_BASE, keycloak_pod, render

QUARKUS_PATH = "/opt/keycloak/lib/quarkus"
WRITABLE_PATHS = (QUARKUS_PATH, "/opt/keycloak/data", "/tmp")


def test_root_filesystem_is_read_only_and_startup_writes_stay_on_volumes() -> None:
    pod = keycloak_pod(render(SUBCHART, *SUBCHART_BASE))
    (container,) = pod["spec"]["containers"]
    assert container["securityContext"]["readOnlyRootFilesystem"] is True

    mounts = {mount["mountPath"]: mount for mount in container["volumeMounts"]}
    for path in WRITABLE_PATHS:
        assert path in mounts, f"should mount a writable path: {path}"
        assert mounts[path].get("readOnly") is not True, f"should stay writable: {path}"
        volume = next(item for item in pod["spec"]["volumes"] if item["name"] == mounts[path]["name"])
        assert "emptyDir" in volume, f"should use an empty volume: {path}"

    (init,) = pod["spec"]["initContainers"]
    assert init["securityContext"]["readOnlyRootFilesystem"] is True
    assert QUARKUS_PATH not in {mount["mountPath"] for mount in init["volumeMounts"]}
    assert "/opt/keycloak/lib/quarkus/." in init["command"]
    assert mounts[QUARKUS_PATH]["name"] in {mount["name"] for mount in init["volumeMounts"]}
