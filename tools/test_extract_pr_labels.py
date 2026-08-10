#!/usr/bin/env python3
"""Tests for tools/extract_pr_labels.py --- verifies: DEV-REQ-2 (SPEC-21,
spec-touch label route).

Exercises `extract()` (direct function call) plus the CLI entry point
(subprocess), matching the sibling checker test modules' approach
(tools/test_check_dco.py, tools/test_check_pr_requirement_id.py).

Run: python tools/test_extract_pr_labels.py
     (or: python -m unittest tools.test_extract_pr_labels -v)
"""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import extract_pr_labels as extractor  # noqa: E402

SCRIPT = Path(__file__).resolve().parent / "extract_pr_labels.py"


class TestExtractPure(unittest.TestCase):
    def test_empty_array_gives_empty_list(self):
        self.assertEqual(extractor.extract("[]"), [])

    def test_empty_string_gives_empty_list(self):
        # A wholly-empty env var (GitHub Actions' toJson() of an empty
        # array actually yields the literal text "[]", but this parser
        # must not depend on that -- an empty/never-set string is the same
        # "no labels" signal, not an error.
        self.assertEqual(extractor.extract(""), [])

    def test_null_gives_empty_list(self):
        self.assertEqual(extractor.extract("null"), [])

    def test_single_label_name_extracted(self):
        payload = json.dumps([{"name": "spec-touch", "color": "abcdef"}])
        self.assertEqual(extractor.extract(payload), ["spec-touch"])

    def test_multiple_labels_preserve_array_order(self):
        # Order/structure check (this project's standing test-writing
        # discipline): a naive implementation that sorted or reversed the
        # names, or only ever returned the first entry, would still pass a
        # single-label test but fail this one.
        payload = json.dumps(
            [{"name": "defect"}, {"name": "spec-touch"}, {"name": "docs-drift"}]
        )
        self.assertEqual(
            extractor.extract(payload), ["defect", "spec-touch", "docs-drift"]
        )

    def test_malformed_json_gives_empty_list_not_a_crash(self):
        self.assertEqual(extractor.extract("{not valid json"), [])

    def test_non_array_top_level_gives_empty_list(self):
        # A bare label object (not wrapped in an array) is not the shape
        # GitHub's own `labels` field ever takes, but this function must
        # degrade safely rather than raise or silently unwrap it.
        self.assertEqual(extractor.extract(json.dumps({"name": "spec-touch"})), [])

    def test_label_object_missing_name_field_is_skipped_not_fatal(self):
        payload = json.dumps([{"color": "abcdef"}, {"name": "spec-touch"}])
        self.assertEqual(extractor.extract(payload), ["spec-touch"])

    def test_non_object_array_entry_is_skipped_not_fatal(self):
        payload = json.dumps(["not-an-object", {"name": "spec-touch"}, 42])
        self.assertEqual(extractor.extract(payload), ["spec-touch"])


class TestCliEntryPoint(unittest.TestCase):
    def test_cli_writes_one_label_per_line(self):
        with tempfile.TemporaryDirectory() as d:
            in_path = Path(d) / "labels.json"
            out_path = Path(d) / "labels.txt"
            in_path.write_text(
                json.dumps([{"name": "spec-touch"}, {"name": "defect"}]),
                encoding="utf-8",
            )
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(in_path), str(out_path)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                out_path.read_text(encoding="utf-8"), "spec-touch\ndefect\n"
            )

    def test_cli_empty_array_writes_empty_file(self):
        with tempfile.TemporaryDirectory() as d:
            in_path = Path(d) / "labels.json"
            out_path = Path(d) / "labels.txt"
            in_path.write_text("[]", encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(in_path), str(out_path)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(out_path.read_text(encoding="utf-8"), "")

    def test_cli_overwrites_preexisting_out_file_not_appends(self):
        # Overwrite-of-existing-value check (this project's standing test-
        # writing discipline): $RUNNER_TEMP is not guaranteed pristine on a
        # real runner across steps/retries, so a stale label list left
        # over from an earlier write must not leak into this run's output
        # by accident (e.g. an implementation that opened the file in
        # append mode).
        with tempfile.TemporaryDirectory() as d:
            in_path = Path(d) / "labels.json"
            out_path = Path(d) / "labels.txt"
            out_path.write_text("stale-label-from-a-previous-run\n", encoding="utf-8")
            in_path.write_text(json.dumps([{"name": "spec-touch"}]), encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(in_path), str(out_path)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(out_path.read_text(encoding="utf-8"), "spec-touch\n")

    def test_cli_missing_input_file_is_a_usage_error_not_a_silent_pass(self):
        with tempfile.TemporaryDirectory() as d:
            missing_in = Path(d) / "does_not_exist.json"
            out_path = Path(d) / "labels.txt"
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(missing_in), str(out_path)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 2)
            self.assertFalse(out_path.exists())


if __name__ == "__main__":
    unittest.main()
