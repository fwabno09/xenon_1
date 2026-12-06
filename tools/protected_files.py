#!/usr/bin/env python3
"""The files this line may not touch yet, and what CI excuses because of it.

`tools/refactor/protected-files.txt` lists the files the unmerged
`fidelity/vertical-glyph-fit` line also changed (docs/ENGINEERING.md, "What
is left"). Nothing on this line alters one of them until the two lines are
integrated, so a gate cannot ask for one of them to be fixed here. The
gates that would otherwise fail on them read the list through this module
and excuse exactly those files, and nothing else:

  * tools/check_fmt.py      -- a protected file that is not rustfmt-clean;
  * tools/check_clippy.py   -- a clippy or compiler warning inside a
                               protected file;
  * tools/freshness.py      -- a stored derived file that is protected and
                               whose input has moved on (the test matrix).

Every excuse is printed, and on GitHub Actions also raised as a notice on
the run's summary page, so a green run says what it did not check.

The excuses end by themselves: an empty or missing list excuses nothing.
Emptying the list is part of integrating the fidelity line; from that
commit on, the three gates above are hard for every file.

Usage: python tools/protected_files.py     (prints how many are listed)
"""
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
LIST_PATH = "tools/refactor/protected-files.txt"
UNTIL = "until the fidelity line is integrated (" + LIST_PATH + ")"


def load(root=ROOT):
    """The protected paths, repository-relative with forward slashes.

    Empty when the list is missing or holds no path: after the integration
    the list is emptied or removed, and either one means "nothing is
    excused"."""
    path = os.path.join(root, *LIST_PATH.split("/"))
    try:
        with open(path, encoding="utf-8") as f:
            lines = [line.strip() for line in f]
    except FileNotFoundError:
        return frozenset()
    return frozenset(line for line in lines if line and not line.startswith("#"))


def _forward(path):
    """`path` with forward slashes, without Windows' `\\\\?\\` prefix."""
    path = path.replace("\\", "/")
    return path[4:] if path.startswith("//?/") else path


def repo_relative(path, root=ROOT):
    """The repository-relative, forward-slash form of a path a tool printed.

    rustfmt prints absolute paths (on Windows as `\\\\?\\C:\\...`), rustc
    prints workspace-relative ones with the platform's separator. A path
    outside `root` is returned as it is, slashes normalised, so it can
    never match a protected path by accident."""
    p = _forward(path)
    while p.startswith("./"):
        p = p[2:]
    # `root` as it was given, then as the tools canonicalise it (a tool
    # prints the real path, which differs behind a link or a junction).
    for base in (root, os.path.abspath(root), os.path.realpath(root)):
        r = _forward(str(base)).rstrip("/") + "/"
        drive = len(r) > 1 and r[1] == ":"  # Windows: compare case-insensitively
        if (p.lower() if drive else p).startswith(r.lower() if drive else r):
            return p[len(r):]
    return p


def notice(message, details=()):
    """Print an excuse and its details; on GitHub Actions also raise the
    message as a notice.

    The notice shows on the run's summary page, so that what a green run
    left unchecked is visible without opening a log; the details (which
    files, which lints) stay in the log."""
    print(message)
    for line in details:
        print(f"  {line}")
    if os.environ.get("GITHUB_ACTIONS") == "true":
        escaped = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print("::notice::" + escaped)
    sys.stdout.flush()  # keep the excuse ahead of what a gate then prints as errors


def main():
    listed = load()
    print(f"{len(listed)} protected file(s) listed in {LIST_PATH}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
