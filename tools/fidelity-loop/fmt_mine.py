"""Show only the rustfmt differences that fall inside lines THIS branch changed.

usage: python -I fmt_mine.py REPO_DIR RELATIVE_FILE [BASE_REF]

The checkout is not rustfmt-clean (never `cargo fmt --all`), so a plain
`rustfmt --check` is mostly noise. This formats a COPY of the file, diffs the
working file against it, and prints just the formatter hunks whose
original-line range overlaps a line the branch changed relative to BASE_REF
(default HEAD).
"""
import difflib
import os
import re
import subprocess
import sys
import tempfile


def main():
    repo, rel = sys.argv[1], sys.argv[2]
    base = sys.argv[3] if len(sys.argv) > 3 else "HEAD"
    path = os.path.join(repo, rel)
    work = open(path, "rb").read().decode("utf-8")
    # lines changed by this branch (new-file numbering)
    out = subprocess.run(["git", "-C", repo, "diff", "-U0", "--no-color", base, "--", rel],
                         capture_output=True, text=True, check=True).stdout
    mine = set()
    for m in re.finditer(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", out, re.M):
        start = int(m.group(1))
        n = int(m.group(2)) if m.group(2) is not None else 1
        mine.update(range(start, start + n))
    with tempfile.TemporaryDirectory() as td:
        copy = os.path.join(td, "f.rs")
        open(copy, "wb").write(work.encode("utf-8"))
        cfg = os.path.join(repo, "rustfmt.toml")
        subprocess.run(["rustfmt", "--edition", "2021", "--config-path", cfg, copy], check=True,
                       capture_output=True)
        fmt = open(copy, "rb").read().decode("utf-8")
    a = work.splitlines(keepends=True)
    b = fmt.splitlines(keepends=True)
    sm = difflib.SequenceMatcher(None, a, b, autojunk=False)
    shown = 0
    for tag, i1, i2, j1, j2 in sm.get_opcodes():
        if tag == "equal":
            continue
        lines = set(range(i1 + 1, i2 + 1)) or {i1 + 1}
        if lines & mine:
            shown += 1
            print(f"--- hunk at original lines {i1 + 1}-{i2}")
            for ln in a[i1:i2]:
                print("-" + ln.rstrip("\n"))
            for ln in b[j1:j2]:
                print("+" + ln.rstrip("\n"))
    print(f"{shown} formatter hunk(s) overlap this branch's changes")


main()
