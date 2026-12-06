#!/usr/bin/env python3
"""rustfmt gate: every Rust file is formatted, except the protected ones.

This is `cargo fmt --check` with one documented exception. It runs
`cargo fmt --check -- -l`, which makes rustfmt print the name of every file
it would change (and change nothing), and then sorts those files in two:

  * a file on the protected list (tools/protected_files.py) cannot be
    formatted on this line, so it is reported and excused;
  * any other file fails the gate.

rustfmt failing to read a file at all (a syntax error) fails the gate too,
whatever file it is in: in that case rustfmt lists nothing for the crate,
so there is no list to trust.

To format what this gate asks for, without touching a protected file:
    python tools/refactor/fmt_safe.py <path prefix> ...
(never `cargo fmt` over the whole workspace: it would rewrite the
protected files as well).

Usage: python tools/check_fmt.py
Exit 0: nothing outside the protected list would change.
Exit 1: files outside the protected list are not formatted (each printed).
Exit 2: cargo or rustfmt could not do the check (its messages are printed).
"""
import subprocess
import sys

import protected_files

COMMAND = ["cargo", "fmt", "--check", "--", "-l"]


def listed_files(stdout, root):
    """The files rustfmt would change, repository-relative, sorted.

    Raises ValueError for an output line that is not the name of a Rust
    file: this gate reads a list of names and must not guess at anything
    else rustfmt might print there."""
    files = set()
    for line in stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        if not line.endswith(".rs"):
            raise ValueError(f"not a Rust file name in rustfmt's list: {line!r}")
        files.add(protected_files.repo_relative(line, root))
    return sorted(files)


def split(files, protected):
    """(files that fail the gate, files that are excused)."""
    return ([f for f in files if f not in protected],
            [f for f in files if f in protected])


def main(argv=None, run=subprocess.run, root=protected_files.ROOT):
    if argv:  # the gate takes no option; anything else is a request for help
        print(__doc__)
        return 0 if argv[0] in ("-h", "--help") else 2
    try:
        done = run(COMMAND, cwd=root, capture_output=True, text=True, encoding="utf-8")
    except OSError as e:
        print(f"check_fmt: cannot run `{' '.join(COMMAND)}`: {e}", file=sys.stderr)
        return 2
    if done.returncode != 0 and done.stderr.strip():
        print(done.stderr, file=sys.stderr, end="")
        print("check_fmt: rustfmt reported an error; nothing was checked", file=sys.stderr)
        return 2
    try:
        files = listed_files(done.stdout, root)
    except ValueError as e:
        print(f"check_fmt: {e}", file=sys.stderr)
        return 2
    if done.returncode != 0 and not files:
        print(f"check_fmt: `{' '.join(COMMAND)}` failed (exit {done.returncode}) "
              "without naming a file", file=sys.stderr)
        return 2
    failing, excused = split(files, protected_files.load(root))
    if excused:
        protected_files.notice(
            f"rustfmt: {len(excused)} protected file(s) are not formatted, excused "
            f"{protected_files.UNTIL}", excused)
    for name in failing:
        print(f"not formatted: {name}", file=sys.stderr)
    if failing:
        print(f"check_fmt: {len(failing)} file(s) need formatting -- "
              "python tools/refactor/fmt_safe.py <path prefix>", file=sys.stderr)
        return 1
    print("check_fmt: every file outside the protected list is formatted")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
