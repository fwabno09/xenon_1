#!/usr/bin/env python3
"""Tests for tools/preview_zip.py: the names, the guide and the zip of the
Windows preview (SPEC-18 REL-REQ-1, REL-REQ-2, REL-REQ-8).

Everything runs on a small made-up checkout in a temp directory, except the
tests that read this repository's own guide and release notes, which are
the texts that ship.

Run: python tools/test_preview_zip.py
"""
import datetime
import io
import os
import re
import sys
import tempfile
import unittest
import zipfile
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_zip  # noqa: E402
import protected_files  # noqa: E402

COMMIT = "0123456789abcdef0123456789abcdef01234567"
PROJECT = "https://example.test/someone/xenon"
EPOCH = int(datetime.datetime(2026, 12, 12, 12, 0, 0, tzinfo=datetime.timezone.utc).timestamp())


def checkout(root, fonts=("caladea", "carlito")):
    """A made-up checkout holding what the zip is put together from."""
    package = Path(root, preview_zip.PACKAGE_DIR)
    package.mkdir(parents=True)
    real = Path(protected_files.ROOT, preview_zip.PACKAGE_DIR)
    for name in ("read-me-first.txt", "read-me-first-installed.txt", "about-these-files.txt", "release-notes.md"):
        (package / name).write_bytes((real / name).read_bytes())
    Path(root, "Cargo.toml").write_text('[workspace.package]\nversion = "9.8.7"\n', encoding="utf-8")
    Path(root, "LICENSE").write_bytes(b"the licence\nline two\n")
    Path(root, "NOTICE").write_bytes(b"the notice\r\nline two\r\n")
    for family in fonts:
        folder = Path(root, preview_zip.FONTS_DIR, family)
        folder.mkdir(parents=True)
        (folder / "OFL.txt").write_bytes(b"open font licence of " + family.encode() + b"\n")
    return root


class Labels(unittest.TestCase):
    """REL-REQ-8: a build that is not a release is clearly marked, and what
    it is called follows from the ref it was built for."""

    def test_a_dated_tag_is_a_published_preview(self):
        label = preview_zip.label_for("refs/tags/preview-2026-12-12", COMMIT)
        self.assertEqual(label, preview_zip.Label("preview-2026-12-12", "preview of 2026-12-12", True))
        self.assertEqual(preview_zip.top_folder(label), "Xenon-preview-2026-12-12")
        self.assertEqual(preview_zip.zip_name(label), "Xenon-preview-2026-12-12-windows.zip")

    def test_a_second_build_on_one_day_says_so(self):
        label = preview_zip.label_for("refs/tags/preview-2026-12-12.2", COMMIT)
        self.assertEqual(label.what, "preview of 2026-12-12 (build 2)")
        self.assertEqual(preview_zip.zip_name(label), "Xenon-preview-2026-12-12.2-windows.zip")

    def test_a_preview_tag_that_is_not_a_date_is_refused(self):
        for tag in ("preview-latest", "preview-12-12", "preview-2026-12-12-fix", "preview-2026-12-12.0",
                    "preview-2026-13-40", "preview-2026-12-12.123", "preview-"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                preview_zip.label_for("refs/tags/" + tag, COMMIT)

    def test_any_other_ref_is_a_test_build_that_is_not_published(self):
        for ref in ("refs/heads/main", "refs/tags/v1.0.0", "refs/pull/3/merge", ""):
            with self.subTest(ref=ref):
                label = preview_zip.label_for(ref, COMMIT)
                self.assertEqual(label, preview_zip.Label("preview-test-01234567",
                                                          "a test build that was not published", False))

    def test_a_short_commit_id_is_refused(self):
        with self.assertRaises(ValueError):
            preview_zip.label_for("refs/heads/main", "0123456")


class Guide(unittest.TestCase):
    """The guide that ships is this repository's own file."""

    def setUp(self):
        self.template = Path(protected_files.ROOT, preview_zip.PACKAGE_DIR, "read-me-first.txt").read_bytes()
        self.label = preview_zip.label_for("refs/tags/preview-2026-12-12", COMMIT)

    def test_the_repository_s_guide_fills_and_says_what_the_build_is(self):
        self.assertNotIn(b"\r", self.template)
        guide = preview_zip.fill_guide(self.template.decode("utf-8"), "0.1.0", self.label, COMMIT, PROJECT)
        self.assertIn("Xenon 0.1.0, preview of 2026-12-12, source commit 01234567", guide)
        self.assertIn(PROJECT + "/issues", guide)
        self.assertIn('double-click "Xenon"', guide)
        self.assertIn("not an official release", guide)
        self.assertIn("no publisher's\n  signature", guide)
        self.assertNotIn("@", guide)
        self.assertTrue(all(len(line) <= 76 for line in guide.split("\n")))

    def test_a_test_build_says_it_was_not_published(self):
        label = preview_zip.label_for("refs/heads/main", COMMIT)
        guide = preview_zip.fill_guide(self.template.decode("utf-8"), "0.1.0", label, COMMIT, PROJECT)
        self.assertIn("Xenon 0.1.0, a test build that was not published, source commit 01234567", guide)

    def test_a_template_without_a_mark_or_with_an_unknown_one_is_refused(self):
        text = self.template.decode("utf-8")
        with self.assertRaises(ValueError):
            preview_zip.fill_guide(text.replace("@COMMIT@", "x"), "0.1.0", self.label, COMMIT, PROJECT)
        with self.assertRaises(ValueError):
            preview_zip.fill_guide(text + "@SOMETHING@\n", "0.1.0", self.label, COMMIT, PROJECT)

    def test_a_guide_that_does_not_name_the_thing_to_click_is_refused(self):
        text = self.template.decode("utf-8").replace('double-click "Xenon"', "start it")
        with self.assertRaises(ValueError):
            preview_zip.fill_guide(text, "0.1.0", self.label, COMMIT, PROJECT)

    def test_the_release_notes_fill_and_mark_the_build(self):
        template = Path(protected_files.ROOT, preview_zip.PACKAGE_DIR, "release-notes.md").read_text(encoding="utf-8")
        names = preview_zip.read_names(preview_zip.names_file(self.label, "0.1.0", COMMIT, PROJECT))
        notes = preview_zip.release_notes(template, names, "cd" * 32, "ab" * 32)
        self.assertIn("preview of 2026-12-12", notes)
        self.assertIn("Download **Xenon-preview-2026-12-12-setup.exe**", notes)
        self.assertIn("SHA-256 of `Xenon-preview-2026-12-12-setup.exe`: `%s`" % ("cd" * 32), notes)
        self.assertIn("SHA-256 of `Xenon-preview-2026-12-12-windows.zip`: `%s`" % ("ab" * 32), notes)
        self.assertIn("commit `01234567`", notes)
        self.assertIn('uninstall "Xenon (preview)"', notes)
        self.assertIn("It is not an official release", notes)
        self.assertIn("no publisher's signature", notes)
        self.assertIn("`Xenon-preview-2026-12-12.spdx.json`", notes)
        self.assertNotIn("@", notes)

    def test_what_the_publishing_job_is_told(self):
        """REL-REQ-8: the title of a published preview says it is one."""
        told = preview_zip.names_file(self.label, "0.1.0", COMMIT, PROJECT)
        self.assertEqual(told,
                         "label=preview-2026-12-12\n"
                         "what=preview of 2026-12-12\n"
                         "version=0.1.0\n"
                         "commit=01234567\n"
                         "project=https://example.test/someone/xenon\n"
                         "setup=Xenon-preview-2026-12-12-setup.exe\n"
                         "zip=Xenon-preview-2026-12-12-windows.zip\n"
                         "sbom=Xenon-preview-2026-12-12.spdx.json\n"
                         "title=Xenon for Windows: preview of 2026-12-12\n"
                         "publish=yes\n")
        self.assertEqual(preview_zip.read_names(told)["title"], "Xenon for Windows: preview of 2026-12-12")
        test_build = preview_zip.label_for("refs/heads/main", COMMIT)
        self.assertTrue(preview_zip.names_file(test_build, "0.1.0", COMMIT, PROJECT).endswith("publish=no\n"))
        with self.assertRaises(ValueError):
            preview_zip.names_file(self.label, "0.1.0\nzip=other", COMMIT, PROJECT)

    def test_the_guide_of_an_installed_xenon_says_where_it_is_and_how_to_remove_it(self):
        template = Path(protected_files.ROOT, preview_zip.PACKAGE_DIR, preview_zip.GUIDE_WHEN_INSTALLED)
        guide = preview_zip.fill_guide(template.read_text(encoding="utf-8"), "0.1.0", self.label, COMMIT, PROJECT)
        self.assertIn("Xenon 0.1.0, preview of 2026-12-12, source commit 01234567", guide)
        self.assertIn('find "Xenon (preview)" in the list of installed apps', guide)
        self.assertIn("%LOCALAPPDATA%\\Programs\\Xenon", guide)
        self.assertIn("Do not switch your antivirus off", guide)
        self.assertNotIn("unzip", guide.lower())


class Zip(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = checkout(os.path.join(self.tmp.name, "repo"))
        self.label = preview_zip.label_for("refs/tags/preview-2026-12-12", COMMIT)

    def listed(self, program=b"MZ program bytes\n\x00\xff"):
        guide = preview_zip.fill_guide(
            Path(self.root, preview_zip.PACKAGE_DIR, "read-me-first.txt").read_text(encoding="utf-8"),
            "9.8.7", self.label, COMMIT, PROJECT)
        return preview_zip.entries(self.root, program, guide, b"crate notices\nmore\n", b"<html>\nrust\n</html>\n")

    def test_the_entries_are_the_program_the_guide_and_every_licence(self):
        names = [name for name, _ in self.listed()]
        self.assertEqual(names, [
            "Xenon.exe", "READ ME FIRST.txt", "licenses/ABOUT THESE FILES.txt", "licenses/Xenon-LICENSE.txt",
            "licenses/Xenon-NOTICE.txt", "licenses/Rust-crates.txt", "licenses/Rust-standard-library.html",
            "licenses/fonts/caladea-OFL.txt", "licenses/fonts/carlito-OFL.txt"])

    def test_text_files_get_windows_line_ends_and_the_program_is_untouched(self):
        listed = dict(self.listed())
        self.assertEqual(listed["Xenon.exe"], b"MZ program bytes\n\x00\xff")
        self.assertEqual(listed["licenses/Xenon-LICENSE.txt"], b"the licence\r\nline two\r\n")
        self.assertEqual(listed["licenses/Xenon-NOTICE.txt"], b"the notice\r\nline two\r\n")
        self.assertEqual(listed["licenses/Rust-standard-library.html"], b"<html>\nrust\n</html>\n")
        for name, body in listed.items():
            if name.endswith(".txt"):
                self.assertNotIn(b"\n", body.replace(b"\r\n", b""), name)

    def test_a_font_family_without_its_licence_stops_the_build(self):
        Path(self.root, preview_zip.FONTS_DIR, "nolicence").mkdir()
        with self.assertRaises(ValueError):
            self.listed()

    def test_an_empty_input_stops_the_build(self):
        with self.assertRaises(ValueError):
            self.listed(program=b"")

    def test_a_text_file_without_a_single_line_end_stops_the_build(self):
        """A notices file of one unfinished line is a file that was cut off."""
        guide = preview_zip.fill_guide(
            Path(self.root, preview_zip.PACKAGE_DIR, "read-me-first.txt").read_text(encoding="utf-8"),
            "9.8.7", self.label, COMMIT, PROJECT)
        with self.assertRaises(ValueError):
            preview_zip.entries(self.root, b"MZ", guide, b"crate notices, cut off", b"<html></html>\n")

    def test_a_checkout_without_a_font_family_stops_the_build(self):
        bare = checkout(os.path.join(self.tmp.name, "bare"), fonts=())
        Path(bare, preview_zip.FONTS_DIR).mkdir(parents=True)
        with self.assertRaises(ValueError):
            preview_zip.font_licences(bare)

    def test_the_zip_has_one_top_folder_a_fixed_date_and_reads_back(self):
        """REL-REQ-2: the date in the zip is the one given, not the clock's."""
        out = os.path.join(self.tmp.name, "a.zip")
        sizes = preview_zip.write_zip(out, "Xenon-preview-2026-12-12", self.listed(), EPOCH)
        self.assertEqual(sizes[0][0], "Xenon-preview-2026-12-12/Xenon.exe")
        with zipfile.ZipFile(out) as z:
            infos = z.infolist()
            self.assertTrue(all(i.filename.startswith("Xenon-preview-2026-12-12/") for i in infos))
            self.assertEqual({i.date_time for i in infos}, {(2026, 12, 12, 12, 0, 0)})
            self.assertEqual(z.read("Xenon-preview-2026-12-12/Xenon.exe"), b"MZ program bytes\n\x00\xff")

    def test_the_same_inputs_give_the_same_zip(self):
        first, second = os.path.join(self.tmp.name, "1.zip"), os.path.join(self.tmp.name, "2.zip")
        preview_zip.write_zip(first, "top", self.listed(), EPOCH)
        preview_zip.write_zip(second, "top", self.listed(), EPOCH)
        self.assertEqual(Path(first).read_bytes(), Path(second).read_bytes())

    def test_the_whole_tool_writes_the_zip_its_digest_the_notes_and_the_names(self):
        """REL-REQ-1: the same tool makes every preview, from named inputs."""
        program = Path(self.tmp.name, "xenon-viewer.exe")
        program.write_bytes(b"MZ the program")
        notices = Path(self.tmp.name, "notices.txt")
        notices.write_bytes(b"crate notices\n")
        rust = Path(self.tmp.name, "rust.html")
        rust.write_bytes(b"<html></html>\n")
        sbom = Path(self.tmp.name, "sbom.json")
        sbom.write_bytes(b'{"spdxVersion": "SPDX-2.3"}\n')
        out = os.path.join(self.tmp.name, "dist")
        printed = io.StringIO()
        with redirect_stdout(printed):
            code = preview_zip.main([
                "--program", str(program), "--notices", str(notices), "--rust-copyright", str(rust),
                "--ref", "refs/tags/preview-2026-12-12", "--commit", COMMIT, "--source-date-epoch", str(EPOCH),
                "--project-url", PROJECT, "--sbom", str(sbom), "--out-dir", out,
                "--installer-files", os.path.join(self.tmp.name, "to install")], root=self.root)
        self.assertEqual(code, 0)
        name = "Xenon-preview-2026-12-12-windows.zip"
        self.assertEqual(sorted(os.listdir(out)), sorted([name, name + ".sha256", "names.txt",
                                                          "Xenon-preview-2026-12-12.spdx.json"]))
        self.assertEqual(Path(out, "Xenon-preview-2026-12-12.spdx.json").read_bytes(), sbom.read_bytes())
        digest = Path(out, name + ".sha256").read_text(encoding="ascii").split()[0]
        self.assertEqual(Path(out, name + ".sha256").read_text(encoding="ascii"), "%s  %s\n" % (digest, name))
        self.assertIn(digest, printed.getvalue())
        self.assertEqual(Path(out, "names.txt").read_text(encoding="ascii"),
                         preview_zip.names_file(self.label, "9.8.7", COMMIT, PROJECT))
        with zipfile.ZipFile(os.path.join(out, name)) as z:
            guide = z.read("Xenon-preview-2026-12-12/READ ME FIRST.txt").decode("utf-8")
            zipped = {n.split("/", 1)[1]: z.read(n) for n in z.namelist()}
        self.assertIn("Xenon 9.8.7, preview of 2026-12-12, source commit 01234567", guide)
        # The folder for the installer: the zip's files, with the guide of
        # an installed Xenon in place of the zip's.
        folder = Path(self.tmp.name, "to install")
        installed = {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file()}
        self.assertEqual(sorted(installed), sorted(zipped))
        different = sorted(n for n in zipped if zipped[n] != installed[n])
        self.assertEqual(different, ["READ ME FIRST.txt"])
        self.assertIn(b"HOW TO REMOVE IT", installed["READ ME FIRST.txt"])
        self.assertNotIn(b"\n", installed["READ ME FIRST.txt"].replace(b"\r\n", b""))

    def test_a_test_build_is_named_after_its_commit_and_not_published(self):
        program = Path(self.tmp.name, "p.exe")
        program.write_bytes(b"MZ")
        notices = Path(self.tmp.name, "n.txt")
        notices.write_bytes(b"crate notices\n")
        out = os.path.join(self.tmp.name, "dist")
        with redirect_stdout(io.StringIO()):
            preview_zip.main(["--program", str(program), "--notices", str(notices), "--rust-copyright", str(program),
                              "--ref", "refs/heads/main", "--commit", COMMIT, "--source-date-epoch", str(EPOCH),
                              "--project-url", PROJECT, "--sbom", str(notices), "--out-dir", out], root=self.root)
        names = Path(out, "names.txt").read_text(encoding="ascii")
        self.assertIn("label=preview-test-01234567\n", names)
        self.assertIn("setup=Xenon-preview-test-01234567-setup.exe\nzip=Xenon-preview-test-01234567-windows.zip\n", names)
        self.assertTrue(names.endswith("publish=no\n"))

    def test_an_empty_sbom_stops_the_build(self):
        program = Path(self.tmp.name, "p.exe")
        program.write_bytes(b"MZ")
        notices = Path(self.tmp.name, "n.txt")
        notices.write_bytes(b"crate notices\n")
        empty = Path(self.tmp.name, "empty.json")
        empty.write_bytes(b"\n")
        with self.assertRaises(ValueError), redirect_stdout(io.StringIO()):
            preview_zip.main(["--program", str(program), "--notices", str(notices), "--rust-copyright", str(program),
                              "--ref", "refs/heads/main", "--commit", COMMIT, "--source-date-epoch", str(EPOCH),
                              "--project-url", PROJECT, "--sbom", str(empty),
                              "--out-dir", os.path.join(self.tmp.name, "dist")], root=self.root)


class FrontPage(unittest.TestCase):
    """The front page offers one preview, under the names this tool gives
    it (REL-REQ-8: it is called a preview there, and its page is linked)."""

    def test_the_download_link_is_the_installer_of_the_tag_it_names(self):
        text = Path(protected_files.ROOT, "README.md").read_text(encoding="utf-8")
        links = re.findall(r"\]\(\.\./\.\./releases/download/([^/)]+)/([^/)]+)\)", text)
        self.assertEqual(len(links), 1, links)
        tag, name = links[0]
        label = preview_zip.label_for("refs/tags/" + tag, COMMIT)
        self.assertTrue(label.published, tag)
        self.assertEqual(name, preview_zip.setup_name(label))
        self.assertIn("](../../releases/tag/%s)" % tag, text)
        paragraph = text.split("](../../releases/download/")[1].split("\n\n")[0]
        self.assertIn("a preview", paragraph)


if __name__ == "__main__":
    unittest.main()
