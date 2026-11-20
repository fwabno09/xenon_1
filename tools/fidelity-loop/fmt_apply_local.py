"""Apply only the rustfmt hunks whose ORIGINAL lines are ALL lines this branch changed (git diff -U0 vs BASE): a hunk that also touches untouched code is reported, not applied.

usage: python -X utf8 -I fmt_apply_local.py REPO REL [BASE_REF] [--dry]
Works on LF and pure-CRLF files (formats an LF copy, writes back with the file's own endings). ALWAYS `cargo check` afterwards: this applies a SUBSET of rustfmt's hunks.
"""
import difflib
import os
import re
import subprocess
import sys
import tempfile

repo, rel = sys.argv[1], sys.argv[2]
base = sys.argv[3] if len(sys.argv) > 3 and not sys.argv[3].startswith("--") else "HEAD"
dry = "--dry" in sys.argv
path = os.path.join(repo, *rel.split("/"))
raw = open(path, "rb").read()
crlf = raw.count(b"\r\n")
assert crlf == 0 or crlf == raw.count(b"\n"), "mixed endings"
text = raw.decode("utf-8").replace("\r\n", "\n")
lines = text.split("\n")

# changed lines (1-based, new side) vs base
out = subprocess.run(["git", "-C", repo, "diff", "-U0", base, "--", rel], capture_output=True, text=True, encoding="utf-8").stdout
changed = set()
for m in re.finditer(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", out, re.M):
    start, n = int(m.group(1)), int(m.group(2) or 1)
    changed.update(range(start, start + n))
if rel.endswith("render_reflection_e2e.rs"):
    changed = set(range(1, len(lines) + 1))

with tempfile.TemporaryDirectory() as td:
    tmp = os.path.join(td, "f.rs")
    open(tmp, "w", encoding="utf-8", newline="\n").write(text)
    cfg = None
    for cand in ("rustfmt.toml", ".rustfmt.toml"):
        if os.path.exists(os.path.join(repo, cand)):
            cfg = os.path.join(repo, cand)
    cmd = ["rustfmt", "--edition", "2021", "--emit", "files"]
    if cfg:
        cmd += ["--config-path", cfg]
    cmd.append(tmp)
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
    formatted = open(tmp, encoding="utf-8").read().split("\n")

sm = difflib.SequenceMatcher(a=lines, b=formatted, autojunk=False)
result = []
applied = skipped = 0
pos = 0
for tag, i1, i2, j1, j2 in sm.get_opcodes():
    if tag == "equal":
        result.extend(lines[i1:i2])
        continue
    orig_range = set(range(i1 + 1, i2 + 1))
    mine = (orig_range and orig_range <= changed) or (not orig_range and (i1 in changed or i1 + 1 in changed))
    # A hunk that only DELETES non-blank lines, or only INSERTS them, is one half of a move (rustfmt re-sorting a `use` line): applying one half without the other loses
    # the line. Neither half is applied; the move is reported.
    gone = [l for l in lines[i1:i2] if l.strip()]
    come = [l for l in formatted[j1:j2] if l.strip()]
    if mine and bool(gone) != bool(come):
        mine = False
        skipped += 1
        print(f"SKIPPED half of a move at original lines {i1 + 1}-{i2}: {(gone or come)[0].strip()[:80]}")
        result.extend(lines[i1:i2])
        continue
    if mine:
        result.extend(formatted[j1:j2])
        applied += 1
    else:
        # does it overlap my lines at all?  report
        if orig_range & changed:
            skipped += 1
            print(f"SKIPPED hunk at original lines {i1 + 1}-{i2} (touches {len(orig_range - changed)} untouched lines)")
        result.extend(lines[i1:i2])
print(f"{rel}: applied {applied} hunk(s), skipped {skipped} overlapping hunk(s)")
if not dry and applied:
    new_text = "\n".join(result)
    if crlf:
        new_text = new_text.replace("\n", "\r\n")
    open(path, "wb").write(new_text.encode("utf-8"))
