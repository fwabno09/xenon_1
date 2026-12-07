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


TEMPLATE_PATH = (
    Path(__file__).resolve().parent.parent / ".github" / "PULL_REQUEST_TEMPLATE.md"
)

# The line of the template a contributor is asked to fill in.
PLACEHOLDER_LINE = "Implements/amends: <!-- XX-REQ-n, XX-INV-n, ... -->"

# What GitHub put in front of the template when pull request 1 was opened
# from a branch of one commit: the body of that commit's message, on one
# line, and a blank line.
PREFILLED_LEAD = (
    "A throwaway change for a trial pull request. Two of the workflow's "
    "jobs run only on a pull request and have never run. This adds one "
    "comment line to crates/xenon-xml/src/lib.rs so that both have "
    "something to check. The pull request is closed, not merged, and this "
    "branch is deleted.\n\n"
)


def template_text():
    """The repository's own pull request template, with LF line ends."""
    return TEMPLATE_PATH.read_text(encoding="utf-8").replace("\r\n", "\n")


def as_github_stores(text):
    """`text` with the line ends GitHub stores for a description typed into
    its web form. Its API returned the description of pull request 1 of
    fwabno09/xenon_1 (2026-12-06) with 73 line ends, every one of them
    CRLF."""
    return text.replace("\r\n", "\n").replace("\n", "\r\n")


class EngineChangeCase(RepoTestCase):
    """A repo whose range touches one engine-behavior file, so the gate
    applies and the verdict depends on the description alone."""

    def setUp(self):
        super().setUp()
        self.write("crates/xenon-xml/src/lib.rs", "// one comment line\n")
        self.commit_all("xml: one comment line")

    def verdict(self, body, labels=None):
        return checker.check(
            self.range_from_root(), body, cwd=self.repo, labels=labels
        )

    def assert_refused(self, body):
        ok, reason = self.verdict(body)
        self.assertFalse(ok, "accepted, with: %s" % reason)
        self.assertIn("DEV-REQ-2", reason)
        return reason

    def assert_accepted(self, body):
        ok, reason = self.verdict(body)
        self.assertTrue(ok, reason)
        return reason


class TestUntouchedTemplateDoesNotSatisfyTheGate(EngineChangeCase):
    """Run 47717143965 on GitHub (2026-12-06) passed this job for a
    description nobody had filled in: GitHub's own pre-filled text. The
    template names ids in its instructions and in its other sections, and
    spells out the attestation token; the gate read all of it as if the
    contributor had written it. SPEC-21's template section says the
    opposite: "CI blocks merge if empty"."""

    def test_the_template_is_the_trap_this_class_is_about(self):
        # Guards the tests below against passing for the wrong reason: the
        # template must still have the placeholder line they edit, ids
        # inside its comments, ids in other sections, and the token.
        template = template_text()
        self.assertEqual(template.count(PLACEHOLDER_LINE), 1)
        self.assertIsNotNone(checker.REQ_ID_RE.search(template))
        self.assertIsNotNone(checker.ATTESTATION_RE.search(template))
        without_comments = checker.visible_text(template)
        self.assertIsNotNone(
            checker.REQ_ID_RE.search(without_comments),
            "the template no longer names an id outside its comments; the "
            "section rule is then untested by the real file",
        )
        self.assertIsNone(checker.ATTESTATION_RE.search(without_comments))

    def test_the_template_as_stored_is_refused(self):
        reason = self.assert_refused(template_text())
        self.assertIn("Requirement IDs", reason)

    def test_what_github_prefills_is_refused(self):
        # The commit's message, a blank line, the template; CRLF line ends.
        self.assert_refused(as_github_stores(PREFILLED_LEAD + template_text()))

    def test_ticking_boxes_elsewhere_does_not_fill_in_the_section(self):
        ticked = template_text().replace("- [ ]", "- [x]")
        self.assertNotEqual(ticked, template_text())
        self.assert_refused(as_github_stores(ticked))

    def test_an_id_written_on_the_placeholder_line_is_accepted(self):
        for line in (
            "Implements/amends: IO-REQ-23",
            "Implements/amends: IO-REQ-23 <!-- XX-REQ-n, XX-INV-n, ... -->",
        ):
            filled = template_text().replace(PLACEHOLDER_LINE, line)
            for body in (filled, as_github_stores(filled)):
                reason = self.assert_accepted(body)
                self.assertIn("cites a requirement", reason)

    def test_the_attestation_written_on_the_placeholder_line_is_accepted(self):
        filled = template_text().replace(
            PLACEHOLDER_LINE, "Implements/amends: no-normative-change"
        )
        for body in (filled, as_github_stores(filled)):
            reason = self.assert_accepted(body)
            self.assertIn("no-normative-change", reason)

    def test_the_label_still_satisfies_an_untouched_template(self):
        ok, reason = self.verdict(
            as_github_stores(template_text()), labels=["spec-touch"]
        )
        self.assertTrue(ok, reason)
        self.assertIn("spec-touch", reason)


class TestHtmlCommentsDoNotCount(EngineChangeCase):
    def test_an_id_inside_a_comment_is_not_a_citation(self):
        self.assert_refused("Fixes the clamp. <!-- LR-REQ-12 -->\n")

    def test_the_attestation_inside_a_comment_is_not_an_attestation(self):
        self.assert_refused("Refactor. <!-- write no-normative-change here -->\n")

    def test_a_comment_over_several_lines_is_set_aside_whole(self):
        self.assert_refused("Text.\n<!-- first line\nLR-REQ-12\nlast line -->\nMore.\n")
        self.assert_refused("Text.\r\n<!-- first\r\nno-normative-change\r\n-->\r\n")

    def test_text_beside_a_comment_still_counts(self):
        self.assert_accepted("<!-- which id? --> LR-REQ-12 <!-- thanks -->\n")
        self.assert_accepted("<!-- a --><!-- b -->no-normative-change\n")

    def test_a_comment_that_never_closes_hides_what_follows(self):
        # The gate reads nothing after an opening `<!--` that has no `-->`.
        # It errs on the side of refusing: the author closes the comment.
        self.assert_refused("Text.\n<!-- forgot to close\nLR-REQ-12\n")
        self.assert_accepted("LR-REQ-12\n<!-- forgot to close\n")

    def test_visible_text_keeps_everything_outside_comments(self):
        self.assertEqual(checker.visible_text("a<!-- x -->b"), "a b")
        self.assertEqual(checker.visible_text("a\r\nb\rc\n"), "a\nb\nc\n")
        self.assertEqual(checker.visible_text("no comment here"), "no comment here")
        self.assertEqual(checker.visible_text(""), "")


class TestOnlyTheRequirementIdsSectionCounts(EngineChangeCase):
    def test_an_id_under_another_heading_does_not_fill_in_the_section(self):
        body = (
            "## What\nClamps the bullet size per LR-REQ-12.\n\n"
            "## Requirement IDs\nImplements/amends:\n\n"
            "## Tests\n- [x] covered (DEV-REQ-3)\n"
        )
        for text in (body, as_github_stores(body)):
            reason = self.assert_refused(text)
            self.assertIn("Requirement IDs", reason)

    def test_the_attestation_under_another_heading_does_not_count(self):
        self.assert_refused(
            "## What\nA no-normative-change refactor.\n## Requirement IDs\n\n## Tests\n"
        )

    def test_the_section_is_read_to_the_end_when_it_is_the_last_one(self):
        self.assert_accepted("## What\nText.\n## Requirement IDs\nLR-REQ-12")
        self.assert_accepted("## What\nText.\r\n## Requirement IDs\r\nLR-REQ-12\r\n")

    def test_a_smaller_heading_inside_the_section_belongs_to_it(self):
        self.assert_accepted(
            "## Requirement IDs\n### Amended\nLR-REQ-12\n## Tests\nnone\n"
        )

    def test_the_section_ends_at_the_next_heading_of_its_own_size(self):
        self.assert_refused("## Requirement IDs\n\n## Tests\nLR-REQ-12\n")
        self.assert_refused("### Requirement IDs\n\n## Tests\nLR-REQ-12\n")

    def test_the_heading_is_recognised_in_the_forms_people_type(self):
        for heading in (
            "## Requirement IDs",
            "# Requirement IDs",
            "### requirement ids",
            "## Requirement IDs ##",
            "## Requirement IDs:",
            "## **Requirement IDs**",
            "## Requirement ID",
            "   ## Requirement IDs   ",
            "## Requirement IDs (DEV-REQ-2)",
        ):
            # `# Tests` ends a section of any size, so in the first body the
            # id lies outside the section and in the second inside it.
            self.assert_refused("%s\n\n# Tests\nLR-REQ-12\n" % heading)
            self.assert_accepted("# What\nText.\n%s\nLR-REQ-12\n# Tests\n" % heading)

    def test_any_section_with_that_heading_may_carry_the_citation(self):
        self.assert_accepted(
            "## Requirement IDs\n\n## Tests\nnone\n## Requirement IDs\nLR-REQ-12\n"
        )

    def test_a_description_without_the_heading_is_read_whole(self):
        # DEV-REQ-2 asks for the ids "in its description"; the section is
        # the template's place for them, not a second requirement.
        reason = self.assert_accepted("Clamps the bullet size per LR-REQ-12.\n")
        self.assertNotIn("Requirement IDs", reason)
        self.assert_accepted("#12 follow-up: no-normative-change\n")
        reason = self.assert_refused("Clamps the bullet size.\n")
        self.assertNotIn("section", reason)

    def test_a_line_that_only_looks_like_the_heading_is_not_one(self):
        # No `#` marker, or no space after it: plain text, so the
        # description has no such section and is read whole.
        self.assert_accepted("Requirement IDs\n\nSee LR-REQ-12.\n")
        self.assert_accepted("##Requirement IDs\n\n## Tests\nLR-REQ-12\n")


class TestOnlyThePullRequestsOwnChangesCount(RepoTestCase):
    """Runs 47725187889 and 47725694273 on GitHub (2026-12-07) handed the
    script a range whose base was `main`'s tip and whose head was a branch
    cut from the commit before it. `git diff BASE..HEAD` lists what differs
    between two commits, so the script read the five files `main` had
    changed since as if the pull request had changed them. What counts is
    what the branch changed since it left its base."""

    def branch_behind_its_base(self, branch_file, base_file):
        """A branch cut from the root with one commit, touching
        `branch_file`, and a base branch that has gained one commit since,
        touching `base_file`. Returns the range BASE..HEAD."""
        base_branch = _git(self.repo, "rev-parse", "--abbrev-ref", "HEAD").stdout.strip()
        _git(self.repo, "checkout", "-q", "-b", "feature")
        self.write(branch_file, "the pull request's change\n")
        head = self.commit_all("the pull request's commit")
        _git(self.repo, "checkout", "-q", base_branch)
        self.write(base_file, "what the base branch changed meanwhile\n")
        base = self.commit_all("a later commit on the base branch")
        return "%s..%s" % (base, head)

    def test_the_bases_engine_change_is_not_charged_to_a_docs_only_branch(self):
        rev_range = self.branch_behind_its_base(
            "docs/guide.md", "crates/xenon-xml/src/lib.rs"
        )
        self.assertEqual(
            checker.diff_files(rev_range, cwd=self.repo), ["docs/guide.md"]
        )
        ok, reason = checker.check(rev_range, "", cwd=self.repo)
        self.assertTrue(ok, reason)
        self.assertIn("not applicable", reason)

    def test_a_branch_behind_its_base_answers_for_its_own_engine_change(self):
        rev_range = self.branch_behind_its_base(
            "crates/xenon-raster/src/paint.rs", "crates/xenon-xml/src/lib.rs"
        )
        self.assertEqual(
            checker.engine_behavior_paths(rev_range, cwd=self.repo),
            ["crates/xenon-raster/src/paint.rs"],
        )
        ok, reason = checker.check(rev_range, "", cwd=self.repo)
        self.assertFalse(ok, reason)
        self.assertIn("1 engine-behavior file(s)", reason)
        self.assertIn("crates/xenon-raster/src/paint.rs", reason)
        self.assertNotIn("crates/xenon-xml/src/lib.rs", reason)

    def test_two_dots_and_three_dots_name_the_same_two_commits(self):
        rev_range = self.branch_behind_its_base(
            "docs/guide.md", "crates/xenon-xml/src/lib.rs"
        )
        three_dots = rev_range.replace("..", "...")
        self.assertNotEqual(three_dots, rev_range)
        self.assertEqual(
            checker.split_range(three_dots), checker.split_range(rev_range)
        )
        self.assertEqual(
            checker.diff_files(three_dots, cwd=self.repo), ["docs/guide.md"]
        )

    def test_a_file_moved_out_of_src_is_a_change_to_src(self):
        # git lists a rename under its new path only, unless told not to
        # pair the removal with the addition.
        self.write(
            "crates/xenon-xml/src/old.rs", "pub fn answer() -> u32 {\n    41\n}\n" * 12
        )
        before = self.commit_all("an engine file")
        moved = Path(self.repo) / "attic" / "old.rs"
        moved.parent.mkdir()
        (Path(self.repo) / "crates" / "xenon-xml" / "src" / "old.rs").rename(moved)
        after = self.commit_all("move it out of the crate")
        rev_range = "%s..%s" % (before, after)
        self.assertEqual(
            sorted(checker.diff_files(rev_range, cwd=self.repo)),
            ["attic/old.rs", "crates/xenon-xml/src/old.rs"],
        )
        ok, reason = checker.check(rev_range, "", cwd=self.repo)
        self.assertFalse(ok, reason)
        self.assertIn("crates/xenon-xml/src/old.rs", reason)

    def test_a_range_has_to_name_two_commits(self):
        self.assertEqual(checker.split_range("a..b"), ("a", "b"))
        self.assertEqual(checker.split_range("a...b"), ("a", "b"))
        for not_a_range in ("HEAD", "..HEAD", "HEAD..", "...", " .. ", ""):
            with self.assertRaises(ValueError, msg=repr(not_a_range)):
                checker.split_range(not_a_range)


class TestCliEntryPoint(RepoTestCase):
    def test_cli_refuses_the_untouched_template_and_says_where_it_looked(self):
        self.write("crates/xenon-opc/src/reader.rs", "fn a() {}\n")
        self.commit_all("opc: change part resolution")
        with tempfile.TemporaryDirectory() as bodydir:
            body = Path(bodydir) / "body.txt"
            # Bytes, as the workflow's `printf '%s' "$PR_BODY"` writes them.
            body.write_bytes(as_github_stores(template_text()).encode("utf-8"))
            result = subprocess.run(
                [sys.executable, str(SCRIPT), self.range_from_root(), str(body)],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Requirement IDs", result.stderr)
        self.assertIn("HTML comment", result.stderr)
        self.assertIn("crates/xenon-opc/src/reader.rs", result.stderr)

    def test_cli_accepts_the_template_once_its_section_is_filled_in(self):
        self.write("crates/xenon-opc/src/reader.rs", "fn a() {}\n")
        self.commit_all("opc: change part resolution")
        filled = template_text().replace(
            PLACEHOLDER_LINE, "Implements/amends: IO-REQ-23"
        )
        with tempfile.TemporaryDirectory() as bodydir:
            body = Path(bodydir) / "body.txt"
            body.write_bytes(as_github_stores(filled).encode("utf-8"))
            result = subprocess.run(
                [sys.executable, str(SCRIPT), self.range_from_root(), str(body)],
                cwd=self.repo,
                capture_output=True,
                text=True,
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Requirement IDs", result.stderr)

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

    def test_cli_one_revision_alone_is_a_usage_error_not_a_pass(self):
        # `git diff HEAD` compares HEAD with the working tree and lists
        # nothing here; taken as the pull request's diff that would read
        # "no engine file touched", whatever the commit changed.
        self.write("crates/xenon-verify/src/report.rs", "fn a() {}\n")
        self.commit_all("verify: change report shape")
        with tempfile.TemporaryDirectory() as bodydir:
            body = Path(bodydir) / "body.txt"
            body.write_text("no citation, no attestation\n", encoding="utf-8")
            for not_a_range in ("HEAD", "..HEAD"):
                result = subprocess.run(
                    [sys.executable, str(SCRIPT), not_a_range, str(body)],
                    cwd=self.repo,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("BASE..HEAD", result.stderr)


if __name__ == "__main__":
    unittest.main()
