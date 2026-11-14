"""Quick A/B on SELECTED slides: render them with a built exe, score them, compare with a base CSV.

usage: python -I ab_sel.py EXE OUT_DIR BASE_CSV NAME_SUBSTRING [NAME_SUBSTRING ...]

A slide is selected when its name contains any of the substrings. Renders with 8 workers at scale 1.0 (like fleet2/render_gt.py), scores with fid2.
"""
import csv
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fid2
import render_gt

exe, out, base_csv = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3]
subs = sys.argv[4:]
os.makedirs(out, exist_ok=True)
base = {r["name"]: float(r["blur"]) for r in csv.DictReader(open(base_csv, encoding="utf-8-sig"))}
jobs = [j for j in render_gt.jobs() if any(s in j[0] for s in subs)]


def run(job):
    name, src, n = job
    dst = os.path.join(out, name + ".png")
    subprocess.run([exe, "render", src, "--slide", str(n), "--scale", "1.0", "-o", dst], capture_output=True, timeout=300)
    return name


with ThreadPoolExecutor(8) as ex:
    names = list(ex.map(run, jobs))
tot = 0.0
for n in sorted(names):
    r = fid2.analyze(n, out)
    after = r["blur_abs"] if r else float("nan")
    before = base.get(n, float("nan"))
    tot += after - before
    print("  %-60s %8.4f -> %8.4f  %+8.4f" % (n, before, after, after - before))
print("selected %d slides, aggregate delta %+.4f" % (len(names), tot))
