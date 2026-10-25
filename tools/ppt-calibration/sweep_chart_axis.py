"""Excel's automatic value axis: PowerPoint's MinimumScale/MaximumScale/MajorUnit for 54 single-series charts (positive data from 0.37 to 12,000, data spanning zero, all below it, clustered near a high value).
usage (from the lab dir that holds chart_sweep.py): python -I sweep_chart_axis.py  (PowerPoint must not be running)
"""
import sys
sys.path.insert(0, ".")
import chart_sweep as S
cases = []
def add(label, vals, kind="col", w=480, h=320, base=1000, **kw):
    c = {"label": label, "kind": kind, "w": w, "h": h, "legend": None, "base_sz": base, "cats": [f"C{i+1}" for i in range(len(vals))],
         "series": [["S", vals]]}
    c.update(kw)
    cases.append(c)
for v in (0.37, 0.9, 1.0, 1.4, 2.5, 3.2, 4.9, 5.0, 5.1, 7.9, 8.2, 8.9, 9.0, 9.5, 10, 11, 14, 19, 20, 24, 37, 49, 50, 83, 95, 100, 120, 240, 520, 999, 1000, 1500, 12000):
    add(f"pos_{v}", [v, v * 0.5])
for i, (lo, hi) in enumerate([(-2.1, 3.3), (-1, 1), (-5, 3), (-0.1, 0.3), (-12, 8), (-50, 120), (-3, -1), (-8.5, -2.2), (-0.6, 0.6), (-20, 80), (-100, 30), (-1.4, 0.6), (-4, 4.2), (-2.9, 3.9)]):
    add(f"mix_{lo}_{hi}", [lo, hi, (lo + hi) / 2])
for lo, hi in [(50, 100), (95, 100), (60, 70), (10, 100), (800, 1000), (3, 5), (0.5, 0.9)]:
    add(f"min_{lo}_{hi}", [lo, hi])
res = S.run("axis1", cases)
for lab in res:
    d = res[lab]
    print(lab, d["valax"]["scale"], "| inside", d["plot"]["inside"])
