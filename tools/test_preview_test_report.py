#!/usr/bin/env python3
"""Tests for tools/preview_test_report.py: a failed run of the workspace's
tests says which tests failed, on the run's own page (SPEC-18 REL-REQ-7:
the gates a preview passes are to be readable, also when one is red).

The run in these tests is text in the shape `cargo test` and the test
binaries print; nothing is compiled.

Run: python tools/test_preview_test_report.py
"""
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_test_report as report  # noqa: E402

GREEN = "\x1b[1m\x1b[32m"
RUN = """\
   Compiling xenon-viewer v0.1.0 (D:\\a\\x\\x\\crates\\xenon-viewer)
    Finished `test` profile [unoptimized] target(s) in 1m 02s
     Running unittests src\\lib.rs (target\\debug\\deps\\xenon_core-0a1b.exe)

running 2 tests
test model::reads_a_slide ... ok
test model::keeps_the_order ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests\\launching.rs (target\\debug\\deps\\launching-9f8e.exe)

running 3 tests
test a_bare_start_opens_the_browser ... ok
test a_second_start_shows_the_first ... FAILED
test a_refused_start_says_why ... FAILED

failures:

---- a_second_start_shows_the_first stdout ----

thread 'a_second_start_shows_the_first' panicked at crates\\xenon-viewer\\tests\\launching.rs:42:5:
assertion `left == right` failed
  left: 1
 right: 0
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- a_refused_start_says_why stdout ----
error: this line is the test's own, not cargo's
thread 'a_refused_start_says_why' panicked at crates\\xenon-viewer\\tests\\launching.rs:77:9:
the window said nothing


failures:
    a_second_start_shows_the_first
    a_refused_start_says_why

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.20s

error: test failed, to rerun pass `-p xenon-viewer --test launching`
   Doc-tests xenon_core

running 1 test
test crates\\xenon-core\\src\\lib.rs - open (line 12) ... FAILED

failures:

---- crates\\xenon-core\\src\\lib.rs - open (line 12) stdout ----
Test executable failed (exit code: 101).

failures:
    crates\\xenon-core\\src\\lib.rs - open (line 12)

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.30s

error: doctest failed, to rerun pass `-p xenon-core --doc`
error: 2 targets failed:
    `-p xenon-viewer --test launching`
    `-p xenon-core --doc`
"""
LAUNCHING = "tests\\launching.rs (target\\debug\\deps\\launching-9f8e.exe)"


def lines(text=RUN):
    return [line + "\r\n" for line in text.split("\n")]


class Reading(unittest.TestCase):
    def test_each_failed_test_is_found_with_its_binary_and_what_it_said(self):
        found, errors = report.failures(lines())
        self.assertEqual([(f.target, f.test) for f in found], [
            (LAUNCHING, "a_second_start_shows_the_first"),
            (LAUNCHING, "a_refused_start_says_why"),
            ("xenon_core", "crates\\xenon-core\\src\\lib.rs - open (line 12)")])
        self.assertEqual(found[0].said[0],
                         "thread 'a_second_start_shows_the_first' panicked at "
                         "crates\\xenon-viewer\\tests\\launching.rs:42:5:")
        self.assertEqual(found[0].said[-1],
                         "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace")
        self.assertEqual(found[1].said, ("error: this line is the test's own, not cargo's",
                                         "thread 'a_refused_start_says_why' panicked at "
                                         "crates\\xenon-viewer\\tests\\launching.rs:77:9:",
                                         "the window said nothing"))
        self.assertEqual(found[2].said, ("Test executable failed (exit code: 101).",))
        self.assertEqual(errors, [], "cargo's lines that only repeat that tests failed are not errors of its own")

    def test_cargo_s_colours_do_not_hide_a_line(self):
        coloured = RUN.replace("     Running", GREEN + "     Running\x1b[0m")
        self.assertEqual(report.failures(lines(coloured)), report.failures(lines()))

    def test_a_run_that_does_not_compile_gives_the_compiler_s_errors(self):
        text = ("   Compiling xenon-core v0.1.0\n"
                "error[E0425]: cannot find value `x` in this scope\n"
                " --> crates\\xenon-core\\src\\lib.rs:3:5\n"
                "error: could not compile `xenon-core` (lib test) due to 1 previous error\n")
        found, errors = report.failures(lines(text))
        self.assertEqual(found, [])
        self.assertEqual(errors, ["error[E0425]: cannot find value `x` in this scope",
                                  "error: could not compile `xenon-core` (lib test) due to 1 previous error"])

    def test_a_green_run_gives_nothing(self):
        text = "running 1 test\ntest a ... ok\n\ntest result: ok. 1 passed; 0 failed\n"
        self.assertEqual(report.failures(lines(text)), ([], []))


class Telling(unittest.TestCase):
    def setUp(self):
        self.found, self.errors = report.failures(lines())

    def test_a_command_is_one_line_with_its_special_characters_coded(self):
        line = report.annotation("failed: a::b, c", "50% of it\nsecond line\r")
        self.assertEqual(line, "::error title=failed%3A a%3A%3Ab%2C c::50%25 of it%0Asecond line%0D")

    def test_the_first_annotation_names_every_failed_test(self):
        first = report.annotations(self.found, self.errors)[0]
        self.assertTrue(first.startswith("::error title=3 failed tests::"))
        for failure in self.found:
            self.assertIn(failure.test, first)
        self.assertEqual(first.count("\n"), 0)

    def test_then_one_for_each_test_with_what_it_said_and_one_for_cargo_s_errors(self):
        told = report.annotations(self.found, self.errors)
        self.assertEqual(len(told), 4)
        self.assertTrue(told[1].startswith("::error title=failed%3A a_second_start_shows_the_first::"))
        self.assertIn("assertion `left == right` failed%0A  left: 1", told[1])
        self.assertIn("the window said nothing", told[2])
        with_errors = report.annotations(self.found, ["error: could not compile `xenon-core`"])
        self.assertEqual(with_errors[-1], "::error title=cargo's own errors::error: could not compile `xenon-core`")

    def test_no_more_than_ten_annotations_and_long_output_is_cut(self):
        many = [report.Failure("bin", "test_%02d" % i, tuple("line %d" % n for n in range(200))) for i in range(80)]
        told = report.annotations(many, ["error: something of cargo's"])
        self.assertEqual(len(told), 10)
        self.assertIn("... and 20 more", told[0])
        self.assertIn("test_59", told[0])
        self.assertNotIn("test_60", told[0])
        self.assertIn("line 13%0A(more in the job's summary and in its log)", told[1])
        self.assertNotIn("line 14", told[1])
        self.assertTrue(told[9].startswith("::error title=cargo's own errors::"))

    def test_one_failed_test_is_singular_and_a_silent_one_says_so(self):
        told = report.annotations([report.Failure("bin", "quiet", ())], [])
        self.assertTrue(told[0].startswith("::error title=1 failed test::"))
        self.assertIn("(the test printed nothing)", told[1])

    def test_nothing_recognised_gives_no_annotation(self):
        self.assertEqual(report.annotations([], []), [])

    def test_the_summary_holds_every_test_and_cuts_only_very_long_output(self):
        text = report.summary(self.found, ["error: could not compile `xenon-core`"])
        self.assertTrue(text.startswith("## The workspace's tests: 3 failed\n"))
        self.assertIn("### `a_refused_start_says_why`\n\nin `%s`\n\n```text\n" % LAUNCHING, text)
        self.assertIn("the window said nothing\n```", text)
        self.assertIn("### cargo's own errors", text)
        long = report.summary([report.Failure("bin", "long", tuple("line %d" % n for n in range(100)))], [])
        self.assertIn("line 59\n(40 more lines in the log)\n```", long)
        self.assertNotIn("line 60", long)


class Publishing(unittest.TestCase):
    def publish(self, environ, text=RUN):
        out = io.StringIO()
        report.publish(lines(text), environ, out)
        return out.getvalue()

    def test_on_github_the_annotations_are_printed_and_the_summary_is_added_to(self):
        with tempfile.TemporaryDirectory() as tmp:
            where = os.path.join(tmp, "summary.md")
            Path(where).write_text("what an earlier step wrote\n", encoding="utf-8")
            printed = self.publish({"GITHUB_ACTIONS": "true", "GITHUB_STEP_SUMMARY": where})
            written = Path(where).read_text(encoding="utf-8")
        self.assertIn("failed tests: 3; cargo's own errors: 0", printed)
        self.assertEqual(printed.count("::error "), 4)
        self.assertTrue(written.startswith("what an earlier step wrote\n## The workspace's tests: 3 failed\n"))

    def test_elsewhere_the_list_alone_is_printed(self):
        printed = self.publish({})
        self.assertIn("  a_refused_start_says_why  [%s]" % LAUNCHING, printed)
        self.assertNotIn("::error", printed)

    def test_a_failure_that_is_not_recognised_is_said_to_be(self):
        printed = self.publish({"GITHUB_ACTIONS": "true"}, "the process was stopped\n")
        self.assertIn("no failed test and no error was recognised", printed)
        self.assertNotIn("::error", printed)


if __name__ == "__main__":
    unittest.main()
