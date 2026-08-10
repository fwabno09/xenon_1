#!/usr/bin/env python3
"""Tests for tools/check_pr_requirement_id.py --- verifies: DEV-REQ-2 (SPEC-21).

Builds real throwaway git repos under a temp dir (one per test) with real
commits, then exercises `check_pr_requirement_id.check()` (direct function
call) plus, once, the real CLI entry point (subprocess), matching the
sibling DCO test module's approach (tools/test_check_dco.py) so both the
library logic and the actually-invoked command are proven.

Run: python tools/test_check_pr_requirement_id.py
     (or: python -m unittest tools.test_check_pr_requirement_id -v)
"""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_pr_requirement_id as checker  # noqa: E402

SCRIPT = Path(__file__).resolve().parent / "check_pr_requirement_id.py"


def _git(cwd, *args):
    return subprocess.run(
        ["git", *args], cwd=cwd, capture_output=True, text=True, check=True
    )


class RepoTestCase(unittest.TestCase):
    """Common repo scaffolding: an initialized repo with one root commit
    (empty) whose SHA is the exclusive lower bound of every test's range,
    so the root commit's own content never has to matter."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = self._tmp.name
        _git(self.repo, "init", "-q")
        _git(self.repo, "config", "user.name", "Root")
        _git(self.repo, "config", "user.email", "root@example.com")
        _git(self.repo, "commit", "--allow-empty", "-q", "-m", "root")
        self.root = _git(self.repo, "rev-parse", "HEAD").stdout.strip()

    def tearDown(self):
        self._tmp.cleanup()

    def write(self, relpath, content="x\n"):
        p = Path(self.repo) / relpath
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")

    def commit_all(self, message):
        _git(self.repo, "add", "-A")
        _git(self.repo, "commit", "-q", "-m", message)
        return _git(self.repo, "rev-parse", "HEAD").stdout.strip()

    def range_from_root(self, head="HEAD"):
        return "%s..%s" % (self.root, head)


class TestNotApplicableWhenNoEngineFilesTouched(RepoTestCase):
    def test_docs_only_diff_passes_even_with_empty_body(self):
        self.write("docs/PROGRESS.md", "some prose\n")
        self.commit_all("docs: note something")
        ok, reason = checker.check(self.range_from_root(), "", cwd=self.repo)
        self.assertTrue(ok)
        self.assertIn("not applicable", reason)

    def test_test_only_diff_passes_even_with_empty_body(self):
        # crates/*/tests/** is deliberately NOT an engine-behavior path
        # (module docstring): a new regression test for an existing bug
        # cites nothing and must not trip this gate.
        self.write("crates/xenon-core/tests/some_new_test.rs", "// test\n")
        self.commit_all("test: add regression coverage")
        ok, reason = checker.check(self.range_from_root(), "", cwd=self.repo)
        self.assertTrue(ok)
        self.assertIn("not applicable", reason)


class TestEngineDiffRequiresCitationOrAttestation(RepoTestCase):
    def test_engine_src_change_with_no_citation_and_no_attestation_fails(self):
        self.write("crates/xenon-layout/src/fill.rs", "fn a() {}\n")
        self.commit_all("layout: change wrapping behavior")
        ok, reason = checker.check(
            self.range_from_root(), "Just a description, nothing else.", cwd=self.repo
        )
        self.assertFalse(ok)
        self.assertIn("DEV-REQ-2", reason)
        self.assertIn("crates/xenon-layout/src/fill.rs", reason)

    def test_engine_src_change_with_real_req_id_passes(self):
        self.write("crates/xenon-layout/src/fill.rs", "fn a() {}\n")
        self.commit_all("layout: clamp per LR-REQ-31")
        ok, reason = checker.check(
            self.range_from_root(),
            "## Requirement IDs\nImplements/amends: LR-REQ-31\n",
            cwd=self.repo,
        )
        self.assertTrue(ok)
        self.assertIn("cites a requirement", reason)

    def test_engine_src_change_with_attestation_only_passes(self):
        self.write("crates/xenon-layout/src/fill.rs", "fn a() {}\n")
        self.commit_all("layout: pure refactor, no behavior change")
        ok, reason = checker.check(
            self.range_from_root(),
            "## Requirement IDs\nImplements/amends: no-normative-change\n",
            cwd=self.repo,
        )
        self.assertTrue(ok)
        self.assertIn("no-normative-change", reason)


class TestCitationFoundAnywhereInBodyNotJustFirstLine(RepoTestCase):
    def test_req_id_on_a_later_line_of_a_multiline_body_still_passes(self):
        # A checker that only inspected the body's first line (the text
        # analog of only ever reading an already-populated first slot)
        # would wrongly reject this: the citation is on line 4 of 4,
        # everything before it is unrelated prose.
        self.write("crates/xenon-model/src/tree.rs", "fn a() {}\n")
        self.commit_all("model: add a field")
        body = (
            "## What\n"
            "Adds a field to the tree.\n"
            "## Requirement IDs\n"
            "Implements/amends: API-REQ-6\n"
        )
        ok, reason = checker.check(self.range_from_root(), body, cwd=self.repo)
        self.assertTrue(ok)


class TestWholeDiffScannedNotJustFirstFile(RepoTestCase):
    def test_engine_file_that_sorts_after_a_non_engine_file_is_still_caught(self):
        # `git diff --name-only` reports paths in an order this checker
        # must not assume puts the "interesting" file first. A checker
        # that only inspected diff_files(...)[0] would see the non-engine
        # doc file, conclude "not applicable", and wrongly pass a diff
        # that also touches real engine source with no citation.
        self.write("AAA_docs.md", "notes\n")
        self.write("crates/xenon-core/src/engine.rs", "fn a() {}\n")
        self.commit_all("core+docs: two files, one of them engine source")
        files = checker.diff_files(self.range_from_root(), cwd=self.repo)
        self.assertGreaterEqual(len(files), 2)
        self.assertNotEqual(
            files[0],
            "crates/xenon-core/src/engine.rs",
            "test setup assumption broken: engine file must not sort first",
        )
        ok, reason = checker.check(
            self.range_from_root(), "no citation here", cwd=self.repo
        )
        self.assertFalse(ok)
        self.assertIn("crates/xenon-core/src/engine.rs", reason)


class TestLookAlikesDoNotFalselySatisfyTheGate(RepoTestCase):
    def test_unfilled_template_placeholder_does_not_count_as_a_citation(self):
        # The PR template's own unfilled placeholder text
        # ("XX-REQ-n, XX-INV-n, ...") must not be mistaken by the checker
        # for a real citation -- "n" is not a digit, so REQ_ID_RE must not
        # match it. This is the structural analog of the DCO checker's
        # "phrase mention is not a real trailer" case: presence of
        # REQ-ID-*shaped* text is not presence of a REQ ID.
        self.write("crates/xenon-raster/src/paint.rs", "fn a() {}\n")
        self.commit_all("raster: change paint order")
        body = (
            "## Requirement IDs\n"
            "Implements/amends: <!-- XX-REQ-n, XX-INV-n, ... -->\n"
        )
        ok, reason = checker.check(self.range_from_root(), body, cwd=self.repo)
        self.assertFalse(ok)
        self.assertIn("DEV-REQ-2", reason)

    def test_id_shaped_token_with_trailing_uppercase_does_not_match(self):
        # "LR-REQ-31Z" is not a real requirement id grammar (real ids use
        # at most one trailing *lowercase* disambiguator, e.g.
        # ARCH-REQ-17d) -- a naive pattern without the trailing \b would
        # still match the "LR-REQ-31" prefix inside it. Direct regex-level
        # test since this is about REQ_ID_RE's own boundary discipline.
        self.assertIsNone(checker.REQ_ID_RE.search("typo: LR-REQ-31Z"))
        self.assertIsNotNone(checker.REQ_ID_RE.search("real: LR-REQ-31"))

    def test_requ_and_sequence_do_not_false_positive(self):
        self.assertIsNone(checker.REQ_ID_RE.search("see the REQUEST-9 form"))
        self.assertIsNone(checker.REQ_ID_RE.search("AB-SEQUENCE-9"))


class TestSpecTouchLabelSatisfiesTheGate(RepoTestCase):
    def test_label_alone_satisfies_gate_with_no_citation_or_attestation(self):
        self.write("crates/xenon-layout/src/fill.rs", "fn a() {}\n")
        self.commit_all("layout: change wrapping behavior")
        ok, reason = checker.check(
            self.range_from_root(),
            "Just a description, nothing else.",
            cwd=self.repo,
            labels=["spec-touch"],
        )
        self.assertTrue(ok)
        self.assertIn("spec-touch", reason)

    def test_label_not_first_in_list_still_satisfies_gate(self):
        # Order/structure check (standing test-writing discipline): a
        # checker that only inspected labels[0] would wrongly reject this
        # -- the real label is present but not in the first slot.
        self.write("crates/xenon-model/src/tree.rs", "fn a() {}\n")
        self.commit_all("model: add a field")
        ok, reason = checker.check(
            self.range_from_root(),
            "no citation here",
            cwd=self.repo,
            labels=["defect", "good-first", "spec-touch"],
        )
        self.assertTrue(ok)

    def test_label_match_is_case_insensitive(self):
        self.write("crates/xenon-opc/src/reader.rs", "fn a() {}\n")
        self.commit_all("opc: change part resolution")
        ok, _ = checker.check(
            self.range_from_root(),
            "no citation here",
            cwd=self.repo,
            labels=["Spec-Touch"],
        )
        self.assertTrue(ok)

    def test_unrelated_labels_alone_do_not_satisfy_gate(self):
        self.write("crates/xenon-raster/src/paint.rs", "fn a() {}\n")
        self.commit_all("raster: change paint order")
        ok, reason = checker.check(
            self.range_from_root(),
            "no citation here",
            cwd=self.repo,
            labels=["defect", "good-first", "docs-drift"],
        )
        self.assertFalse(ok)
        self.assertIn("DEV-REQ-2", reason)

    def test_labels_none_behaves_identically_to_omitting_the_argument(self):
        # Backward-compatibility check: callers written before the label
        # route existed (or a PR genuinely carrying zero labels) pass
        # `labels=None` (or nothing); this must not change the pre-
        # existing citation/attestation-only behavior.
        self.write("crates/xenon-layout/src/fill.rs", "fn a() {}\n")
        self.commit_all("layout: change wrapping behavior")
        ok_default, reason_default = checker.check(
            self.range_from_root(), "no citation here", cwd=self.repo
        )
        ok_explicit_none, reason_explicit_none = checker.check(
            self.range_from_root(), "no citation here", cwd=self.repo, labels=None
        )
        self.assertEqual(ok_default, ok_explicit_none)
        self.assertEqual(reason_default, reason_explicit_none)
        self.assertFalse(ok_default)

    def test_empty_labels_list_behaves_like_no_labels(self):
        self.write("crates/xenon-layout/src/fill.rs", "fn a() {}\n")
        self.commit_all("layout: change wrapping behavior")
        ok, _ = checker.check(
            self.range_from_root(), "no citation here", cwd=self.repo, labels=[]
        )
        self.assertFalse(ok)


class TestSpecTouchLabelLookAlikesDoNotFalselySatisfy(RepoTestCase):
    def test_label_that_merely_contains_spec_touch_as_a_substring_does_not_match(self):
        # A full label-name equality check, not a substring search --
        # "non-spec-touch" and "spec-touched" are different real labels
        # a repo could plausibly have, and neither certifies the same
        # thing DEV-REQ-2's actual `spec-touch` label does.
        self.write("crates/xenon-core/src/engine.rs", "fn a() {}\n")
        self.commit_all("core: change dispatch")
        ok, reason = checker.check(
            self.range_from_root(),
            "no citation here",
            cwd=self.repo,
            labels=["non-spec-touch", "spec-touched"],
        )
        self.assertFalse(ok)
        self.assertIn("DEV-REQ-2", reason)

    def test_has_spec_touch_label_direct_boundary_check(self):
        self.assertFalse(checker.has_spec_touch_label(["spec-touched"]))
        self.assertFalse(checker.has_spec_touch_label(["non-spec-touch"]))
        self.assertFalse(checker.has_spec_touch_label([]))
        self.assertFalse(checker.has_spec_touch_label(None))
        self.assertTrue(checker.has_spec_touch_label(["spec-touch"]))
        self.assertTrue(checker.has_spec_touch_label(["SPEC-TOUCH"]))
        self.assertTrue(checker.has_spec_touch_label([" spec-touch "]))


class TestCliEntryPoint(RepoTestCase):
    def test_cli_exit_codes_match_the_library(self):
        self.write("crates/xenon-opc/src/reader.rs", "fn a() {}\n")
        self.commit_all("opc: change part resolution")

        with tempfile.TemporaryDirectory() as bodydir:
            good_body = Path(bodydir) / "good.txt"
            good_body.write_text(
                "## Requirement IDs\nImplements/amends: IO-REQ-23\n",
                encoding="utf-8",
            )
            good = subprocess.run(
                [sys.executable, str(SCRIPT), self.range_from_root(), str(good_body)],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
            self.assertEqual(good.returncode, 0, good.stderr)

            bad_body = Path(bodydir) / "bad.txt"
            bad_body.write_text("no citation, no attestation\n", encoding="utf-8")
            bad = subprocess.run(
                [sys.executable, str(SCRIPT), self.range_from_root(), str(bad_body)],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
            self.assertEqual(bad.returncode, 1)
            self.assertIn("DEV-REQ-2", bad.stderr)
            self.assertIn("crates/xenon-opc/src/reader.rs", bad.stderr)

    def test_cli_accepts_optional_labels_file_and_the_label_route_passes(self):
        self.write("crates/xenon-verify/src/report.rs", "fn a() {}\n")
        self.commit_all("verify: change report shape")

        with tempfile.TemporaryDirectory() as bodydir:
            no_citation_body = Path(bodydir) / "body.txt"
            no_citation_body.write_text("no citation, no attestation\n", encoding="utf-8")

            # Without a labels file at all: still fails (pre-existing
            # two-route behavior, proven unchanged by this new argument's
            # mere availability).
            without_labels = subprocess.run(
                [sys.executable, str(SCRIPT), self.range_from_root(), str(no_citation_body)],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
            self.assertEqual(without_labels.returncode, 1)

            # A labels file present but lacking the real label: still fails.
            unrelated_labels = Path(bodydir) / "unrelated_labels.txt"
            unrelated_labels.write_text("defect\ngood-first\n", encoding="utf-8")
            with_unrelated_labels = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    self.range_from_root(),
                    str(no_citation_body),
                    str(unrelated_labels),
                ],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
            self.assertEqual(with_unrelated_labels.returncode, 1)

            # A labels file carrying the real spec-touch label (plus a
            # blank line, proving blank-line tolerance) passes via the
            # third route.
            spec_touch_labels = Path(bodydir) / "spec_touch_labels.txt"
            spec_touch_labels.write_text("defect\n\nspec-touch\n", encoding="utf-8")
            with_spec_touch = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    self.range_from_root(),
                    str(no_citation_body),
                    str(spec_touch_labels),
                ],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
            self.assertEqual(with_spec_touch.returncode, 0, with_spec_touch.stderr)
            self.assertIn("spec-touch", with_spec_touch.stderr)

    def test_cli_missing_labels_file_is_a_usage_error(self):
        self.write("crates/xenon-verify/src/report.rs", "fn a() {}\n")
        self.commit_all("verify: change report shape")
        with tempfile.TemporaryDirectory() as bodydir:
            body = Path(bodydir) / "body.txt"
            body.write_text("IO-REQ-23\n", encoding="utf-8")
            missing_labels = Path(bodydir) / "does_not_exist.txt"
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    self.range_from_root(),
                    str(body),
                    str(missing_labels),
                ],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 2)


if __name__ == "__main__":
    unittest.main()
