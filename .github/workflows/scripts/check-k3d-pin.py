#!/usr/bin/env python3
"""Check the k3d pin in the functional K3s workflow.

The check reads K3D_VERSION and K3D_SHA256 from the workflow.
It rejects a curl or wget pipe into a shell.
It downloads the release binary and checksums.txt.
The pin must match both files.
"""

from __future__ import annotations

import hashlib
import re
import socket
import sys
import unittest
import urllib.request
from http.client import HTTPResponse
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
WORKFLOWS = REPO / ".github" / "workflows"
WORKFLOW = WORKFLOWS / "functional-k3s.yml"
ASSET = "k3d-linux-amd64"
DOWNLOAD = (
    "https://github.com/k3d-io/k3d/releases/download/${K3D_VERSION}/" + ASSET
)
MAX_BYTES = 40 * 1024 * 1024
VERSION_RE = re.compile(r"^  K3D_VERSION: (\S+)\s*$", re.MULTILINE)
SHA_RE = re.compile(r"^  K3D_SHA256: ([0-9a-f]{64})\s*$", re.MULTILINE)
PIPE_RE = re.compile(
    r"\b(?:curl|wget)\b[^\n|]*\|[^\n|]*\b(?:bash|sh|python3?|ruby|perl)\b"
)


class PinError(Exception):
    """The k3d pin does not meet the check."""


def unfold(text: str) -> str:
    return text.replace("\\\r\n", "").replace("\\\n", "")


def pipe_hits(text: str) -> list[str]:
    hits: list[str] = []
    for number, line in enumerate(unfold(text).splitlines(), start=1):
        if PIPE_RE.search(line):
            hits.append(f"line {number}")
    return hits


def workflow_files() -> list[Path]:
    files = [
        path
        for path in WORKFLOWS.rglob("*")
        if path.is_file() and path.suffix in {".yml", ".yaml", ".sh"}
    ]
    return sorted(files)


def require_no_pipe(paths: list[Path]) -> None:
    hits: list[str] = []
    for path in paths:
        for hit in pipe_hits(path.read_text()):
            hits.append(f"{path.relative_to(REPO)} {hit}")
    if hits:
        joined = ", ".join(hits)
        raise PinError(f"A workflow pipes curl or wget into a shell. {joined}")


def read_pin(text: str) -> tuple[str, str]:
    versions = VERSION_RE.findall(text)
    digests = SHA_RE.findall(text)
    if len(versions) != 1 or len(digests) != 1:
        raise PinError("The workflow must set one K3D_VERSION and one K3D_SHA256.")
    if DOWNLOAD not in text or "${K3D_SHA256}" not in text or "sha256sum -c -" not in text:
        raise PinError("The k3d install step does not check the pinned sha256.")
    return versions[0], digests[0]


def digest_for_asset(checksums: str) -> str:
    found: list[str] = []
    for line in checksums.splitlines():
        parts = line.split()
        if len(parts) != 2:
            continue
        digest, name = parts
        if name != ASSET and not name.endswith("/" + ASSET):
            continue
        if re.fullmatch(r"[0-9a-f]{64}", digest) is None:
            raise PinError("The checksum line for k3d-linux-amd64 is not a sha256 digest.")
        found.append(digest)
    if len(found) != 1:
        raise PinError("checksums.txt does not contain one k3d-linux-amd64 line.")
    return found[0]


def require_same_digest(pinned: str, published: str, binary: str) -> None:
    if pinned != published:
        raise PinError(
            "The pinned digest does not match checksums.txt. "
            f"pinned={pinned} published={published}"
        )
    if pinned != binary:
        raise PinError(
            "The pinned digest does not match the release binary. "
            f"pinned={pinned} binary={binary}"
        )


def require_release_urls(version: str, source: str) -> None:
    if re.fullmatch(r"v\d+\.\d+\.\d+", version) is None:
        raise PinError("K3D_VERSION is not a release tag.")
    prefix = f"https://github.com/k3d-io/k3d/releases/download/{version}/"
    checksums = f'"{prefix}checksums.txt"'
    binary = f'"{prefix}{ASSET}"'
    if source.count(checksums) != 1 or source.count(binary) != 1:
        raise PinError("The release URLs in this check do not use K3D_VERSION.")


def read_limited(response: HTTPResponse) -> bytes:
    data = response.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise PinError("The download is larger than 40 MB.")
    if not data:
        raise PinError("The download is empty.")
    return data


def fetch_checksums() -> bytes:
    # SAFETY: this argument stays a string literal. A computed URL matches the dynamic urllib rule.
    with urllib.request.urlopen(
        "https://github.com/k3d-io/k3d/releases/download/v5.9.0/checksums.txt"
    ) as response:
        return read_limited(response)


def fetch_binary() -> bytes:
    with urllib.request.urlopen(
        "https://github.com/k3d-io/k3d/releases/download/v5.9.0/k3d-linux-amd64"
    ) as response:
        return read_limited(response)


def check_release(version: str, pinned: str) -> None:
    require_release_urls(version, Path(__file__).read_text())
    socket.setdefaulttimeout(60)
    published = digest_for_asset(fetch_checksums().decode())
    binary = hashlib.sha256(fetch_binary()).hexdigest()
    require_same_digest(pinned, published, binary)


def check_repository() -> str:
    require_no_pipe(workflow_files())
    version, pinned = read_pin(WORKFLOW.read_text())
    check_release(version, pinned)
    return version


class PinTests(unittest.TestCase):
    def test_a_pipe_from_curl_into_a_shell_is_rejected(self) -> None:
        samples = (
            'curl -fsSL "$url" | bash\n',
            'curl -fsSL "$url" | sh\n',
            'wget -qO- "$url" | bash\n',
            'curl -fsSL "$url" | sudo bash\n',
            'curl -fsSL "$url" \\\n  | TAG="$version" bash\n',
            'curl -fsSL "$url" | python3 -\n',
        )
        for sample in samples:
            with self.subTest(sample=sample):
                self.assertTrue(pipe_hits(sample), f"should reject: {sample!r}")

    def test_a_checksum_pipe_is_not_a_shell_pipe(self) -> None:
        sample = "printf '%s  %s\\n' \"$digest\" /tmp/k3d | sha256sum -c -\n"
        self.assertEqual(pipe_hits(sample), [], f"should allow: {sample!r}")

    def test_different_digests_are_rejected(self) -> None:
        pinned = "a" * 64
        other = "b" * 64
        cases = (
            (pinned, other, pinned),
            (pinned, pinned, other),
            (pinned, other, other),
        )
        for case in cases:
            with self.subTest(case=case):
                with self.assertRaises(PinError):
                    require_same_digest(*case)

    def test_one_published_line_is_required(self) -> None:
        digest = "a" * 64
        self.assertEqual(digest_for_asset(f"{digest}  _dist/{ASSET}\n"), digest)
        for sample in ("", f"{digest}  other\n", f"{digest}  {ASSET}\n{digest}  _dist/{ASSET}\n"):
            with self.subTest(sample=sample), self.assertRaises(PinError):
                digest_for_asset(sample)

    def test_the_install_step_must_check_the_pinned_digest(self) -> None:
        digest = "a" * 64
        good = (
            "env:\n"
            "  K3D_VERSION: v5.9.0\n"
            f"  K3D_SHA256: {digest}\n"
            f'  curl -fsSL -o /tmp/k3d "{DOWNLOAD}"\n'
            "  printf '%s  %s\\n' \"${K3D_SHA256}\" /tmp/k3d | sha256sum -c -\n"
        )
        self.assertEqual(read_pin(good), ("v5.9.0", digest))
        for sample in (
            good.replace("sha256sum -c -", "true"),
            good.replace(DOWNLOAD, "https://example.invalid/k3d"),
            good.replace(f"  K3D_SHA256: {digest}\n", ""),
        ):
            with self.subTest(sample=sample), self.assertRaises(PinError):
                read_pin(sample)

    def test_release_urls_must_use_the_workflow_version(self) -> None:
        source = Path(__file__).read_text()
        version, _digest = read_pin(WORKFLOW.read_text())
        require_release_urls(version, source)
        for bad in ("v0.0.1", "latest", version + " "):
            with self.subTest(version=bad), self.assertRaises(PinError):
                require_release_urls(bad, source)

    def test_the_committed_workflows_do_not_pipe_into_a_shell(self) -> None:
        require_no_pipe(workflow_files())
        version, digest = read_pin(WORKFLOW.read_text())
        require_release_urls(version, Path(__file__).read_text())
        self.assertEqual(len(digest), 64)


def main() -> None:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(PinTests)
    result = unittest.TextTestRunner(verbosity=1).run(suite)
    if not result.wasSuccessful():
        raise SystemExit(1)
    try:
        version = check_repository()
    except PinError as error:
        print(error, file=sys.stderr)
        raise SystemExit(1) from None
    print(f"k3d pin matches the {version} release.")


if __name__ == "__main__":
    main()
