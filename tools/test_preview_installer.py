#!/usr/bin/env python3
"""Tests of tools/preview_installer.py, tools/preview_icon.py and of how
tools/preview_smoke.py tells its result (SPEC-18 REL-REQ-1: the preview's
installer is made by the recipe alone; REL-REQ-7: it is tried as packaged).

The compiler and Windows are not here: what is tested is what the tools
ask of them, and what they make of the answers.
"""
import io
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import preview_icon  # noqa: E402
import preview_installer  # noqa: E402
import preview_smoke  # noqa: E402
import preview_zip  # noqa: E402
import protected_files  # noqa: E402

COMMIT = "0123456789abcdef0123456789abcdef01234567"
PROJECT = "https://example.test/someone/xenon"
ON_GITHUB = {"GITHUB_ACTIONS": "true"}


def names(version="0.1.0"):
    label = preview_zip.label_for("refs/tags/preview-2026-12-12", COMMIT)
    return preview_zip.read_names(preview_zip.names_file(label, version, COMMIT, PROJECT))


class Script(unittest.TestCase):
    """The installer's script and the tool agree on what they share."""

    def setUp(self):
        self.script = Path(protected_files.ROOT, preview_installer.SCRIPT).read_text(encoding="utf-8")

    def test_every_open_name_of_the_script_is_given_and_none_other(self):
        used = set()
        for line in self.script.splitlines():
            if line.startswith("#ifndef "):
                used.add(line.split()[1])
        self.assertEqual(used, set(preview_installer.DEFINES))
        for name in preview_installer.DEFINES:
            self.assertIn("{#%s}" % name, self.script, name)

    def test_the_tool_looks_for_what_the_script_installs(self):
        self.assertIn("AppId={" + preview_installer.APP_ID + "\n", self.script)
        self.assertIn("UninstallDisplayName=%s\n" % preview_installer.LISTED_AS, self.script)
        self.assertIn("DefaultDirName={autopf}\\%s\n" % preview_installer.FOLDER, self.script)
        self.assertIn('Name: "{autoprograms}\\Xenon"; Filename: "{app}\\Xenon.exe"', self.script)
        self.assertIn('Name: "{autodesktop}\\Xenon"; Filename: "{app}\\Xenon.exe"', self.script)
        self.assertIn("{app}\\" + preview_installer.ICON_AS, self.script)

    def test_it_installs_for_one_person_and_asks_for_no_administrator(self):
        self.assertIn("PrivilegesRequired=lowest\n", self.script)
        self.assertNotIn("PrivilegesRequiredOverridesAllowed", self.script)
        self.assertNotIn("{commonpf", self.script)

    def test_the_script_has_only_plain_line_ends_and_no_tab(self):
        raw = Path(protected_files.ROOT, preview_installer.SCRIPT).read_bytes()
        self.assertNotIn(b"\r", raw)
        self.assertNotIn(b"\t", raw)


class Compiling(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = self.tmp.name
        package = Path(self.root, preview_zip.PACKAGE_DIR)
        package.mkdir(parents=True)
        real = Path(protected_files.ROOT, preview_zip.PACKAGE_DIR)
        for name in ("release-notes.md", "xenon.ico"):
            (package / name).write_bytes((real / name).read_bytes())
        self.compiler_dir = Path(self.root, "Program Files (x86)", preview_installer.COMPILER_FOLDER)
        self.compiler_dir.mkdir(parents=True)
        (self.compiler_dir / preview_installer.COMPILER).write_bytes(b"MZ")
        (self.compiler_dir / "License.txt").write_bytes(b"Inno Setup License\r\n")
        self.environ = dict(ON_GITHUB, **{"ProgramFiles(x86)": str(Path(self.root, "Program Files (x86)"))})
        self.files = Path(self.root, "to install")
        (self.files / "licenses").mkdir(parents=True)
        self.out = Path(self.root, "dist")
        self.out.mkdir()
        told = names()
        (self.out / "names.txt").write_text("".join("%s=%s\n" % pair for pair in told.items()), encoding="utf-8")
        (self.out / (told["zip"] + ".sha256")).write_text("%s  %s\n" % ("ab" * 32, told["zip"]), encoding="ascii")
        self.setup = self.out / told["setup"]

    def compile(self, run):
        said = io.StringIO()
        code = preview_installer.compile_installer(str(self.files), str(self.out), self.root, self.environ,
                                                   run=run, out=said, which=lambda name: None)
        return code, said.getvalue()

    def test_the_numbers_of_a_version(self):
        self.assertEqual(preview_installer.numbers_of("0.1.0"), "0.1.0")
        self.assertEqual(preview_installer.numbers_of("1.2.3-rc.4"), "1.2.3")
        self.assertEqual(preview_installer.numbers_of("1.2.3.4.5"), "1.2.3.4")
        with self.assertRaises(ValueError):
            preview_installer.numbers_of("next")

    def test_what_the_compiler_is_told(self):
        told = preview_installer.defines(names("0.1.0-rc.1"), "files", "dist")
        self.assertEqual(told, ["/DVersion=0.1.0-rc.1", "/DNumbers=0.1.0", "/DWhat=preview of 2026-12-12",
                                "/DProjectUrl=" + PROJECT, "/DFiles=" + os.path.abspath("files"),
                                "/DOutputDir=" + os.path.abspath("dist"),
                                "/DOutputName=Xenon-preview-2026-12-12-setup"])

    def test_a_value_that_would_break_the_script_is_refused(self):
        for bad in ('pre"view', "a;b", "{app}", ""):
            with self.assertRaises(ValueError, msg=bad):
                preview_installer.defines(dict(names(), what=bad), "files", "dist")
        with self.assertRaises(ValueError):
            preview_installer.defines(dict(names(), setup="Xenon-setup.msi"), "files", "dist")

    def test_where_the_compiler_is_looked_for(self):
        environ = {"ProgramFiles(x86)": "x86", "ProgramFiles": "pf"}
        places = preview_installer.compiler_candidates(environ, which=lambda name: "on-path")
        self.assertEqual(places, [os.path.join("x86", "Inno Setup 6", "ISCC.exe"),
                                  os.path.join("pf", "Inno Setup 6", "ISCC.exe"), "on-path"])
        # The PATH's one is taken only when Inno Setup is in neither place:
        # on a hosted runner it is a stand-in with no licence beside it.
        self.assertEqual(preview_installer.find_compiler(environ, is_file=lambda p: True, which=lambda n: "on-path"),
                         os.path.join("x86", "Inno Setup 6", "ISCC.exe"))
        self.assertEqual(preview_installer.find_compiler(environ, is_file=lambda p: p == "on-path",
                                                         which=lambda n: "on-path"), "on-path")
        found = preview_installer.find_compiler(environ, is_file=lambda p: p.startswith("pf"), which=lambda n: None)
        self.assertEqual(found, os.path.join("pf", "Inno Setup 6", "ISCC.exe"))
        with self.assertRaises(SystemExit) as stopped:
            preview_installer.find_compiler(environ, is_file=lambda p: False, which=lambda n: None)
        self.assertIn(os.path.join("x86", "Inno Setup 6", "ISCC.exe"), str(stopped.exception))

    def test_a_compiled_installer_gets_its_digest_and_the_page_s_text(self):
        seen = []

        def run(command, cwd, env):
            seen.append(command)
            self.setup.write_bytes(b"MZ the installer")
            return 0, ["Compiler engine version: Inno Setup 6.7.1\n", "Successful compile\n"]
        code, said = self.compile(run)
        self.assertEqual(code, 0, said)
        self.assertEqual(seen[0][0], str(self.compiler_dir / preview_installer.COMPILER))
        self.assertEqual(seen[0][-1], os.path.join(self.root, *preview_installer.SCRIPT.split("/")))
        self.assertIn("/DOutputName=Xenon-preview-2026-12-12-setup", seen[0])
        # Inno Setup's licence and the icon went in among the files.
        self.assertEqual((self.files / "licenses" / "Inno-Setup-LICENSE.txt").read_bytes(), b"Inno Setup License\r\n")
        self.assertEqual((self.files / "Xenon.ico").read_bytes()[:4], b"\x00\x00\x01\x00")
        digest = (self.out / (self.setup.name + ".sha256")).read_text(encoding="ascii")
        self.assertRegex(digest, r"^[0-9a-f]{64}  Xenon-preview-2026-12-12-setup\.exe\n$")
        notes = (self.out / "release-notes.md").read_text(encoding="utf-8")
        self.assertIn(digest.split()[0], notes)
        self.assertIn("ab" * 32, notes)
        self.assertNotIn("@", notes)
        self.assertIn("::notice title=the installer::Xenon-preview-2026-12-12-setup.exe, 16 bytes, sha256 ", said)
        self.assertIn("compiled with Inno Setup 6.7.1", said)

    def test_a_failed_compile_says_what_the_compiler_said_on_the_run_s_page(self):
        code, said = self.compile(lambda command, cwd, env: (2, ["Error on line 9: Unknown directive\n"]))
        self.assertEqual(code, 1)
        self.assertIn("::error title=the installer did not compile (code 2)::Error on line 9: Unknown directive%0A",
                      said)
        self.assertFalse((self.out / "release-notes.md").exists())

    def test_a_compiler_that_says_yes_and_writes_nothing_is_a_failure(self):
        code, said = self.compile(lambda command, cwd, env: (0, []))
        self.assertEqual(code, 1)
        self.assertIn("(the compiler printed nothing)", said)

    def test_a_compiler_without_its_licence_stops_the_build(self):
        (self.compiler_dir / "License.txt").unlink()
        with self.assertRaises(SystemExit) as stopped:
            self.compile(lambda command, cwd, env: (0, []))
        self.assertIn("ISCC.exe", str(stopped.exception))


class Comparing(unittest.TestCase):
    def test_an_installed_folder_is_held_against_the_folder_it_was_made_from(self):
        with tempfile.TemporaryDirectory() as tmp:
            source, installed = Path(tmp, "source"), Path(tmp, "installed")
            for folder in (source, installed):
                (folder / "licenses").mkdir(parents=True)
                (folder / "Xenon.exe").write_bytes(b"MZ")
                (folder / "licenses" / "a.txt").write_bytes(b"a")
            (installed / "unins000.exe").write_bytes(b"MZ")
            (installed / "unins000.dat").write_bytes(b"log")
            same = preview_installer.differences(preview_installer.tree(installed), preview_installer.tree(source))
            self.assertEqual(same, [])
            self.assertEqual(sorted(preview_installer.tree(source)), ["Xenon.exe", "licenses/a.txt"])
            (installed / "Xenon.exe").write_bytes(b"MZ changed")
            (installed / "licenses" / "a.txt").unlink()
            (installed / "extra.dll").write_bytes(b"x")
            told = preview_installer.differences(preview_installer.tree(installed), preview_installer.tree(source))
            self.assertEqual(told, ["missing: licenses/a.txt", "changed: Xenon.exe", "not from the folder: extra.dll"])

    def test_a_run_that_does_not_end_is_given_up_and_not_waited_for(self):
        quick = [sys.executable, "-c", "import sys; sys.exit(3)"]
        self.assertEqual(preview_installer.run_quietly(quick, seconds=60), 3)
        if os.name == "nt":  # giving up also stops the uninstaller's working copy, through PowerShell
            return
        stuck = [sys.executable, "-c", "import time; time.sleep(60)"]
        self.assertIsNone(preview_installer.run_quietly(stuck, seconds=1))

    def test_the_uninstaller_s_own_box_is_one_a_silent_run_leaves_out(self):
        script = Path(protected_files.ROOT, preview_installer.SCRIPT).read_text(encoding="utf-8")
        code = script.split("\n[Code]\n")[1]
        calls = [line.strip() for line in code.splitlines() if "MsgBox(" in line and not line.strip().startswith("//")]
        self.assertTrue(calls)
        for line in calls:
            self.assertTrue(line.startswith("SuppressibleMsgBox("), line)

    def test_places_are_compared_as_windows_names_them(self):
        self.assertTrue(preview_installer.same_place(os.path.join("a", "b"), os.path.join("a", ".", "b")))
        self.assertFalse(preview_installer.same_place("", ""))
        self.assertFalse(preview_installer.same_place(os.path.join("a", "b"), os.path.join("a", "c")))
        self.assertEqual(preview_installer.quoted("it's here"), "'it''s here'")


class Telling(unittest.TestCase):
    def setUp(self):
        for kept in (preview_smoke.results, preview_smoke.failed):
            kept.clear()
            self.addCleanup(kept.clear)

    def check(self, label, ok, detail=""):
        out = io.StringIO()
        real, sys.stdout = sys.stdout, out
        try:
            preview_smoke.check(label, ok, detail)
        finally:
            sys.stdout = real
        return out.getvalue()

    def test_a_passed_trial_ends_with_zero_and_no_error(self):
        self.assertTrue(self.check("one", True).startswith("ok  "))
        out = io.StringIO()
        self.assertEqual(preview_smoke.finish("the trial", ON_GITHUB, out), 0)
        self.assertEqual(out.getvalue(), "RESULT: 1 of 1 checks passed\n")

    def test_a_failed_check_is_told_on_the_run_s_page(self):
        self.check("one", True)
        self.assertTrue(self.check("two", False, "code 5").startswith("FAIL"))
        out = io.StringIO()
        self.assertEqual(preview_smoke.finish("the trial", ON_GITHUB, out), 1)
        self.assertIn("::error title=the trial%3A 1 of 2 checks failed::two  [code 5]", out.getvalue())
        elsewhere = io.StringIO()
        self.assertEqual(preview_smoke.finish("the trial", {}, elsewhere), 1)
        self.assertNotIn("::error", elsewhere.getvalue())

    def test_what_stops_a_trial_is_told_on_the_run_s_page_and_still_stops_it(self):
        def stops():
            raise SystemExit("the port is taken")
        out = io.StringIO()
        with self.assertRaises(SystemExit):
            preview_smoke.loudly("the trial", stops, ON_GITHUB, out)
        self.assertIn("::error title=the trial stopped::", out.getvalue())
        self.assertIn("the port is taken", out.getvalue())
        quiet = io.StringIO()
        with self.assertRaises(SystemExit):
            preview_smoke.loudly("the trial", lambda: sys.exit(1), ON_GITHUB, quiet)
        self.assertEqual(quiet.getvalue(), "")
        self.assertEqual(preview_smoke.loudly("the trial", lambda: 0, ON_GITHUB, quiet), 0)


class Icon(unittest.TestCase):
    def test_the_committed_icon_holds_a_picture_for_every_size(self):
        raw = Path(protected_files.ROOT, preview_icon.OUT).read_bytes()
        reserved, kind, count = struct.unpack_from("<HHH", raw, 0)
        self.assertEqual((reserved, kind, count), (0, 1, len(preview_icon.SIZES)))
        sizes = []
        for index in range(count):
            width, height, _, _, planes, bits, length, at = struct.unpack_from("<BBBBHHII", raw, 6 + 16 * index)
            self.assertEqual(width, height)
            self.assertEqual((planes, bits), (1, 32))
            self.assertLessEqual(at + length, len(raw))
            size = width or 256
            sizes.append(size)
            is_png = raw[at:at + 8] == b"\x89PNG\r\n\x1a\n"
            self.assertEqual(is_png, size >= preview_icon.AS_PNG, size)
            if not is_png:
                self.assertEqual(struct.unpack_from("<Iii", raw, at), (40, size, size * 2))
        self.assertEqual(tuple(sizes), preview_icon.SIZES)

    def test_the_icon_is_drawn_from_the_tab_icon_s_numbers(self):
        page = Path(protected_files.ROOT, "crates/xenon-ui/src/lib.rs").read_text(encoding="utf-8")
        svg = page.split("pub const FAVICON_SVG")[1].split(");")[0]
        for needle in ('viewBox="0 0 %d %d"' % (preview_icon.BOX, preview_icon.BOX), 'rx="%d"' % preview_icon.CORNER,
                       'stop-color="%s"' % preview_icon.FROM, 'stop-color="%s"' % preview_icon.TO,
                       'd="%s"' % preview_icon.CHEVRONS, 'stroke-width="%d"' % preview_icon.STROKE):
            self.assertIn(needle, svg)
        self.assertEqual(preview_icon.lines("M1 2 L3 4 M5 6 L7 8 L9 10"),
                         [[(1.0, 2.0), (3.0, 4.0)], [(5.0, 6.0), (7.0, 8.0), (9.0, 10.0)]])

    def test_an_ico_file_is_laid_out_as_windows_reads_it(self):
        raw = preview_icon.ico([(16, b"A" * 5), (256, b"B" * 7)])
        self.assertEqual(struct.unpack_from("<HHH", raw, 0), (0, 1, 2))
        self.assertEqual(struct.unpack_from("<BBBBHHII", raw, 6), (16, 16, 0, 0, 1, 32, 5, 38))
        self.assertEqual(struct.unpack_from("<BBBBHHII", raw, 22), (0, 0, 0, 0, 1, 32, 7, 43))
        self.assertEqual(raw[38:], b"A" * 5 + b"B" * 7)


if __name__ == "__main__":
    unittest.main()
