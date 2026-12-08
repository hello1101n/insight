"""Write the `git_code_path_patterns` dbt var from GitHub Linguist.

Usage:
    curl -fsSLo languages.yml https://raw.githubusercontent.com/github-linguist/linguist/c09135bc6c34671e03daa576b228b2f8863ab44d/lib/linguist/languages.yml
    python3 scripts/ci/git_code_path_patterns.py languages.yml
    python3 scripts/ci/git_code_path_patterns.py languages.yml --check

Needs PyYAML.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
from pathlib import Path

LINGUIST_VERSION = "v9.8.1"
LANGUAGES_SHA256 = "bd94f41e98cbba24ccd0aa4349fa785a908e0a00dafdca878b14ba3d14f2b0ef"
CODE_TYPES = ("programming", "markup")

EXCLUDED_EXTENSIONS = frozenset({".ipynb", ".1", ".2", ".3", ".4", ".5", ".6", ".7", ".8", ".9"})

REGEX_METACHARACTERS = frozenset(".^$*+?()[]{}|\\-")

DBT_PROJECT = Path(__file__).resolve().parents[2] / "src" / "ingestion" / "dbt" / "dbt_project.yml"
VAR_LINE = "  git_code_path_patterns:"
ITEM_PREFIX = "    - "


def code_extensions(languages: dict) -> list[str]:
    extensions = {
        extension.lower()
        for language in languages.values()
        if language.get("type") in CODE_TYPES
        for extension in language.get("extensions", [])
    }

    return sorted(extensions - EXCLUDED_EXTENSIONS)


def pattern(extension: str) -> str:
    if "'" in extension or not extension.startswith("."):
        raise ValueError(f"unexpected Linguist extension: {extension!r}")

    escaped = "".join("\\\\" + char if char in REGEX_METACHARACTERS else char for char in extension)

    return f"{ITEM_PREFIX}'{escaped}$'"


def block(extensions: list[str]) -> list[str]:
    header = (
        f"  # Written by scripts/ci/git_code_path_patterns.py from GitHub Linguist {LINGUIST_VERSION}. "
        "Change the script, not this list."
    )

    return [header, VAR_LINE, *(pattern(extension) for extension in extensions)]


def replace_block(text: str, new_block: list[str]) -> str:
    lines = text.split("\n")

    start = lines.index(VAR_LINE)
    if lines[start - 1].lstrip().startswith("#"):
        start -= 1

    end = lines.index(VAR_LINE) + 1
    while end < len(lines) and lines[end].startswith(ITEM_PREFIX):
        end += 1

    return "\n".join(lines[:start] + new_block + lines[end:])


def read_languages(path: Path) -> dict:
    content = path.read_bytes()

    if hashlib.sha256(content).hexdigest() != LANGUAGES_SHA256:
        raise SystemExit(
            f"{path} is not the languages.yml of Linguist {LINGUIST_VERSION}; download it from the usage URL"
        )

    import yaml

    return yaml.safe_load(content)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("languages", type=Path, help="Linguist languages.yml from the usage URL")
    parser.add_argument("--check", action="store_true", help="fail if dbt_project.yml is not current")
    args = parser.parse_args()

    current = DBT_PROJECT.read_text()
    updated = replace_block(current, block(code_extensions(read_languages(args.languages))))

    if args.check:
        if updated != current:
            raise SystemExit(f"{DBT_PROJECT} is not current; run this script without --check")
        return 0

    DBT_PROJECT.write_text(updated)

    return 0


if __name__ == "__main__":
    sys.exit(main())
