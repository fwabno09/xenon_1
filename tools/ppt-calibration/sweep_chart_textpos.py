import itertools, sys
sys.path.insert(0, ".")
import chart_sweep as S
cases = []
for kind, sz, bold in itertools.product(("col", "bar", "line"), (8, 10, 14, 20), (False, True)):
    cases.append({"label": f"{kind}_s{sz}_b{int(bold)}", "kind": kind, "w": 480, "h": 320, "legend": None, "base_sz": 1000, "cat_sz": sz, "val_sz": sz,
                  "cat_bold": bold, "val_bold": bold, "cats": ["Aa", "Bb", "Cc", "Dd"], "series": [["S", [2.5, 3, 3.5, 2]]], "min": 0, "max": 5, "major": 1,
                  "ticks": "none"})
res = S.run("textpos1", cases)
print(len(res), "cases")
