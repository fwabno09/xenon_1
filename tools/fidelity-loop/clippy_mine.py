"""Show only the clippy/rustc messages that land on lines THIS branch added (git diff -U0 vs BASE).

usage: python -I clippy_mine.py REPO CLIPPY_SHORT_LOG [BASE_REF]
"""
import os
import re
import subprocess
import sys

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
repo, log = sys.argv[1], sys.argv[2]
base = sys.argv[3] if len(sys.argv) > 3 else "HEAD"
diff = subprocess.run(["git", "-C", repo, "diff", "-U0", "--no-color", base], capture_output=True, text=True,
                      encoding="utf-8", errors="replace", check=True).stdout
added = {}
cur = None
for line in diff.splitlines():
    if line.startswith("+++ b/"):
        cur = line[6:].replace("/", os.sep)
        added.setdefault(cur, [])
    m = re.match(r"@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", line)
    if m and cur:
        start = int(m.group(1))
        n = int(m.group(2)) if m.group(2) is not None else 1
        if n:
            added[cur].append((start, start + n - 1))
hits = 0
seen = set()
for line in open(log, encoding="utf-8", errors="replace"):
    m = re.match(r"^(\S+?):(\d+):(\d+): (warning|error): (.*)$", line.rstrip())
    if not m:
        continue
    f, ln, _, level, msg = m.groups()
    f = f.replace("/", os.sep)
    for rng in added.get(f, []):
        if rng[0] <= int(ln) <= rng[1]:
            key = (f, ln, msg)
            if key not in seen:
                seen.add(key)
                hits += 1
                print(f"{f}:{ln}: {level}: {msg}")
print(f"{hits} message(s) on added lines")
