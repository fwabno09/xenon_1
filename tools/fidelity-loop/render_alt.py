"""Render the scored slides of ALTERNATE copies of decks (same relative paths under ALT_DIR), score them, compare with a baseline CSV.
usage: python -I render_alt.py EXE ALT_DIR OUT_DIR BASE_CSV"""
import csv, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2, render_gt
exe, alt, out, base_csv = [os.path.abspath(a) for a in sys.argv[1:5]]
os.makedirs(out, exist_ok=True)
base = {r["name"]: float(r["blur"]) for r in csv.DictReader(open(base_csv, encoding="utf-8-sig"))}
jobs = []
for name, src, n in render_gt.jobs():
    rel = os.path.relpath(src, render_gt.TE)
    p = os.path.join(alt, rel)
    if os.path.exists(p):
        jobs.append((name, p, n))
def run(job):
    name, src, n = job
    dst = os.path.join(out, name + ".png")
    subprocess.run([exe, "render", src, "--slide", str(n), "--scale", "1.0", "-o", dst], capture_output=True, timeout=300)
    return name
with ThreadPoolExecutor(8) as ex:
    names = list(ex.map(run, jobs))
tot = 0.0; better = worse = 0; rows = []
for n in sorted(names):
    r = fid2.analyze(n, out)
    after = r["blur_abs"] if r else float("nan")
    before = base.get(n, float("nan"))
    d = after - before
    tot += d
    if d < -0.0005: better += 1
    elif d > 0.0005: worse += 1
    rows.append((d, n, before, after))
for d, n, b, a in sorted(rows)[:15]: print("  %-60s %8.4f -> %8.4f  %+8.4f" % (n, b, a, d))
print("  ...")
for d, n, b, a in sorted(rows)[-8:]: print("  %-60s %8.4f -> %8.4f  %+8.4f" % (n, b, a, d))
print("slides %d  better %d  worse %d  aggregate delta %+.4f" % (len(names), better, worse, tot))
