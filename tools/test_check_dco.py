#!/usr/bin/env python3
"""Tests for tools/check_dco.py --- verifies: DEV-REQ-9 (SPEC-21).

Builds real throwaway git repos under a temp dir (one per test, via
setUp/tearDown) and exercises `check_dco.check()` (direct function call)
plus, once, the real CLI entry point (`python check_dco.py <range>`) so both
the library logic and the actual invoked command are proven, not just the
former.

Run: python tools/test_check_dco.py
     (or: python -m unittest tools.test_check_dco -v from the repo root)
"""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_dco  # noqa: E402

SCRIPT = Path(__file__).resolve().parent / "check_dco.py"


def _git(cwd, *args):
    return subprocess.run(
        ["git", *args], cwd=cwd, capture_output=True, text=True, check=True
    )


class DcoRepoTestCase(unittest.TestCase):
    """Common repo scaffolding: an initialized repo with one root commit,
    whose SHA every test uses as the exclusive lower bound of its range so
    the root commit's own content never has to matter to the test."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = self._tmp.name
        _git(self.repo, "init", "-q")
        _git(self.repo, "config", "user.name", "Root")
        _git(self.repo, "config", "user.email", "root@example.com")
        _git(
            self.repo,
            "commit",
            "--allow-empty",
            "-q",
            "-m",
            "root\n\nSigned-off-by: Root <root@example.com>",
        )
        self.root = _git(self.repo, "rev-parse", "HEAD").stdout.strip()

    def tearDown(self):
        self._tmp.cleanup()

    def commit(self, message, author="Alice <alice@example.com>"):
        _git(
            self.repo,
            "commit",
            "--allow-empty",
            "-q",
            "-m",
            message,
            "--author",
            author,
        )
        return _git(self.repo, "rev-parse", "HEAD").stdout.strip()

    def range_from_root(self, head="HEAD"):
        return "%s..%s" % (self.root, head)


class TestValidSignoff(DcoRepoTestCase):
    def test_matching_signoff_passes(self):
        self.commit("add feature\n\nSigned-off-by: Alice <alice@example.com>")
        violations = check_dco.check(self.range_from_root(), cwd=self.repo)
        self.assertEqual(violations, [])


class TestMissingSignoff(DcoRepoTestCase):
    def test_no_trailer_at_all_fails(self):
        sha = self.commit("add feature, no trailer at all")
        violations = check_dco.check(self.range_from_root(), cwd=self.repo)
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0][0], sha)
        self.assertIn("missing Signed-off-by trailer", violations[0][2])


class TestMismatchedEmail(DcoRepoTestCase):
    def test_signoff_present_but_wrong_email_fails(self):
        # This is the "overwriting/already-populated" analog for a DCO
        # check: a trailer IS present (not absent), but it certifies a
        # different identity than the commit's own author --- a naive
        # "does the string exist" check would wrongly pass this.
        sha = self.commit(
            "add feature\n\nSigned-off-by: Bob <bob@example.com>",
            author="Alice <alice@example.com>",
        )
        violations = check_dco.check(self.range_from_root(), cwd=self.repo)
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0][0], sha)
        self.assertIn("do not match", violations[0][2])
        self.assertIn("alice@example.com", violations[0][2])


class TestProseMentionIsNotATrailer(DcoRepoTestCase):
    def test_phrase_mention_without_real_trailer_fails(self):
        # Body literally starts a line with "Signed-off-by" (so a naive
        # `"signed-off-by" in body.lower()` substring check would wrongly
        # pass this) but never forms a real "Signed-off-by: Name <email>"
        # trailer. Must still be flagged as missing --- proving the checker
        # parses trailer *structure*, not mere presence of the phrase.
        sha = self.commit(
            "docs: mention DCO\n\n"
            "Signed-off-by convention lives in CONTRIBUTING.md, see there.",
        )
        violations = check_dco.check(self.range_from_root(), cwd=self.repo)
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0][0], sha)
        self.assertIn("missing Signed-off-by trailer", violations[0][2])


class TestMultipleTrailersAnyPositionMatches(DcoRepoTestCase):
    def test_match_in_first_position_among_several_passes(self):
        self.commit(
            "fix\n\n"
            "Signed-off-by: Alice <alice@example.com>\n"
            "Signed-off-by: Charlie <charlie@example.com>"
        )
        violations = check_dco.check(self.range_from_root(), cwd=self.repo)
        self.assertEqual(violations, [])

    def test_match_in_last_position_among_several_still_passes(self):
        # A checker that only inspects matches[0] (the DCO-check analog of
        # only ever looking at an already-populated first slot) would
        # wrongly reject this: the real, matching sign-off is the SECOND
        # trailer line, with an unrelated one first.
        self.commit(
            "fix\n\n"
            "Signed-off-by: Charlie <charlie@example.com>\n"
            "Signed-off-by: Alice <alice@example.com>"
        )
        violations = check_dco.check(self.range_from_root(), cwd=self.repo)
        self.assertEqual(violations, [])


class TestMergeCommitExempted(DcoRepoTestCase):
    def test_merge_commit_without_its_own_signoff_is_not_a_violation(self):
        base_branch = _git(
            self.repo, "rev-parse", "--abbrev-ref", "HEAD"
        ).stdout.strip()
        _git(self.repo, "checkout", "-q", "-b", "feature")
        feature_sha = self.commit(
            "feature work\n\nSigned-off-by: Alice <alice@example.com>"
        )
        _git(self.repo, "checkout", "-q", base_branch)
        base_sha = self.commit(
            "base work\n\nSigned-off-by: Alice <alice@example.com>"
        )
        _git(
            self.repo,
            "merge",
            "--no-ff",
            "-q",
            "-m",
            "Merge branch 'feature'",  # deliberately NO Signed-off-by here
            feature_sha,
        )
        merge_sha = _git(self.repo, "rev-parse", "HEAD").stdout.strip()

        violations = check_dco.check(self.range_from_root(merge_sha), cwd=self.repo)
        self.assertEqual(violations, [])
        # Sanity: the merge commit really is in the walked range and really
        # does have 2 parents, so the empty result is the exemption
        # kicking in, not the merge commit being absent from the range.
        shas = [c[0] for c in check_dco.commits_in_range(
            self.range_from_root(merge_sha), cwd=self.repo
        )]
        self.assertIn(merge_sha, shas)
        self.assertIn(feature_sha, shas)
        self.assertIn(base_sha, shas)


class TestWalksWholeRangeNotJustEndpoints(DcoRepoTestCase):
    def test_bad_commit_in_the_middle_of_a_three_commit_range_is_caught(self):
        good1 = self.commit(
            "good 1\n\nSigned-off-by: Alice <alice@example.com>"
        )
        bad = self.commit("bad, no trailer")
        good2 = self.commit(
            "good 2\n\nSigned-off-by: Alice <alice@example.com>"
        )
        violations = check_dco.check(self.range_from_root(good2), cwd=self.repo)
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0][0], bad)
        # And prove the range really does span all three, in order:
        shas = [c[0] for c in check_dco.commits_in_range(
            self.range_from_root(good2), cwd=self.repo
        )]
        self.assertEqual(shas, [good1, bad, good2])


class TestCliEntryPoint(DcoRepoTestCase):
    def test_cli_exit_codes_and_range_syntax_match_the_library(self):
        self.commit("add feature\n\nSigned-off-by: Alice <alice@example.com>")
        good = subprocess.run(
            [sys.executable, str(SCRIPT), self.range_from_root()],
            cwd=self.repo,
            capture_output=True,
            text=True,
        )
        self.assertEqual(good.returncode, 0, good.stderr)

        bad_sha = self.commit("no trailer at all")
        bad = subprocess.run(
            [sys.executable, str(SCRIPT), self.range_from_root()],
            cwd=self.repo,
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad.returncode, 1)
        self.assertIn(bad_sha[:12], bad.stderr)
        self.assertIn("DEV-REQ-9", bad.stderr)


if __name__ == "__main__":
    unittest.main()
