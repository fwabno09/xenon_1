#!/usr/bin/env python3
"""Tests for tools/check_clippy.py.

The gate's own logic runs for real; `cargo clippy` is stood in for by a
function that returns JSON lines of the shape cargo 1.97.1 was observed to
print with `--message-format=json` (one `compiler-message` record per
diagnostic and per target, `compiler-artifact` records in between, one
`build-finished` record at the end). The repository under test is a temp
directory holding only a protected list.

Run: python tools/test_check_clippy.py
"""
import contextlib
import io
import json
import sys
import tempfile
import types
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_clippy  # noqa: E402
import protected_files  # noqa: E402


def diagnostic(file, line, lint, text, level="warning", column=5, target="lib"):
    """One `compiler-message` record, as cargo prints it."""
    spans = [] if file is None else [
        {"file_name": file, "line_start": line, "column_start": column, "is_primary": True},
        {"file_name": "somewhere/else.rs", "line_start": 1, "column_start": 1, "is_primary": False},
    ]
    return json.dumps({
        "reason": "compiler-message",
        "package_id": "path+file:///repo/crates/x#0.1.0",
        "target": {"kind": [target], "name": "x"},
        "message": {
            "$message_type": "diagnostic",
            "level": level,
            "code": {"code": lint, "explanation": None} if lint else None,
            "message": text,
            "spans": spans,
            "children": [],
            "rendered": f"{level}: {text}\n  --> {file}:{line}:{column}\n",
        },
    })


ARTIFACT = json.dumps({"reason": "compiler-artifact", "target": {"name": "x"}, "fresh": True})
FINISHED = json.dumps({"reason": "build-finished", "success": True})


def cargo_says(returncode, *records):
    def run(command, **kwargs):
        run.calls.append((command, kwargs))
        return types.SimpleNamespace(returncode=returncode, stdout="\n".join(records) + "\n")

    run.calls = []
    return run


class FindingsTestCase(unittest.TestCase):
    def test_a_warning_carries_its_file_place_and_lint(self):
        out = "\n".join([ARTIFACT, diagnostic("crates/a/src/x.rs", 12, "dead_code", "unused"), FINISHED])
        (f,) = check_clippy.findings(out, "/repo")
        self.assertEqual(
            (f.file, f.line, f.column, f.lint, f.level, f.message),
            ("crates/a/src/x.rs", 12, 5, "dead_code", "warning", "unused"),
        )

    def test_rustc_on_windows_names_files_with_backslashes(self):
        out = diagnostic("crates\\a\\src\\x.rs", 3, "clippy::question_mark", "use ?")
        (f,) = check_clippy.findings(out, "C:\\repo")
        self.assertEqual(f.file, "crates/a/src/x.rs")

    def test_one_diagnostic_reported_for_two_targets_is_one_finding(self):
        """A library is compiled once as `lib` and once for its unit tests."""
        out = "\n".join([
            diagnostic("crates/a/src/x.rs", 12, "dead_code", "unused", target="lib"),
            diagnostic("crates/a/src/x.rs", 12, "dead_code", "unused", target="test"),
            diagnostic("crates/a/src/x.rs", 40, "dead_code", "unused"),
        ])
        self.assertEqual([f.line for f in check_clippy.findings(out, "/repo")], [12, 40])

    def test_notes_and_help_are_not_findings(self):
        out = "\n".join([
            diagnostic("crates/a/src/x.rs", 1, None, "see here", level="note"),
            diagnostic("crates/a/src/x.rs", 1, None, "try this", level="help"),
        ])
        self.assertEqual(check_clippy.findings(out, "/repo"), [])

    def test_rustcs_closing_counts_are_not_findings(self):
        out = "\n".join([
            diagnostic(None, 0, None, "3 warnings emitted"),
            diagnostic(None, 0, None, "1 warning emitted"),
            diagnostic(None, 0, None, "aborting due to 2 previous errors", level="error"),
        ])
        self.assertEqual(check_clippy.findings(out, "/repo"), [])

    def test_a_diagnostic_without_a_place_is_kept_and_belongs_to_no_file(self):
        out = diagnostic(None, 0, "unused_crate_dependencies", "extern crate `x` is unused")
        (f,) = check_clippy.findings(out, "/repo")
        self.assertEqual((f.file, f.level), ("", "warning"))

    def test_lines_that_are_not_cargo_records_are_skipped(self):
        out = "warning: something cargo printed\n{not json\n" + ARTIFACT
        self.assertEqual(check_clippy.findings(out, "/repo"), [])


class SplitTestCase(unittest.TestCase):
    PROTECTED = frozenset({"crates/core/src/render.rs"})

    def split(self, *records):
        found = check_clippy.findings("\n".join(records), "/repo")
        failing, excused = check_clippy.split(found, self.PROTECTED)
        return [f.file for f in failing], [f.file for f in excused]

    def test_a_warning_in_a_protected_file_is_excused(self):
        self.assertEqual(
            self.split(diagnostic("crates/core/src/render.rs", 9, "clippy::type_complexity", "t")),
            ([], ["crates/core/src/render.rs"]),
        )

    def test_a_warning_anywhere_else_fails(self):
        self.assertEqual(
            self.split(diagnostic("crates/viewer/src/save.rs", 9, "unused_variables", "t")),
            (["crates/viewer/src/save.rs"], []),
        )

    def test_an_error_in_a_protected_file_is_never_excused(self):
        self.assertEqual(
            self.split(diagnostic("crates/core/src/render.rs", 9, "clippy::unwrap_used", "t", level="error")),
            (["crates/core/src/render.rs"], []),
        )

    def test_a_warning_with_no_file_fails(self):
        self.assertEqual(self.split(diagnostic(None, 0, "some_lint", "crate-wide")), ([""], []))


class GateTestCase(unittest.TestCase):
    """`main()` against a temp repository whose only content is the list."""

    PROTECTED = "crates/core/src/render.rs"
    EXCUSED = diagnostic(PROTECTED, 9, "clippy::type_complexity", "very complex type")
    OUTSIDE = diagnostic("crates/viewer/src/save.rs", 4, "unused_variables", "unused variable: `x`")

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = self._tmp.name
        self.protect([self.PROTECTED])

    def tearDown(self):
        self._tmp.cleanup()

    def protect(self, paths):
        path = Path(self.root, *protected_files.LIST_PATH.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(p + "\n" for p in paths), encoding="utf-8", newline="\n")

    def gate(self, run, argv=None):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = check_clippy.main(argv, run=run, root=self.root)
        return code, out.getvalue(), err.getvalue()

    def test_it_runs_clippy_over_every_target_without_stopping_at_a_warning(self):
        run = cargo_says(0, FINISHED)
        self.gate(run)
        (command, kwargs), = run.calls
        self.assertEqual(command[:2], ["cargo", "clippy"])
        for flag in ("--workspace", "--all-targets", "--locked", "--message-format=json"):
            self.assertIn(flag, command)
        self.assertNotIn("-D", command)
        self.assertEqual(kwargs["cwd"], self.root)

    def test_a_clean_workspace_passes(self):
        code, out, err = self.gate(cargo_says(0, ARTIFACT, FINISHED))
        self.assertEqual((code, err), (0, ""))
        self.assertIn("no finding outside the protected list", out)

    def test_warnings_in_protected_files_are_excused_and_counted(self):
        code, out, err = self.gate(cargo_says(0, self.EXCUSED, FINISHED))
        self.assertEqual((code, err), (0, ""))
        self.assertIn("1 warning(s) in 1 protected file(s), excused", out)
        self.assertIn(f"1 in {self.PROTECTED}", out)
        self.assertIn("1 of clippy::type_complexity", out)

    def test_a_warning_outside_the_list_fails_and_is_shown_as_rustc_renders_it(self):
        code, out, err = self.gate(cargo_says(0, self.EXCUSED, self.OUTSIDE, FINISHED))
        self.assertEqual(code, 1)
        self.assertIn("warning: unused variable: `x`", err)
        self.assertIn("--> crates/viewer/src/save.rs:4:5", err)
        self.assertIn("1 finding(s) outside the protected list", err)
        self.assertNotIn("very complex type", err)
        self.assertNotIn("no finding outside", out)

    def test_with_the_list_emptied_the_same_warning_fails(self):
        """The excuse ends by itself when the list is emptied."""
        self.protect([])
        code, _out, err = self.gate(cargo_says(0, self.EXCUSED, FINISHED))
        self.assertEqual(code, 1)
        self.assertIn("very complex type", err)

    def test_cargo_failing_is_never_a_pass(self):
        """A crate that does not compile: cargo exits 101."""
        code, out, err = self.gate(cargo_says(101, self.EXCUSED))
        self.assertEqual(code, 1)
        self.assertIn("cargo clippy failed (exit 101)", err)
        self.assertNotIn("no finding outside", out)

    def test_cargo_missing_is_an_environment_error(self):
        def run(command, **kwargs):
            raise FileNotFoundError("cargo")

        code, _out, err = self.gate(run)
        self.assertEqual(code, 2)
        self.assertIn("cannot run", err)

    def test_it_takes_no_option(self):
        run = cargo_says(0, FINISHED)
        self.assertEqual(self.gate(run, ["--fix"])[0], 2)
        self.assertEqual(self.gate(run, ["-h"])[0], 0)
        self.assertEqual(run.calls, [])


if __name__ == "__main__":
    unittest.main()
