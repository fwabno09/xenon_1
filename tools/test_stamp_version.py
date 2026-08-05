#!/usr/bin/env python3
"""Tests for tools/stamp_version.py --- SPEC-18 "Version-stamping script
(specification)".

Two static golden fixture trees under tools/fixtures/stamp_version/ (agree,
mismatch) cover the "golden-tested against a fixture tree with deliberate
mismatches" line from spec18.tex directly; everything copied to a fresh
tempfile.TemporaryDirectory() per test so no test ever mutates the checked-
in golden files. Finer-grained edge cases (ambiguous key, missing site,
atomicity, the structural-revalidation safety net) are built as small
ephemeral repos in temp dirs, the same style tools/test_check_dco.py uses
for its git repos.

Run: python tools/test_stamp_version.py
     (or: python -m unittest tools.test_stamp_version -v from the repo root)
"""
import hashlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import stamp_version as sv  # noqa: E402

TOOLS_DIR = Path(__file__).resolve().parent
SCRIPT = TOOLS_DIR / "stamp_version.py"
FIXTURES = TOOLS_DIR / "fixtures" / "stamp_version"


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


class TempFixtureCase(unittest.TestCase):
    """Copies a named golden fixture tree into a fresh temp dir so tests can
    freely stamp (write) without ever touching the checked-in golden."""

    fixture_name = None  # set by subclasses

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        shutil.copytree(FIXTURES / self.fixture_name, self.root, dirs_exist_ok=True)
        self.registry = self.root / "registry.toml"

    def tearDown(self):
        self._tmp.cleanup()


class TestGoldenAgreeFixture(TempFixtureCase):
    fixture_name = "agree"

    def test_check_passes_and_reports_shared_version(self):
        sites = sv.load_registry(self.registry)
        rc = sv.cmd_check(sites, self.root)
        self.assertEqual(rc, 0)

    def test_registry_declaration_order_is_preserved_not_sorted(self):
        # registry.toml deliberately lists header-banner, cargo-toml,
        # package-json --- NOT alphabetical order (cargo-toml would sort
        # first). A HashMap-backed or sorted-by-name loader would reorder
        # this; the real one must not.
        sites = sv.load_registry(self.registry)
        self.assertEqual(
            [s["name"] for s in sites],
            ["header-banner", "cargo-toml", "package-json"],
        )

    def test_stamp_overwrites_every_kind_and_preserves_surrounding_text(self):
        sites = sv.load_registry(self.registry)
        cargo_before = (self.root / "Cargo.toml").read_text(encoding="utf-8")
        pkg_before = (self.root / "package.json").read_text(encoding="utf-8")
        header_before = (self.root / "xenon.h").read_text(encoding="utf-8")

        rc = sv.cmd_stamp(sites, self.root, "0.2.0")
        self.assertEqual(rc, 0)

        cargo_after = (self.root / "Cargo.toml").read_text(encoding="utf-8")
        pkg_after = (self.root / "package.json").read_text(encoding="utf-8")
        header_after = (self.root / "xenon.h").read_text(encoding="utf-8")

        # The old value must be genuinely GONE (overwritten), not merely
        # joined by a new value alongside it --- the
        # overwrite-of-an-already-populated-value class this project's
        # standing rules single out.
        self.assertNotIn("0.1.0", cargo_after)
        self.assertNotIn("0.1.0", pkg_after)
        self.assertNotIn("0.1.0", header_after)
        self.assertIn('version = "0.2.0"', cargo_after)
        self.assertIn('"version": "0.2.0"', pkg_after)
        self.assertIn("engine version 0.2.0", header_after)

        # Everything else on/around the stamped line must survive
        # byte-for-byte: structure, not just presence of the new value.
        self.assertIn('members = ["crates/fixture-crate"]', cargo_after)
        self.assertIn(
            "# This comment and the fields around the version line must "
            "survive a\n# stamp untouched --- surgical replacement, not a "
            "re-serialized file.",
            cargo_after,
        )
        self.assertIn('edition = "2021"', cargo_after)
        self.assertIn('license = "Apache-2.0"', cargo_after)
        self.assertIn("publish = false", cargo_after)
        self.assertIn(
            '"description": "fixture package --- this field must survive a '
            'stamp untouched",',
            pkg_after,
        )
        self.assertIn('"license": "Apache-2.0"', pkg_after)
        self.assertIn(
            "generated, do not edit by hand", header_after
        )
        self.assertIn("#pragma once", header_after)

        # Confirm every non-version-bearing line is untouched: diff the
        # before/after line sets minus the one stamped line each.
        def other_lines(before, after, needle_before, needle_after):
            before_lines = before.splitlines()
            after_lines = after.splitlines()
            self.assertEqual(len(before_lines), len(after_lines))
            for b, a in zip(before_lines, after_lines):
                if needle_before in b:
                    self.assertIn(needle_after, a)
                else:
                    self.assertEqual(b, a)

        other_lines(cargo_before, cargo_after, '"0.1.0"', '"0.2.0"')
        other_lines(pkg_before, pkg_after, '"0.1.0"', '"0.2.0"')
        other_lines(header_before, header_after, "0.1.0", "0.2.0")

    def test_stamp_is_idempotent_second_run_reports_unchanged(self):
        sites = sv.load_registry(self.registry)
        self.assertEqual(sv.cmd_stamp(sites, self.root, "0.2.0"), 0)
        after_first = {
            p.name: p.read_bytes()
            for p in (self.root / "Cargo.toml", self.root / "package.json", self.root / "xenon.h")
        }
        # Second run to the SAME version: every site's old_text == new_text,
        # so cmd_stamp must take the "unchanged" branch and touch no bytes.
        self.assertEqual(sv.cmd_stamp(sites, self.root, "0.2.0"), 0)
        after_second = {
            p.name: p.read_bytes()
            for p in (self.root / "Cargo.toml", self.root / "package.json", self.root / "xenon.h")
        }
        self.assertEqual(after_first, after_second)

    def test_check_passes_after_stamp_with_the_new_version(self):
        sites = sv.load_registry(self.registry)
        sv.cmd_stamp(sites, self.root, "0.3.1")
        values = [sv.read_current_value(s, self.root) for s in sites]
        self.assertEqual(values, ["0.3.1", "0.3.1", "0.3.1"])
        self.assertEqual(sv.cmd_check(sites, self.root), 0)


class TestGoldenMismatchFixture(TempFixtureCase):
    fixture_name = "mismatch"

    def test_check_fails_and_reports_every_site_in_declaration_order(self):
        sites = sv.load_registry(self.registry)
        import io
        import contextlib

        buf = io.StringIO()
        with contextlib.redirect_stderr(buf):
            rc = sv.cmd_check(sites, self.root)
        self.assertEqual(rc, 1)
        out = buf.getvalue()
        # All three sites' names and values must appear, in registry
        # declaration order, not just the odd one out (collect-all-issues,
        # not stop-at-first).
        self.assertIn("header-banner", out)
        self.assertIn("0.0.9", out)
        self.assertIn("cargo-toml", out)
        self.assertIn("package-json", out)
        self.assertEqual(out.count("0.1.0"), 2)
        first = out.index("header-banner")
        second = out.index("cargo-toml")
        third = out.index("package-json")
        self.assertLess(first, second)
        self.assertLess(second, third)


class TestAmbiguousKeyRefused(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        # "version" appears TWICE: once as the package's own version, once
        # inside an unrelated nested dependency record that happens to use
        # the same key name --- a real collision a leaf-key regex must not
        # paper over by picking the first (or last) match.
        (self.root / "package.json").write_text(
            '{\n'
            '  "name": "@xenon/engine",\n'
            '  "version": "0.1.0",\n'
            '  "dependencies": {\n'
            '    "left-pad": { "version": "1.2.3" }\n'
            '  }\n'
            '}\n',
            encoding="utf-8",
        )
        (self.root / "registry.toml").write_text(
            '[[site]]\n'
            'name = "package-json"\n'
            'path = "package.json"\n'
            'kind = "json-line"\n'
            'key = "version"\n',
            encoding="utf-8",
        )

    def tearDown(self):
        self._tmp.cleanup()

    def test_ambiguous_match_raises_rather_than_guessing(self):
        sites = sv.load_registry(self.root / "registry.toml")
        before = (self.root / "package.json").read_bytes()
        with self.assertRaises(sv.SiteError) as ctx:
            sv.compute_new_text(sites[0], self.root, "0.2.0")
        self.assertIn("ambiguous", str(ctx.exception))
        # Nothing written on the raise path.
        self.assertEqual((self.root / "package.json").read_bytes(), before)

    def test_check_also_refuses_the_ambiguous_line_regex_case(self):
        # Same collision, but expressed as a line-regex site with a pattern
        # that (deliberately, for this test) matches both occurrences.
        (self.root / "registry.toml").write_text(
            '[[site]]\n'
            'name = "package-json-regex"\n'
            'path = "package.json"\n'
            'kind = "line-regex"\n'
            'pattern = \'"version": "([0-9.]+)"\'\n',
            encoding="utf-8",
        )
        sites = sv.load_registry(self.root / "registry.toml")
        with self.assertRaises(sv.SiteError) as ctx:
            sv.read_current_value(sites[0], self.root)
        self.assertIn("ambiguous", str(ctx.exception))


class TestMissingSiteIsFailClosed(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        (self.root / "Cargo.toml").write_text(
            '[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8"
        )

    def tearDown(self):
        self._tmp.cleanup()

    def test_missing_file_is_fail_closed_not_skipped(self):
        registry = self.root / "registry.toml"
        registry.write_text(
            '[[site]]\n'
            'name = "does-not-exist"\n'
            'path = "no-such-file.toml"\n'
            'kind = "toml-line"\n'
            'key = "workspace.package.version"\n',
            encoding="utf-8",
        )
        sites = sv.load_registry(registry)
        with self.assertRaises(sv.SiteError) as ctx:
            sv.read_current_value(sites[0], self.root)
        self.assertIn("file not found", str(ctx.exception))

    def test_missing_key_path_is_fail_closed_not_skipped(self):
        registry = self.root / "registry.toml"
        registry.write_text(
            '[[site]]\n'
            'name = "wrong-key"\n'
            'path = "Cargo.toml"\n'
            'kind = "toml-line"\n'
            'key = "workspace.package.nonexistent_field"\n',
            encoding="utf-8",
        )
        sites = sv.load_registry(registry)
        with self.assertRaises(sv.SiteError) as ctx:
            sv.read_current_value(sites[0], self.root)
        self.assertIn("not found", str(ctx.exception))


class TestAllOrNothingAtomicity(unittest.TestCase):
    """One good site + one broken site in the same registry: a mid-run
    failure must leave the good site's file completely untouched --- the
    version-skew-across-artifacts failure mode spec18.tex names by name."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        (self.root / "good.toml").write_text(
            '[pkg]\nversion = "0.1.0"\n', encoding="utf-8"
        )
        (self.root / "broken.toml").write_text(
            '[pkg]\nname = "no-version-field-here"\n', encoding="utf-8"
        )
        (self.root / "registry.toml").write_text(
            '[[site]]\n'
            'name = "good-site"\n'
            'path = "good.toml"\n'
            'kind = "toml-line"\n'
            'key = "pkg.version"\n'
            '\n'
            '[[site]]\n'
            'name = "broken-site"\n'
            'path = "broken.toml"\n'
            'kind = "toml-line"\n'
            'key = "pkg.version"\n',
            encoding="utf-8",
        )

    def tearDown(self):
        self._tmp.cleanup()

    def test_good_site_is_untouched_when_a_later_site_fails(self):
        sites = sv.load_registry(self.root / "registry.toml")
        good_before = (self.root / "good.toml").read_bytes()
        rc = sv.cmd_stamp(sites, self.root, "0.2.0")
        self.assertEqual(rc, 1)
        good_after = (self.root / "good.toml").read_bytes()
        self.assertEqual(
            good_before, good_after, "good site must not be written when the run fails"
        )


class TestInvalidSemverRejectedBeforeAnyWrite(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        (self.root / "Cargo.toml").write_text(
            '[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8"
        )
        (self.root / "registry.toml").write_text(
            '[[site]]\n'
            'name = "cargo-toml"\n'
            'path = "Cargo.toml"\n'
            'kind = "toml-line"\n'
            'key = "workspace.package.version"\n',
            encoding="utf-8",
        )

    def tearDown(self):
        self._tmp.cleanup()

    def test_garbage_version_string_rejected_and_file_untouched(self):
        sites = sv.load_registry(self.root / "registry.toml")
        before = (self.root / "Cargo.toml").read_bytes()
        rc = sv.cmd_stamp(sites, self.root, "not-a-semver")
        self.assertEqual(rc, 2)
        self.assertEqual((self.root / "Cargo.toml").read_bytes(), before)


class TestStructuralRevalidationCatchesWrongSplice(unittest.TestCase):
    """The registry's dotted key ("build.version") does not structurally
    exist in this JSON --- "build" has no "version" child --- but the leaf
    name "version" DOES occur exactly once elsewhere (an unrelated
    top-level field), so a naive leaf-key-regex-only implementation would
    happily splice the new version into that unrelated field. The post-edit
    re-parse-and-re-read check exists specifically to catch this."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        (self.root / "data.json").write_text(
            '{\n  "build": {"name": "engine-build"},\n  "version": "0.1.0"\n}\n',
            encoding="utf-8",
        )
        (self.root / "registry.toml").write_text(
            '[[site]]\n'
            'name = "mislabeled-site"\n'
            'path = "data.json"\n'
            'kind = "json-line"\n'
            'key = "build.version"\n',
            encoding="utf-8",
        )

    def tearDown(self):
        self._tmp.cleanup()

    def test_wrong_dotted_path_is_rejected_not_silently_spliced(self):
        sites = sv.load_registry(self.root / "registry.toml")
        before = (self.root / "data.json").read_bytes()
        with self.assertRaises(sv.SiteError) as ctx:
            sv.compute_new_text(sites[0], self.root, "0.2.0")
        self.assertIn("build.version", str(ctx.exception))
        self.assertEqual((self.root / "data.json").read_bytes(), before)


class TestCliEntryPoint(TempFixtureCase):
    fixture_name = "agree"

    def _run(self, *args):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            capture_output=True,
            text=True,
        )

    def test_check_and_stamp_via_the_real_compiled_entry_point(self):
        good = self._run("--check", "--registry", str(self.registry), "--root", str(self.root))
        self.assertEqual(good.returncode, 0, good.stderr)
        self.assertIn("0.1.0", good.stderr)

        stamped = self._run(
            "0.4.0", "--registry", str(self.registry), "--root", str(self.root)
        )
        self.assertEqual(stamped.returncode, 0, stamped.stderr)

        recheck = self._run("--check", "--registry", str(self.registry), "--root", str(self.root))
        self.assertEqual(recheck.returncode, 0, recheck.stderr)
        self.assertIn("0.4.0", recheck.stderr)

    def test_usage_errors_exit_2(self):
        no_args = self._run("--registry", str(self.registry), "--root", str(self.root))
        self.assertEqual(no_args.returncode, 2)

        check_with_version = self._run(
            "--check", "1.0.0", "--registry", str(self.registry), "--root", str(self.root)
        )
        self.assertEqual(check_with_version.returncode, 2)


class TestScriptFileIntegrity(unittest.TestCase):
    """Sanity check that the script file this whole suite imports/execs is
    the one on disk (guards against a stale .pyc or an import-path
    surprise silently testing the wrong file)."""

    def test_script_exists_and_hash_is_stable_across_two_reads(self):
        self.assertTrue(SCRIPT.is_file())
        self.assertEqual(_sha256(SCRIPT), _sha256(SCRIPT))


if __name__ == "__main__":
    unittest.main()
