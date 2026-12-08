from __future__ import annotations

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "git_code_path_patterns.py"
SPEC = importlib.util.spec_from_file_location("git_code_path_patterns", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
generator = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(generator)


class CodeExtensionsTest(unittest.TestCase):
    def test_only_programming_and_markup_extensions_are_kept_lowercased(self) -> None:
        languages = {
            "Python": {"type": "programming", "extensions": [".py", ".PYW"]},
            "HTML": {"type": "markup", "extensions": [".html"]},
            "JSON": {"type": "data", "extensions": [".json"]},
            "Text": {"type": "prose", "extensions": [".txt"]},
        }

        self.assertEqual(generator.code_extensions(languages), [".html", ".py", ".pyw"])

    def test_notebooks_and_numbered_extensions_are_left_out(self) -> None:
        languages = {
            "Jupyter Notebook": {"type": "markup", "extensions": [".ipynb"]},
            "Roff": {"type": "markup", "extensions": [".1", ".9", ".roff"]},
        }

        self.assertEqual(generator.code_extensions(languages), [".roff"])


class PatternTest(unittest.TestCase):
    def test_a_regex_metacharacter_is_escaped_twice_for_yaml(self) -> None:
        self.assertEqual(generator.pattern(".c++"), "    - '\\\\.c\\\\+\\\\+$'")

    def test_an_extension_with_a_quote_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            generator.pattern(".a'b")


class ReplaceBlockTest(unittest.TestCase):
    def test_the_block_is_replaced_and_its_neighbours_are_kept(self) -> None:
        before = [
            "vars:",
            "  git_vendored_path_patterns:",
            "    - 'x'",
            "",
            "  # old header",
            generator.VAR_LINE,
            "    - 'old'",
            "",
            "  next_var: 1",
        ]

        replaced = generator.replace_block("\n".join(before), ["  # new header", generator.VAR_LINE, "    - 'new'"])

        self.assertEqual(
            replaced.split("\n"),
            [
                "vars:",
                "  git_vendored_path_patterns:",
                "    - 'x'",
                "",
                "  # new header",
                generator.VAR_LINE,
                "    - 'new'",
                "",
                "  next_var: 1",
            ],
        )


class ReadLanguagesTest(unittest.TestCase):
    def test_a_file_that_is_not_the_pinned_languages_yml_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "languages.yml"
            path.write_text("Python:\n  type: programming\n")

            with self.assertRaises(SystemExit) as raised:
                generator.read_languages(path)

        self.assertIn(generator.LINGUIST_VERSION, str(raised.exception))


if __name__ == "__main__":
    unittest.main()
