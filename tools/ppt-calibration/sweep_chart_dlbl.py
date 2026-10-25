import itertools, sys
sys.path.insert(0, ".")
import chart_sweep as S
cases = []
for kind, sz in itertools.product(("col", "bar", "line"), (8, 10, 14, 20)):
    cases.append({"label": f"pos_{kind}_s{sz}", "kind": kind, "w": 480, "h": 320, "legend": None, "base_sz": 1000, "cat_sz": 10, "val_sz": 10,
                  "cats": ["Aa", "Bb", "Cc", "Dd"], "series": [["S", [2.5, 3, 3.5, 2]]], "min": 0, "max": 5, "major": 1, "labels": 1, "dl_sz": sz})
    cases.append({"label": f"neg_{kind}_s{sz}", "kind": kind, "w": 480, "h": 320, "legend": None, "base_sz": 1000, "cat_sz": 10, "val_sz": 10,
                  "cats": ["Aa", "Bb", "Cc", "Dd"], "series": [["S", [2.5, -1.5, 3.5, -2]]], "min": -4, "max": 4, "major": 1, "labels": 1, "dl_sz": sz})
for kind in ("col", "bar"):
    for n in (2, 3):
        cases.append({"label": f"multi{n}_{kind}", "kind": kind, "w": 480, "h": 320, "legend": None, "base_sz": 1000, "cat_sz": 10, "val_sz": 10,
                      "cats": ["Aa", "Bb", "Cc", "Dd"], "series": [[f"S{i}", [2.5 + i * 0.3, 3, 3.5 - i * 0.4, 2]] for i in range(n)], "min": 0, "max": 5, "major": 1, "labels": 1, "dl_sz": 12})
res = S.run("dlbl1", cases)
for lab in sorted(res):
    d = res[lab]
    print(lab, "inside", d["plot"]["inside"], "| dl", d.get("dlbl", {}).get("rects"))
