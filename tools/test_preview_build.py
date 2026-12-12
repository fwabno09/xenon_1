#!/usr/bin/env python3
"""Tests for tools/preview_build.py: what cargo is told before it builds
the Windows preview (SPEC-18 REL-REQ-1, REL-REQ-2).

No compiler runs here. The tests look at the environment the tool would
hand to cargo, on made-up folders.

Run: python tools/test_preview_build.py
"""
import io
import os
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_build  # noqa: E402


class Remapping(unittest.TestCase):
    def test_the_general_rule_comes_first_because_the_last_match_wins(self):
        rules = preview_build.remap_rules("C:\\Users\\pat", "C:\\Users\\pat\\.cargo",
                                          "C:\\Users\\pat\\.rustup", "D:\\a\\xenon")
        self.assertEqual(rules, [("C:\\Users\\pat", "/home"), ("C:\\Users\\pat\\.cargo", "/cargo"),
                                 ("C:\\Users\\pat\\.rustup", "/rustup"), ("D:\\a\\xenon", "/xenon")])

    def test_an_unknown_place_gets_no_rule(self):
        self.assertEqual(preview_build.remap_rules("", "C:\\c", "", "D:\\x"), [("C:\\c", "/cargo"), ("D:\\x", "/xenon")])

    def test_the_flags_are_joined_so_that_a_space_in_a_path_survives(self):
        flags = preview_build.encoded_flags([("C:\\Users\\Jane Doe", "/home"), ("D:\\x", "/xenon")])
        self.assertEqual(flags.split("\x1f"),
                         ["--remap-path-prefix=C:\\Users\\Jane Doe=/home", "--remap-path-prefix=D:\\x=/xenon"])


class Linker(unittest.TestCase):
    """A folder with a MinGW compiler or linker in it is left out of PATH,
    so that the toolchain links with its own pieces everywhere."""

    def files(self, *present):
        return lambda path: path in present

    def test_folders_holding_a_mingw_compiler_or_linker_are_found(self):
        join = os.path.join
        is_file = self.files(join("C:\\mingw64\\bin", "gcc.exe"), join("C:\\perl\\c\\bin", "ld.exe"),
                             join("C:\\other", "x86_64-w64-mingw32-gcc.exe"), join("C:\\cargo\\bin", "cargo.exe"))
        dirs = ["C:\\cargo\\bin", "C:\\mingw64\\bin", "C:\\Windows", "C:\\perl\\c\\bin", "C:\\other", ""]
        self.assertEqual(preview_build.foreign_linker_dirs(dirs, is_file),
                         ["C:\\mingw64\\bin", "C:\\perl\\c\\bin", "C:\\other"])

    def test_nothing_is_left_out_when_there_is_none(self):
        self.assertEqual(preview_build.foreign_linker_dirs(["C:\\cargo\\bin", "C:\\Windows"], self.files()), [])

    # The folders of PATH in the two tests below have no drive letter: the
    # tests also run on Linux, where a colon separates the folders of PATH.
    CARGO, MINGW, WINDOWS = "cargo-bin", "mingw64-bin", "windows"

    def test_the_environment_for_cargo(self):
        mingw = os.path.join(self.MINGW, "gcc.exe")
        environ = {"PATH": os.pathsep.join([self.CARGO, self.MINGW, self.WINDOWS]),
                   "RUSTFLAGS": "-C something", "CARGO_HOME": "E:\\cargo-home", "KEPT": "yes"}
        env, left_out = preview_build.build_environment(environ, "D:\\a\\xenon", self.files(mingw))
        self.assertEqual(left_out, [self.MINGW])
        self.assertEqual(env["PATH"], os.pathsep.join([self.CARGO, self.WINDOWS]))
        self.assertNotIn("RUSTFLAGS", env)
        self.assertEqual(env["CARGO_INCREMENTAL"], "0")
        self.assertEqual(env["KEPT"], "yes")
        flags = env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
        self.assertEqual(len(flags), 4)
        self.assertTrue(flags[0].endswith("=/home"))
        self.assertEqual(flags[1], "--remap-path-prefix=E:\\cargo-home=/cargo")
        self.assertEqual(flags[3], "--remap-path-prefix=D:\\a\\xenon=/xenon")
        self.assertEqual(environ["RUSTFLAGS"], "-C something", "the caller's own environment is not changed")

    def test_for_the_tests_only_the_linker_is_arranged(self):
        """A test may find its files by its own source path, so the paths
        are left as they are when the workspace's tests are run."""
        mingw = os.path.join(self.MINGW, "gcc.exe")
        environ = {"PATH": os.pathsep.join([self.CARGO, self.MINGW]), "RUSTFLAGS": "-C something"}
        env, left_out = preview_build.build_environment(environ, "D:\\a\\xenon", self.files(mingw),
                                                        rewrite_paths=False)
        self.assertEqual(left_out, [self.MINGW])
        self.assertEqual(env["PATH"], self.CARGO)
        self.assertNotIn("CARGO_ENCODED_RUSTFLAGS", env)
        self.assertEqual(env["RUSTFLAGS"], "-C something")


class Running(unittest.TestCase):
    def test_what_a_command_prints_is_passed_on_and_kept_with_its_exit_code(self):
        """Both of its streams, in the order printed."""
        script = ("import sys; print('one'); sys.stdout.flush(); "
                  "print('two', file=sys.stderr); sys.stderr.flush(); print('three'); sys.exit(3)")
        passed_on = io.BytesIO()
        code, lines = preview_build.run_and_keep([sys.executable, "-c", script], os.getcwd(), dict(os.environ),
                                                 passed_on)
        self.assertEqual(code, 3)
        self.assertEqual([line.strip() for line in lines], ["one", "two", "three"])
        self.assertEqual(passed_on.getvalue().split(), [b"one", b"two", b"three"])


class Host(unittest.TestCase):
    def test_the_host_is_read_from_what_rustc_prints(self):
        text = ("rustc 1.97.1 (8bab26f4f 2026-07-01)\nbinary: rustc\ncommit-hash: 8bab26f4f\n"
                "host: x86_64-pc-windows-gnu\nrelease: 1.97.1\nLLVM version: 21.1.0\n")
        self.assertEqual(preview_build.host_of(text), "x86_64-pc-windows-gnu")
        self.assertEqual(preview_build.host_of(text.replace("windows-gnu", "windows-msvc")), "x86_64-pc-windows-msvc")
        self.assertEqual(preview_build.host_of("rustc 1.97.1\n"), "")


if __name__ == "__main__":
    unittest.main()
