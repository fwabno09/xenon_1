import os
import itertools, sys
sys.path.insert(0, ".")
import chart_sweep as S
names = {
    "A": ["S1", "S2", "S3", "S4", "S5"],
    "B": ["Projected quarterly revenue", "Actual revenue", "Budget", "Forecast for next year", "Prior year"],
}
cases = []
for pos, n, nk, sz in itertools.product(("r", "l", "t", "b"), (1, 2, 3, 5), ("A", "B"), (10, 14, 18)):
    series = [[names[nk][i], [1 + i, 2 + i, 3 + i, 4 + i]] for i in range(n)]
    cases.append({"label": f"{pos}_n{n}_{nk}_s{sz}", "kind": "col", "w": 480, "h": 320, "legend": pos, "legend_sz": sz, "base_sz": 1000,
                  "series": series, "cats": ["Q1", "Q2", "Q3", "Q4"]})
res = S.run("legend1", cases)
print(len(res), "cases")
for lab in sorted(res):
    d = res[lab]
    print(lab, "legend", d["legend"]["rect"], "| outer", d["plot"]["outer"], "| inside", d["plot"]["inside"])
