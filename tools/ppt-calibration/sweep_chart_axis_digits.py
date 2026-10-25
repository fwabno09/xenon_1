"""Does the number of digits in the value labels change a horizontal axis' interval budget? (0.1x to 1000x the same data: no.)
usage (from the lab dir that holds chart_sweep.py): python -I sweep_chart_axis_digits.py  (PowerPoint must not be running)
"""
import itertools, json, sys
sys.path.insert(0, ".")
import chart_sweep as S
cases = []
grid = [round(3.8 + 0.7 * i, 2) for i in range(13)]
for scale, sz in itertools.product((0.1, 1, 10, 100, 1000), (10, 14)):
    for v in grid:
        cases.append({"label": f"x{scale}_s{sz}_v{v}", "kind": "bar", "w": 480, "h": 320, "legend": None, "base_sz": sz * 100,
                      "cats": ["C1", "C2"], "series": [["S", [round(v * scale, 4), round(v * scale * 0.5, 4)]]]})
print(len(cases), "cases")
res = S.run("axis4", cases)
json.dump({k: {"scale": res[k]["valax"]["scale"], "inside": res[k]["plot"]["inside"]} for k in res}, open("chartsweep/axis4_summary.json", "w"))
print("done", len(res))
