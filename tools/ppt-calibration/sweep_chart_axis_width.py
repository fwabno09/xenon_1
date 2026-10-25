"""The most intervals a HORIZONTAL value axis (a bar chart's) carries, by chart width (200..720 pt) and text size (8..20 pt): 208 bar charts.
usage (from the lab dir that holds chart_sweep.py): python -I sweep_chart_axis_width.py  (PowerPoint must not be running)
"""
import itertools, json, sys
sys.path.insert(0, ".")
import chart_sweep as S
cases = []
grid = [round(3.8 + 0.7 * i, 2) for i in range(13)]
for w, sz in itertools.product((200, 320, 480, 720), (8, 10, 14, 20)):
    for v in grid:
        cases.append({"label": f"w{w}_s{sz}_v{v}", "kind": "bar", "w": w, "h": 320, "legend": None, "base_sz": sz * 100,
                      "cats": ["C1", "C2"], "series": [["S", [v, v * 0.5]]]})
print(len(cases), "cases")
res = S.run("axis3", cases)
json.dump({k: {"scale": res[k]["valax"]["scale"], "inside": res[k]["plot"]["inside"]} for k in res}, open("chartsweep/axis3_summary.json", "w"))
print("done", len(res))
