#!/usr/bin/env python3
"""Tests for tools/check_deny.py.

Every case writes a real deny.toml, a real protected list and real
decision files under a temp directory and runs the gate on that tree, so
the red cases are the gate actually refusing something.

Run: python tools/test_check_deny.py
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
import check_deny  # noqa: E402
import protected_files as pf  # noqa: E402

UNTIL_ID = "RUSTSEC-2026-0206"  # accepted until the fidelity line is integrated
OTHER_ID = "RUSTSEC-2099-0001"  # an id with no such condition

HEAD = """\
[licenses]
allow = ["MIT"]

[bans]
wildcards = "deny"

[sources]
unknown-registry = "deny"

[advisories]
yanked = "deny"
"""


class GateTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = self._tmp.name

    def tearDown(self):
        self._tmp.cleanup()

    def write(self, rel, text):
        path = Path(self.root, *rel.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")

    def deny(self, ignore_lines):
        self.write("deny.toml", HEAD + "ignore = [\n" + ignore_lines + "]\n")

    def protect(self, *paths):
        self.write(pf.LIST_PATH, "".join(p + "\n" for p in paths))

    def record(self, text, name="tool-intake-001-cargo-deny.md"):
        self.write(check_deny.DECISIONS_DIR + "/" + name, text)

    def run_gate(self, github=False):
        """`(exit code, stdout, stderr)` of the gate on the temp tree."""
        out, err = io.StringIO(), io.StringIO()
        env = {"GITHUB_ACTIONS": "true"} if github else {}
        with mock.patch.dict(os.environ, env, clear=False):
            if not github:
                os.environ.pop("GITHUB_ACTIONS", None)
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = check_deny.main(self.root)
        return code, out.getvalue(), err.getvalue()


class NothingAcceptedTestCase(GateTestCase):
    def test_an_empty_ignore_list_passes_and_says_so(self):
        self.deny("")
        code, out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))
        self.assertIn("accepts no advisory and no yanked release", out)

    def test_a_file_without_an_advisories_section_passes(self):
        self.write("deny.toml", '[licenses]\nallow = ["MIT"]\n')
        code, _out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))


class UnreadableFileTestCase(GateTestCase):
    def test_a_missing_file_fails(self):
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("deny.toml is missing", err)

    def test_invalid_toml_fails_and_says_where(self):
        self.write("deny.toml", HEAD + 'ignore = [\n    { id = "X", reason = "y" \n]\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("deny.toml is not valid TOML", err)
        self.assertIn("line", err)

    def test_a_section_written_twice_fails(self):
        # TOML refuses a table defined twice; a hand scan of lines would not.
        self.write("deny.toml", HEAD + "ignore = []\n\n[advisories]\nyanked = \"warn\"\n")
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("not valid TOML", err)


class EntryShapeTestCase(GateTestCase):
    def setUp(self):
        super().setUp()
        self.record(f"Accepted: {OTHER_ID}, and `gone@0.1.0`, a yanked release.\n")

    def test_an_advisory_with_a_reason_and_a_record_is_accepted(self):
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "not reachable from our code" }},\n')
        code, out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))
        self.assertIn(f"deny.toml accepts {OTHER_ID}\n", out)
        self.assertIn("  not reachable from our code\n", out)

    def test_a_yanked_release_with_a_reason_and_a_record_is_accepted(self):
        self.deny('    { crate = "gone@0.1.0", reason = "no replacement published yet" },\n')
        code, out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))
        self.assertIn("deny.toml accepts gone@0.1.0\n", out)

    def test_a_bare_string_is_refused(self):
        self.deny(f'    "{OTHER_ID}",\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("a bare string says no reason", err)

    def test_an_entry_without_a_reason_is_refused(self):
        self.deny(f'    {{ id = "{OTHER_ID}" }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn(f"{OTHER_ID}: no `reason`", err)

    def test_a_blank_reason_is_refused(self):
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "   " }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn(f"{OTHER_ID}: no `reason`", err)

    def test_an_entry_naming_neither_an_advisory_nor_a_crate_is_refused(self):
        self.deny('    { reason = "because" },\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("needs exactly one of `id`", err)

    def test_an_entry_naming_both_is_refused(self):
        self.deny(f'    {{ id = "{OTHER_ID}", crate = "gone@0.1.0", reason = "because" }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("needs exactly one of `id`", err)

    def test_every_broken_entry_is_reported_not_only_the_first(self):
        self.deny(f'    "{OTHER_ID}",\n    {{ id = "{OTHER_ID}" }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertEqual(err.count("error: deny.toml:"), 2)

    def test_an_ignore_that_is_not_a_list_is_refused(self):
        self.write("deny.toml", HEAD + f'ignore = "{OTHER_ID}"\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("ignore is not a list", err)


class OnRecordTestCase(GateTestCase):
    def test_an_accepted_advisory_no_decision_file_names_is_refused(self):
        self.record("This file is about something else.\n")
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "not reachable from our code" }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn(f"{OTHER_ID}: no file under docs/decisions/ names it", err)

    def test_a_missing_decisions_folder_counts_as_not_on_record(self):
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "not reachable from our code" }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("names it", err)

    def test_only_markdown_files_count_as_a_record(self):
        self.record(f"{OTHER_ID}\n", name="notes.txt")
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "not reachable from our code" }},\n')
        code, _out, _err = self.run_gate()
        self.assertEqual(code, 1)

    def test_any_decision_file_may_hold_the_record(self):
        self.record("Nothing here.\n", name="a-first.md")
        self.record(f"Accepted {OTHER_ID}.\n", name="z-last.md")
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "not reachable from our code" }},\n')
        code, _out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))


class UntilIntegrationTestCase(GateTestCase):
    def setUp(self):
        super().setUp()
        self.record(f"Accepted until integration: {UNTIL_ID}. Standing: {OTHER_ID}.\n")
        self.entry = f'    {{ id = "{UNTIL_ID}", reason = "replacing the shaper waits for the integration" }},\n'

    def test_the_real_id_is_one_the_gate_bounds(self):
        self.assertIn(UNTIL_ID, check_deny.UNTIL_INTEGRATION)
        self.assertNotIn(OTHER_ID, check_deny.UNTIL_INTEGRATION)

    def test_it_is_accepted_while_the_protected_list_has_entries(self):
        self.protect("crates/xenon-layout/src/shape.rs")
        self.deny(self.entry)
        code, out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))
        self.assertIn(f"deny.toml accepts {UNTIL_ID} {pf.UNTIL}\n", out)

    def test_it_is_refused_once_the_protected_list_is_empty(self):
        self.protect()
        self.deny(self.entry)
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn(f"{UNTIL_ID}: accepted only {pf.UNTIL}", err)
        self.assertIn("Decide it again", err)

    def test_it_is_refused_once_the_protected_list_is_removed(self):
        self.deny(self.entry)
        code, _out, err = self.run_gate()
        self.assertEqual(code, 1)
        self.assertIn("that list is now empty", err)

    def test_an_id_without_the_condition_outlives_the_protected_list(self):
        self.protect()
        self.deny(f'    {{ id = "{OTHER_ID}", reason = "not reachable from our code" }},\n')
        code, out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))
        self.assertIn(f"deny.toml accepts {OTHER_ID}\n", out)

    def test_an_empty_ignore_list_passes_with_an_empty_protected_list(self):
        self.protect()
        self.deny("")
        code, _out, err = self.run_gate()
        self.assertEqual((code, err), (0, ""))


class NoticeTestCase(GateTestCase):
    def setUp(self):
        super().setUp()
        self.record(f"Accepted until integration: {UNTIL_ID}.\n")
        self.protect("crates/xenon-layout/src/shape.rs")
        self.deny(f'    {{ id = "{UNTIL_ID}", reason = "replacing the shaper waits" }},\n')

    def test_on_github_each_acceptance_is_also_a_notice(self):
        code, out, _err = self.run_gate(github=True)
        self.assertEqual(code, 0)
        self.assertIn(f"::notice::deny.toml accepts {UNTIL_ID} {pf.UNTIL}\n", out)

    def test_elsewhere_it_is_printed_without_the_notice_command(self):
        code, out, _err = self.run_gate()
        self.assertEqual(code, 0)
        self.assertNotIn("::notice::", out)


if __name__ == "__main__":
    unittest.main()
