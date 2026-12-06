#!/usr/bin/env python3
"""Tests for tools/check_fmt.py.

The gate's own logic runs for real; `cargo fmt` is stood in for by a
function that returns what rustfmt 1.9.0 was observed to print in each
case (a list of names on standard output and exit 1 when files differ;
nothing on standard output, messages on standard error and exit 1 when a
file cannot be parsed; nothing at all and exit 0 when everything is
formatted). The repository under test is a temp directory holding only a
protected list.

Run: python tools/test_check_fmt.py
"""
import contextlib
import io
import sys
import tempfile
import types
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_fmt  # noqa: E402
import protected_files  # noqa: E402

ROOT_ON_LINUX = "/home/runner/work/xenon_1/xenon_1"


def rustfmt_says(returncode, stdout="", stderr=""):
    """A stand-in for subprocess.run that records the command it was given."""
    calls = []

    def run(command, **kwargs):
        calls.append((command, kwargs))
        return types.SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)

    run.calls = calls
    return run


class ListedFilesTestCase(unittest.TestCase):
    def test_names_as_rustfmt_prints_them_on_windows(self):
        out = ("\\\\?\\C:\\Code\\wt\\crates\\xenon-core\\src\\text.rs\n"
               "\\\\?\\C:\\Code\\wt\\crates\\xenon-core\\src\\fonts.rs\n")
        self.assertEqual(
            check_fmt.listed_files(out, "C:\\Code\\wt"),
            ["crates/xenon-core/src/fonts.rs", "crates/xenon-core/src/text.rs"],
        )

    def test_names_as_rustfmt_prints_them_on_linux(self):
        out = f"{ROOT_ON_LINUX}/crates/xenon-raster/src/wmf.rs\n"
        self.assertEqual(
            check_fmt.listed_files(out, ROOT_ON_LINUX), ["crates/xenon-raster/src/wmf.rs"]
        )

    def test_a_file_listed_for_two_targets_counts_once(self):
        out = f"{ROOT_ON_LINUX}/crates/a/src/x.rs\n{ROOT_ON_LINUX}/crates/a/src/x.rs\n\n"
        self.assertEqual(check_fmt.listed_files(out, ROOT_ON_LINUX), ["crates/a/src/x.rs"])

    def test_anything_that_is_not_a_rust_file_name_is_refused(self):
        with self.assertRaises(ValueError):
            check_fmt.listed_files("Warning: something else\n", ROOT_ON_LINUX)


class GateTestCase(unittest.TestCase):
    """`main()` against a temp repository whose only content is the list."""

    PROTECTED = ["crates/core/src/render.rs", "crates/core/src/theme.rs"]

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = str(Path(self._tmp.name).resolve())
        self.protect(self.PROTECTED)

    def tearDown(self):
        self._tmp.cleanup()

    def protect(self, paths):
        path = Path(self.root, *protected_files.LIST_PATH.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(p + "\n" for p in paths), encoding="utf-8", newline="\n")

    def listing(self, *rel_paths):
        return "".join(str(Path(self.root, *p.split("/"))) + "\n" for p in rel_paths)

    def gate(self, run, argv=None):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = check_fmt.main(argv, run=run, root=self.root)
        return code, out.getvalue(), err.getvalue()

    def test_it_asks_rustfmt_for_names_only_and_changes_nothing(self):
        run = rustfmt_says(0)
        self.gate(run)
        (command, kwargs), = run.calls
        self.assertEqual(command, ["cargo", "fmt", "--check", "--", "-l"])
        self.assertEqual(kwargs["cwd"], self.root)

    def test_a_formatted_workspace_passes(self):
        code, out, err = self.gate(rustfmt_says(0))
        self.assertEqual((code, err), (0, ""))
        self.assertIn("every file outside the protected list is formatted", out)

    def test_unformatted_protected_files_are_excused_and_named(self):
        code, out, err = self.gate(rustfmt_says(1, self.listing(*self.PROTECTED)))
        self.assertEqual((code, err), (0, ""))
        self.assertIn("2 protected file(s) are not formatted, excused", out)
        for name in self.PROTECTED:
            self.assertIn(name, out)

    def test_an_unformatted_file_outside_the_list_fails(self):
        listing = self.listing("crates/core/src/render.rs", "crates/viewer/src/save.rs")
        code, out, err = self.gate(rustfmt_says(1, listing))
        self.assertEqual(code, 1)
        self.assertIn("not formatted: crates/viewer/src/save.rs", err)
        self.assertNotIn("not formatted: crates/core/src/render.rs", err)
        self.assertNotIn("is formatted", out)

    def test_with_the_list_emptied_the_same_files_fail(self):
        """The excuse ends by itself when the list is emptied."""
        self.protect([])
        code, _out, err = self.gate(rustfmt_says(1, self.listing(*self.PROTECTED)))
        self.assertEqual(code, 1)
        for name in self.PROTECTED:
            self.assertIn(f"not formatted: {name}", err)

    def test_a_file_rustfmt_cannot_parse_fails_whatever_else_is_listed(self):
        """Observed: a syntax error makes rustfmt list nothing for the crate."""
        stderr = "error: this file contains an unclosed delimiter\nError writing files: ...\n"
        code, _out, err = self.gate(rustfmt_says(1, "", stderr))
        self.assertEqual(code, 2)
        self.assertIn("unclosed delimiter", err)
        self.assertIn("nothing was checked", err)

    def test_an_error_beside_a_list_of_protected_files_still_fails(self):
        code, _out, _err = self.gate(
            rustfmt_says(1, self.listing(*self.PROTECTED), "error: could not parse\n")
        )
        self.assertEqual(code, 2)

    def test_a_failure_that_names_no_file_is_not_a_pass(self):
        code, _out, err = self.gate(rustfmt_says(101))
        self.assertEqual(code, 2)
        self.assertIn("without naming a file", err)

    def test_unexpected_output_is_not_a_pass(self):
        code, _out, err = self.gate(rustfmt_says(1, "Diff in somewhere at line 3:\n"))
        self.assertEqual(code, 2)
        self.assertIn("not a Rust file name", err)

    def test_cargo_missing_is_an_environment_error(self):
        def run(command, **kwargs):
            raise FileNotFoundError("cargo")

        code, _out, err = self.gate(run)
        self.assertEqual(code, 2)
        self.assertIn("cannot run", err)

    def test_it_takes_no_option(self):
        run = rustfmt_says(0)
        self.assertEqual(self.gate(run, ["--fix"])[0], 2)
        self.assertEqual(self.gate(run, ["--help"])[0], 0)
        self.assertEqual(run.calls, [])


if __name__ == "__main__":
    unittest.main()
