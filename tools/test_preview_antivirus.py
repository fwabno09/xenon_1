#!/usr/bin/env python3
"""Tests of tools/preview_antivirus.ps1, the trial of the installer where
Windows' antivirus is watching (SPEC-18 REL-REQ-7: the preview is tried as
packaged before it is published).

Windows and its antivirus are not here. What is tested is what the script
may and may not do to the computer it runs on, and where the workflow calls
it; what the antivirus makes of a build is seen on the runner alone.
"""
import os
import re
import shutil
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import protected_files  # noqa: E402

SCRIPT = "tools/preview_antivirus.ps1"
WORKFLOW = ".github/workflows/preview.yml"
# The industry's test file, in the two pieces the script keeps it in.
FIRST_PIECE = "X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-"
SECOND_PIECE = "STANDARD-ANTIVIRUS-TEST-FILE!$H+H*"


def code_of(text):
    """The script without its comment lines."""
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))


class Script(unittest.TestCase):
    def setUp(self):
        self.raw = Path(protected_files.ROOT, SCRIPT).read_bytes()
        self.text = self.raw.decode("utf-8")
        self.code = code_of(self.text)

    def test_it_runs_on_a_hosted_runner_and_refuses_anywhere_else(self):
        """It changes the antivirus' settings, so the first thing it does
        is to look where it is."""
        guard = self.code.index("if ($env:GITHUB_ACTIONS -ne 'true') {")
        refused = self.code.index("exit 2", guard)
        first_change = self.code.index("\nEnable-Antivirus\n")
        self.assertLess(guard, refused)
        self.assertLess(refused, first_change)
        for doing in ("Set-MpPreference", "Remove-MpPreference", "-SignatureUpdate", "WriteAllText"):
            for found in re.finditer(re.escape(doing), self.code):
                inside = self.code.rfind("\nfunction ", 0, found.start())
                self.assertNotEqual(inside, -1, doing)
                self.assertLess(self.code.rfind("\n}\n", 0, found.start()), inside, "%s outside a function" % doing)

    def test_it_switches_the_antivirus_on_and_nothing_off(self):
        self.assertNotRegex(self.code, r"Disable\w+\s*=\s*\$true")
        self.assertNotRegex(self.code, r"-Disable\w+\s+\$true")
        for never in ("Add-MpPreference", "-DisableRemediation", "Restore", "ThreatIDDefaultAction",
                      "Uninstall-WindowsFeature", "Stop-Service", "Set-Service"):
            self.assertNotIn(never, self.code, never)
        for setting in ("DisableRealtimeMonitoring", "DisableBehaviorMonitoring", "DisableBlockAtFirstSeen",
                        "DisableIOAVProtection"):
            self.assertIn("@{ %s = $false }" % setting, self.code)
        for exclusion in re.findall(r"\S+-MpPreference -Exclusion\w+", self.code):
            self.assertTrue(exclusion.startswith("Remove-MpPreference"), exclusion)

    def test_a_silent_antivirus_fails_the_trial(self):
        """One that does not report the standard test file cannot vouch
        for Xenon."""
        check = self.code[self.code.index("function Test-ReportsAtAll"):]
        check = check[:check.index("\n}\n")]
        self.assertIn("Add-Failure", check)
        self.assertIn("if ($failures.Count -gt 0) { exit 1 }", self.code)

    def test_a_report_a_lost_or_refused_program_and_a_silent_xenon_each_fail_it(self):
        """A program that the antivirus no longer lets anybody read fails
        the trial with no report in the log: on 2026-12-12 that was how
        six of the eight programs that runners stopped were found."""
        watch = self.code[self.code.index("function Watch-Installed"):]
        watch = watch[:watch.index("\n}\n")]
        self.assertEqual(watch.count("Add-Failure"), 6)
        self.assertIn("if ($click -eq 'ended') {", watch)
        self.assertIn("if ($found.Count -gt 0) {", watch)
        self.assertIn("if ($readable -eq 'gone') {", watch)
        self.assertIn("} elseif ($readable -ne 'yes') {", watch)
        self.assertIn("if ($listening -eq 0) {", watch)

    def test_the_click_cannot_wait_for_a_box_that_nobody_answers(self):
        """Windows shows a box, and waits, when it will not start a
        program. Nothing in the script may start anything through the
        shell without a limit: a step that waited told nothing until the
        job's own time limit."""
        self.assertNotIn("Start-Process", self.code)
        watch = self.code[self.code.index("function Watch-Installed"):]
        watch = watch[:watch.index("\n}\n")]
        self.assertIn("Start-WithAClick $lnk 30", watch)
        click = self.code[self.code.index("function Start-WithAClick"):]
        click = click[:click.index("\n}\n")]
        self.assertIn("Start-Bounded $shell", click)

    def test_the_test_file_is_not_in_the_script_in_one_piece(self):
        """Or the script would itself be the file an antivirus reports,
        on every computer that has the source."""
        self.assertIn("'%s'" % FIRST_PIECE, self.text)
        self.assertIn("'%s'" % SECOND_PIECE, self.text)
        self.assertNotIn(FIRST_PIECE + SECOND_PIECE, self.text)

    def test_the_script_has_only_plain_line_ends_and_no_tab(self):
        self.assertNotIn(b"\r", self.raw)
        self.assertNotIn(b"\t", self.raw)
        self.raw.decode("ascii")

    def test_powershell_can_read_it(self):
        shell = shutil.which("pwsh") or shutil.which("powershell")
        if not shell:
            self.skipTest("no PowerShell here")
        path = str(Path(protected_files.ROOT, SCRIPT))
        ask = ("$e = $null; $t = $null; "
               "[void][System.Management.Automation.Language.Parser]::ParseFile('%s', [ref]$t, [ref]$e); "
               "$e | ForEach-Object { $_.Message }; exit $e.Count" % path.replace("'", "''"))
        done = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", ask],
                              capture_output=True, text=True, timeout=120)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


class Workflow(unittest.TestCase):
    def setUp(self):
        self.text = Path(protected_files.ROOT, WORKFLOW).read_text(encoding="utf-8")

    def job(self, name):
        start = self.text.index("\n  %s:\n" % name)
        following = re.search(r"\n  [a-z-]+:\n", self.text[start + 1:])
        return self.text[start:start + 1 + following.start()] if following else self.text[start:]

    def test_the_installer_is_tried_under_the_antivirus_before_it_is_kept(self):
        package = self.job("package")
        compiled = package.index("tools/preview_installer.py compile")
        tried = package.index("tools/preview_installer.py try")
        watched = package.index(SCRIPT)
        kept = package.index("actions/upload-artifact")
        self.assertLess(compiled, tried)
        self.assertLess(tried, watched)
        self.assertLess(watched, kept)
        self.assertNotIn("continue-on-error", package)

    def test_nothing_is_published_that_was_not_tried(self):
        publish = self.job("publish")
        self.assertIn("needs: [package, tests]", publish)
        self.assertNotIn(SCRIPT, publish)

    def test_a_change_to_the_trial_runs_the_workflow(self):
        head = self.text[self.text.index("\non:\n"):self.text.index("\njobs:\n")]
        self.assertIn('- "%s"' % SCRIPT, head)


if __name__ == "__main__":
    unittest.main()
