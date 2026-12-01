"""rustfmt every tracked Rust file EXCEPT the ones the unmerged fidelity
line also changed. Each file goes through rustfmt on standard input, so a
file's `mod` declarations are never followed into a protected file."""
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
HERE = os.path.dirname(os.path.abspath(__file__))
protected = {l.strip() for l in open(os.path.join(HERE, "protected-files.txt"), encoding="utf-8") if l.strip()}
files = subprocess.run(["git", "ls-files", "*.rs"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")
only = sys.argv[1:]
changed, skipped, failed = [], [], []
for rel in filter(None, files):
    if only and not any(rel.startswith(p) for p in only):
        continue
    if rel in protected:
        skipped.append(rel)
        continue
    path = os.path.join(ROOT, rel)
    src = open(path, encoding="utf-8", newline="").read()
    run = subprocess.run(["rustfmt", "--edition", "2021"], cwd=ROOT, input=src, capture_output=True, text=True, encoding="utf-8")
    if run.returncode != 0:
        failed.append((rel, run.stderr[:200]))
        continue
    if run.stdout != src:
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(run.stdout)
        changed.append(rel)
print(f"formatted {len(changed)} file(s); left {len(skipped)} protected file(s) alone; {len(failed)} failed")
for rel, why in failed:
    print("FAILED", rel, why)
for rel in changed:
    print("  ", rel)
