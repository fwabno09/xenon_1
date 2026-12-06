#!/usr/bin/env python3
"""clippy gate: no warning anywhere, except inside the protected files.

This is `cargo clippy --workspace --all-targets -- -D warnings` with one
documented exception. `-D warnings` itself cannot be used while protected
files carry warnings: it stops at the first crate that has one, and the
crates behind it are then never looked at. So the gate runs clippy without
it, takes every diagnostic cargo reports (`--message-format=json`), and
sorts them by the file their primary span is in:

  * a warning inside a file on the protected list
    (tools/protected_files.py) cannot be fixed on this line, so it is
    counted and excused;
  * any other warning fails the gate, as `-D warnings` would make it.

An error is never excused: a build that does not compile, or a lint the
workspace denies (`unwrap_used`, `expect_used`, `unsafe_code`), makes cargo
itself fail, and then the gate fails whichever file it is in.

Usage: python tools/check_clippy.py
Exit 0: no finding outside the protected list, and cargo succeeded.
Exit 1: findings outside the protected list (each printed as rustc
        renders it), or cargo failed.
Exit 2: cargo could not be run.
"""
import collections
import json
import re
import subprocess
import sys

import protected_files

COMMAND = ["cargo", "clippy", "--workspace", "--all-targets", "--locked",
           "--message-format=json"]

Finding = collections.namedtuple("Finding", "file line column lint level message rendered")

# rustc's closing lines ("3 warnings emitted", "aborting due to 2 previous
# errors"): counts of the diagnostics already taken, not findings.
_SUMMARY = re.compile(r"^(\d+ warnings? emitted|aborting due to )")


def findings(stdout, root):
    """Every distinct warning or error in cargo's JSON output, in order.

    A file compiled for two targets (the library and its unit tests)
    reports each diagnostic twice; it is one finding. A diagnostic with no
    place in a file is kept with an empty file name, so it can never be
    taken for a protected one."""
    seen, found = set(), []
    for raw in stdout.splitlines():
        if not raw.startswith("{"):
            continue
        try:
            record = json.loads(raw)
        except ValueError:
            continue
        if record.get("reason") != "compiler-message":
            continue
        message = record.get("message") or {}
        level = message.get("level", "")
        if not (level == "warning" or level.startswith("error")):
            continue
        text = message.get("message", "")
        primary = [s for s in message.get("spans") or [] if s.get("is_primary")]
        if not primary and _SUMMARY.match(text):
            continue
        span = primary[0] if primary else {}
        finding = Finding(
            file=protected_files.repo_relative(span.get("file_name", ""), root),
            line=span.get("line_start", 0),
            column=span.get("column_start", 0),
            lint=(message.get("code") or {}).get("code") or "",
            level=level,
            message=text,
            rendered=message.get("rendered") or text,
        )
        key = finding[:6]
        if key not in seen:
            seen.add(key)
            found.append(finding)
    return found


def split(found, protected):
    """(findings that fail the gate, findings that are excused).

    Only a warning inside a protected file is excused."""
    failing, excused = [], []
    for f in found:
        (excused if f.level == "warning" and f.file in protected else failing).append(f)
    return failing, excused


def excuse(excused):
    """(one line saying how much was excused, the lines saying where and
    which lints)."""
    files = collections.Counter(f.file for f in excused)
    lints = collections.Counter(f.lint or "(no lint name)" for f in excused)
    return (f"clippy: {len(excused)} warning(s) in {len(files)} protected file(s), excused "
            f"{protected_files.UNTIL}",
            [f"{n:3d} in {name}" for name, n in sorted(files.items())]
            + [f"{n:3d} of {name}" for name, n in sorted(lints.items())])


def main(argv=None, run=subprocess.run, root=protected_files.ROOT):
    if argv:  # the gate takes no option; anything else is a request for help
        print(__doc__)
        return 0 if argv[0] in ("-h", "--help") else 2
    try:
        # cargo's progress goes straight to the terminal; only the JSON is kept.
        done = run(COMMAND, cwd=root, stdout=subprocess.PIPE, text=True, encoding="utf-8")
    except OSError as e:
        print(f"check_clippy: cannot run `{' '.join(COMMAND)}`: {e}", file=sys.stderr)
        return 2
    failing, excused = split(findings(done.stdout, root), protected_files.load(root))
    if excused:
        protected_files.notice(*excuse(excused))
    for f in failing:
        print(f.rendered.rstrip() + "\n", file=sys.stderr)
    if failing:
        print(f"check_clippy: {len(failing)} finding(s) outside the protected list",
              file=sys.stderr)
    if done.returncode != 0:
        print(f"check_clippy: cargo clippy failed (exit {done.returncode})", file=sys.stderr)
    if failing or done.returncode != 0:
        return 1
    print("check_clippy: no finding outside the protected list")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
