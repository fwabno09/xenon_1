"""Score every point in a render directory. No derivation, no carry-over.

    python score_all.py <render_dir> <out.csv> [workers]
"""
import csv
import os
import sys
import time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2 as fid

d, out = sys.argv[1], sys.argv[2]
workers = int(sys.argv[3]) if len(sys.argv) > 3 else 8
names = sorted(f[:-4] for f in os.listdir(d) if f.endswith(".png"))
print("points", len(names), flush=True)
t0 = time.time()
done = [0]


def one(n):
    r = fid.analyze(n, d)
    done[0] += 1
    if done[0] % 500 == 0:
        print("  .. %d/%d  %.0fs" % (done[0], len(names), time.time() - t0), flush=True)
    return (n, r["blur_abs"] if r else None)


with ThreadPoolExecutor(max_workers=workers) as ex:
    rows = list(ex.map(one, names))

scored = [(n, v) for n, v in rows if v is not None]
missing = [n for n, v in rows if v is None]
print("scored %d  missing %d  TOTAL %.4f"
      % (len(scored), len(missing), sum(v for _, v in scored)), flush=True)
scored.sort(key=lambda kv: -kv[1])
with open(out, "w", newline="") as fh:
    w = csv.writer(fh)
    w.writerow(["name", "blur"])
    for n, v in scored:
        w.writerow([n, "%.4f" % v])
print("wrote", out)
