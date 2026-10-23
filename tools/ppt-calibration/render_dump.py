"""Render every ground-truth point with XENON_DUMP_LINES set and keep the LD| lines each render prints to stderr.

usage: python -I render_dump.py EXE OUT_DIR [workers=6]       (writes OUT_DIR/<point name>.txt; the PNGs go to OUT_DIR/_png and are discarded). EXE is an engine build carrying the XENON_DUMP_LINES eprintln of the README
"""
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import corpus_points  # noqa: E402

exe, out = sys.argv[1:3]
workers = int(sys.argv[3]) if len(sys.argv) > 3 else 6
os.makedirs(os.path.join(out, "_png"), exist_ok=True)
env = dict(os.environ, XENON_DUMP_LINES="1")
t0 = time.time()
jobs = corpus_points.points()
print(f"dumping {len(jobs)} points on {workers} workers", flush=True)


def run(job):
    name, src, n = job
    png = os.path.join(out, "_png", name + ".png")
    try:
        p = subprocess.run([exe, "render", src, "--slide", str(n), "--scale", "1.0", "-o", png], capture_output=True, timeout=300, env=env)
    except subprocess.TimeoutExpired:
        return f"TIMEOUT {name}"
    lines = [ln for ln in p.stderr.decode("utf-8", "replace").splitlines() if ln.startswith("LD|") or ln.startswith("BL|")]
    with open(os.path.join(out, name + ".txt"), "w", encoding="ascii") as fh:
        fh.write("\n".join(lines) + ("\n" if lines else ""))
    return None if p.returncode == 0 else f"FAIL {name} rc={p.returncode}"


bad = 0
with ThreadPoolExecutor(max_workers=workers) as ex:
    for i, msg in enumerate(ex.map(run, jobs), 1):
        if msg:
            bad += 1
            print(msg, flush=True)
        if i % 500 == 0:
            print(f"  .. {i}/{len(jobs)}  {time.time() - t0:.0f}s", flush=True)
print(f"DONE {len(jobs) - bad} ok, {bad} bad, {time.time() - t0:.0f}s", flush=True)
