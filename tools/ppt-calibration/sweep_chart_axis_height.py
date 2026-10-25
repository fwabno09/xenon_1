"""The most intervals a VERTICAL value axis carries, by chart height (120..500 pt) and text size (8..20 pt): 208 column charts whose data put R/major across the threshold.
usage (from the lab dir that holds chart_sweep.py): python -I sweep_chart_axis_height.py  (PowerPoint must not be running)
"""
import itertools, sys
sys.path.insert(0, ".")
import chart_sweep as S
cases = []
grid = [round(3.8 + 0.7 * i, 2) for i in range(13)]  # ymax 3.8 .. 12.2: R/m = 1.05*ymax/m crosses the thresholds for m = 1, 2
for h, sz in itertools.product((120, 200, 320, 500), (8, 10, 14, 20)):
    for v in grid:
        cases.append({"label": f"h{h}_s{sz}_v{v}", "kind": "col", "w": 480, "h": h, "legend": None, "base_sz": sz * 100,
                      "cats": ["C1", "C2"], "series": [["S", [v, v * 0.5]]]})
print(len(cases), "cases")
res = S.run("axis2", cases)
import json
json.dump({k: {"scale": res[k]["valax"]["scale"], "inside": res[k]["plot"]["inside"]} for k in res}, open("chartsweep/axis2_summary.json", "w"))
print("done", len(res))
