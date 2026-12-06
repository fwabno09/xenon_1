#!/usr/bin/env python3
"""Tests for tools/protected_files.py.

`load()` runs against real list files written under a temp directory;
`repo_relative()` against the path spellings the gates actually receive
(rustfmt's absolute paths on Windows and on Linux, rustc's relative ones).

Run: python tools/test_protected_files.py
"""
import contextlib
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import protected_files as pf  # noqa: E402


class LoadTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = self._tmp.name

    def tearDown(self):
        self._tmp.cleanup()

    def write_list(self, text):
        path = Path(self.root, *pf.LIST_PATH.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")

    def test_a_missing_list_protects_nothing(self):
        self.assertEqual(pf.load(self.root), frozenset())

    def test_an_empty_list_protects_nothing(self):
        self.write_list("")
        self.assertEqual(pf.load(self.root), frozenset())

    def test_every_listed_path_is_protected(self):
        self.write_list("crates/a/src/x.rs\ntools/test-matrix.csv\n")
        self.assertEqual(
            pf.load(self.root), {"crates/a/src/x.rs", "tools/test-matrix.csv"}
        )

    def test_blank_lines_comments_and_crlf_are_not_paths(self):
        self.write_list("# why these files\r\n\r\ncrates/a/src/x.rs\r\n   \r\n")
        self.assertEqual(pf.load(self.root), {"crates/a/src/x.rs"})


class RepoRelativeTestCase(unittest.TestCase):
    def test_rustfmt_on_windows_prints_a_verbatim_absolute_path(self):
        self.assertEqual(
            pf.repo_relative(
                "\\\\?\\C:\\Code\\Xenon\\wt\\crates\\xenon-core\\src\\render.rs",
                "C:\\Code\\Xenon\\wt",
            ),
            "crates/xenon-core/src/render.rs",
        )

    def test_a_windows_drive_and_folder_compare_without_case(self):
        self.assertEqual(
            pf.repo_relative("c:\\code\\xenon\\WT\\crates\\a.rs", "C:\\Code\\Xenon\\wt"),
            "crates/a.rs",
        )

    def test_rustfmt_on_linux_prints_a_plain_absolute_path(self):
        self.assertEqual(
            pf.repo_relative(
                "/home/runner/work/xenon_1/xenon_1/crates/xenon-raster/src/wmf.rs",
                "/home/runner/work/xenon_1/xenon_1",
            ),
            "crates/xenon-raster/src/wmf.rs",
        )

    def test_a_linux_path_compares_with_case(self):
        path = "/home/runner/work/Xenon/crates/a.rs"
        self.assertEqual(pf.repo_relative(path, "/home/runner/work/xenon"), path)

    def test_rustc_prints_a_relative_path_with_the_platforms_separator(self):
        self.assertEqual(
            pf.repo_relative("crates\\xenon-model\\src\\lift.rs", "C:\\Code\\Xenon\\wt"),
            "crates/xenon-model/src/lift.rs",
        )
        self.assertEqual(
            pf.repo_relative("./crates/xenon-model/src/lift.rs", "/work/repo"),
            "crates/xenon-model/src/lift.rs",
        )

    def test_a_path_outside_the_repository_is_left_absolute(self):
        self.assertEqual(
            pf.repo_relative("/home/runner/.cargo/registry/src/x/lib.rs", "/work/repo"),
            "/home/runner/.cargo/registry/src/x/lib.rs",
        )

    def test_a_sibling_folder_with_the_same_prefix_is_outside(self):
        self.assertEqual(
            pf.repo_relative("/work/repo2/crates/a.rs", "/work/repo"),
            "/work/repo2/crates/a.rs",
        )


class NoticeTestCase(unittest.TestCase):
    def notice(self, env, *args):
        out = io.StringIO()
        with mock.patch.dict(os.environ, env, clear=False), contextlib.redirect_stdout(out):
            if "GITHUB_ACTIONS" not in env:
                os.environ.pop("GITHUB_ACTIONS", None)
            pf.notice(*args)
        return out.getvalue().splitlines()

    def test_away_from_github_it_is_plain_text(self):
        self.assertEqual(
            self.notice({}, "3 files excused", ["a.rs", "b.rs"]),
            ["3 files excused", "  a.rs", "  b.rs"],
        )

    def test_on_github_actions_the_message_is_also_raised_as_a_notice(self):
        lines = self.notice({"GITHUB_ACTIONS": "true"}, "3 files excused", ["a.rs"])
        self.assertEqual(lines, ["3 files excused", "  a.rs", "::notice::3 files excused"])

    def test_the_notice_escapes_what_a_workflow_command_reserves(self):
        lines = self.notice({"GITHUB_ACTIONS": "true"}, "50% of\nit")
        self.assertEqual(lines[-1], "::notice::50%25 of%0Ait")


if __name__ == "__main__":
    unittest.main()
