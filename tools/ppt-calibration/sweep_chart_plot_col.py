import itertools, sys
sys.path.insert(0, ".")
import chart_sweep as S
cats = {
    "short": ["Q1", "Q2", "Q3", "Q4"],
    "med": ["North", "South", "East", "West"],
    "long": ["North Region Sales", "South Region Sales", "East Region Sales", "West Region Sales"],
}
rngs = {"r5": (0, 5, 1), "r100": (0, 100, 20), "r1000": (0, 1000, 200), "r1": (0, 1, 0.2)}
cases = []
for sz, rk, ck in itertools.product((8, 10, 14, 20), rngs, cats):
    mn, mx, mj = rngs[rk]
    cases.append({"label": f"s{sz}_{rk}_{ck}", "kind": "col", "w": 480, "h": 320, "legend": None, "base_sz": 1000, "cat_sz": sz, "val_sz": sz,
                  "cats": cats[ck], "series": [["S", [mx * 0.5, mx * 0.6, mx * 0.7, mx * 0.4]]], "min": mn, "max": mx, "major": mj})
res = S.run("plot1", cases)
print(len(res), "cases")
for lab in sorted(res):
    d = res[lab]
    o = [float(x) for x in d["plot"]["outer"].split()]
    i = [float(x) for x in d["plot"]["inside"].split()]
    print(f"{lab:18s} outer {o} | inside {i} | bands L {i[0]-o[0]:.3f} T {i[1]-o[1]:.3f} R {o[0]+o[2]-i[0]-i[2]:.3f} B {o[1]+o[3]-i[1]-i[3]:.3f} | valax {d['valax']['scale']}")
