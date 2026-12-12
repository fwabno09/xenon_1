#!/usr/bin/env python3
"""What failed in a `cargo test` run, said where anybody can read it.

On GitHub a job's log is shown only to somebody who is signed in. The
page of the run and the job's annotations are public. So when the
workspace's tests fail in the preview workflow, which tests failed and
what each one said goes there as well: one annotation that names them
all, one for each of the first few with what it printed, and a section in
the job's summary with every one of them. The log itself is unchanged.

`failures` reads what cargo and the test binaries print:

         Running tests\\launching.rs (target\\debug\\deps\\launching-0a1b.exe)
    test a_second_start_shows_the_first ... FAILED
    ---- a_second_start_shows_the_first stdout ----
    thread '...' panicked at ...
    test result: FAILED. 8 passed; 1 failed; ...
    error: could not compile `xenon-core` (lib test) due to 1 previous error

Used by tools/preview_build.py --tests. Not a gate by itself: it changes
no result, it only says more about a failed one.
"""
import os
import re
import sys
from typing import NamedTuple

ANSI = re.compile("\x1b\\[[0-9;]*[A-Za-z]")
RUNNING = re.compile(r"^\s*(?:Running|Doc-tests)\s+(.+)$")
FAILED = re.compile(r"^test (.+) \.\.\. FAILED$")
BLOCK = re.compile(r"^---- (.+) stdout ----$")
ERROR = re.compile(r"^error(\[E\d+\])?: ")
# What cargo adds for a failed test binary, and at the end of the run.
ECHO = re.compile(r"^error: ((doc)?test failed, to rerun pass|\d+ targets? failed)")
# GitHub shows ten error annotations a step: one names every failed test,
# the others carry what a test said.
TOLD_IN_FULL = 9
NAMED = 60
LINES_TOLD, CHARS_TOLD = 14, 900
LINES_IN_SUMMARY = 60


class Failure(NamedTuple):
    """One failed test: the test binary cargo was running, the test's
    name, and the lines the test printed."""

    target: str
    test: str
    said: tuple


def plain(line):
    return ANSI.sub("", line).rstrip("\r\n")


def failures(lines):
    """`(failed tests, other errors)` in what a `cargo test` run printed.

    The other errors are cargo's and the compiler's own (`error: ...`,
    `error[E0425]: ...`), without the lines in which cargo only repeats
    that tests failed."""
    target, block = "", None
    order, said, errors = [], {}, []
    for raw in lines:
        line = plain(raw)
        running, failed, began = RUNNING.match(line), FAILED.match(line), BLOCK.match(line)
        if running:
            target, block = running.group(1), None
        elif failed:
            order.append((target, failed.group(1)))
        elif began:
            block = (target, began.group(1))
            said[block] = []
        elif line == "failures:":
            block = None
        elif block is not None:
            said[block].append(line)
        elif ERROR.match(line) and not ECHO.match(line):
            errors.append(line)
    found = [Failure(where, test, tuple(trimmed(said.get((where, test), [])))) for where, test in order]
    return found, errors


def trimmed(lines):
    """Without the empty lines at either end."""
    lines = list(lines)
    while lines and not lines[0].strip():
        lines.pop(0)
    while lines and not lines[-1].strip():
        lines.pop()
    return lines


def annotation(title, message, level="error"):
    """A GitHub workflow command that puts an annotation on the run's page:
    an error, or with `level="notice"` a plain note."""
    def escaped(text, more=()):
        text = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        for char, code in more:
            text = text.replace(char, code)
        return text
    return "::%s title=%s::%s" % (level, escaped(title, ((":", "%3A"), (",", "%2C"))), escaped(message))


def excerpt(said):
    text = "\n".join(said[:LINES_TOLD])
    if len(said) > LINES_TOLD or len(text) > CHARS_TOLD:
        text = text[:CHARS_TOLD].rstrip() + "\n(more in the job's summary and in its log)"
    return text or "(the test printed nothing)"


def annotations(found, errors):
    """The annotations for a failed run, the one that names everything
    first. An empty list when nothing was recognised."""
    out = []
    if found:
        names = ["%s  [%s]" % (f.test, f.target) for f in found[:NAMED]]
        if len(found) > NAMED:
            names.append("... and %d more" % (len(found) - NAMED))
        out.append(annotation("%d failed test%s" % (len(found), "" if len(found) == 1 else "s"), "\n".join(names)))
        room = TOLD_IN_FULL - (1 if errors else 0)
        for f in found[:room]:
            out.append(annotation("failed: " + f.test, "%s\n%s" % (f.target, excerpt(f.said))))
    if errors:
        out.append(annotation("cargo's own errors", "\n".join(errors[:20])))
    return out


def summary(found, errors):
    """The section for the job's summary page, as Markdown."""
    parts = ["## The workspace's tests: %d failed" % len(found), ""]
    for f in found:
        said = list(f.said[:LINES_IN_SUMMARY])
        if len(f.said) > LINES_IN_SUMMARY:
            said.append("(%d more lines in the log)" % (len(f.said) - LINES_IN_SUMMARY))
        parts += ["### `%s`" % f.test, "", "in `%s`" % f.target, "", "```text", *said, "```", ""]
    if errors:
        parts += ["### cargo's own errors", "", "```text", *errors[:40], "```", ""]
    return "\n".join(parts)


def publish(lines, environ=os.environ, out=sys.stdout):
    """Say what failed in a run that printed `lines`. On GitHub Actions:
    annotations and the job's summary. Elsewhere: the list alone."""
    found, errors = failures(lines)
    if not found and not errors:
        print("no failed test and no error was recognised in what cargo printed", file=out)
        return
    print("failed tests: %d; cargo's own errors: %d" % (len(found), len(errors)), file=out)
    for f in found:
        print("  %s  [%s]" % (f.test, f.target), file=out)
    if environ.get("GITHUB_ACTIONS") == "true":
        for line in annotations(found, errors):
            print(line, file=out)
    where = environ.get("GITHUB_STEP_SUMMARY")
    if where:
        with open(where, "a", encoding="utf-8", newline="\n") as f:
            f.write(summary(found, errors) + "\n")
    out.flush()
