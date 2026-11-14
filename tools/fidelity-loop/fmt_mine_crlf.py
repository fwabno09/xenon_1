"""fmt_mine for a pure-CRLF file: format an LF copy, show/apply only the formatter hunks that overlap lines THIS branch changed.
usage: python -I fmt_mine_crlf.py REPO REL [--apply]"""
import difflib, os, re, subprocess, sys, tempfile
repo, rel = sys.argv[1], sys.argv[2]
apply = "--apply" in sys.argv
path = os.path.join(repo, rel)
raw = open(path, "rb").read()
assert raw.count(b"\r\n") == raw.count(b"\n"), "pure CRLF only"
work = raw.decode("utf-8").replace("\r\n", "\n")
out = subprocess.run(["git", "-C", repo, "diff", "-U0", "--no-color", "HEAD", "--", rel], capture_output=True, check=True).stdout.decode("utf-8", "replace")
mine = set()
for m in re.finditer(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", out, re.M):
    s = int(m.group(1)); n = int(m.group(2)) if m.group(2) is not None else 1
    mine.update(range(s, s + n))
with tempfile.TemporaryDirectory() as td:
    cp = os.path.join(td, "f.rs"); open(cp, "wb").write(work.encode("utf-8"))
    subprocess.run(["rustfmt", "--edition", "2021", "--config-path", os.path.join(repo, "rustfmt.toml"), cp], check=True, capture_output=True)
    fmt = open(cp, "rb").read().decode("utf-8")
a = work.splitlines(keepends=True); b = fmt.splitlines(keepends=True)
sm = difflib.SequenceMatcher(None, a, b, autojunk=False)
res = []; hits = 0
pos = 0
for tag, i1, i2, j1, j2 in sm.get_opcodes():
    if tag == "equal": continue
    rng = set(range(i1 + 1, max(i2, i1 + 1) + 1))
    if rng & mine:
        hits += 1
        print(f"--- hunk at original lines {i1 + 1}-{i2}"); print("".join("-" + l for l in a[i1:i2]) + "".join("+" + l for l in b[j1:j2]))
        res.append((i1, i2, b[j1:j2]))
print(hits, "hunk(s) overlap this branch's changes")
if apply and res:
    lines = a[:]
    for i1, i2, new in sorted(res, reverse=True): lines[i1:i2] = new
    open(path, "wb").write("".join(lines).replace("\n", "\r\n").encode("utf-8"))
    print("applied", len(res), "hunk(s)")
