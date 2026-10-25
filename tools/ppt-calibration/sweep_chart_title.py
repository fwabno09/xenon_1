import itertools, sys
sys.path.insert(0, ".")
import chart_sweep as S
texts = {
    "t1": "Sales",
    "t3": "Quarterly Sales Report",
    "t8": "Quarterly Sales Report for the Northern Region and Western Division 2012",
    "t16": "Quarterly Sales Report for the Northern Region and Western Division of the Company in the Fiscal Year 2012 with Projections for the Following Period",
}
cases = []
for W, sz, tk in itertools.product((300, 480, 700), (12, 14, 18, 20, 24, 28), texts):
    cases.append({"label": f"W{W}_s{sz}_{tk}", "kind": "col", "w": W, "h": 320, "title": texts[tk], "title_sz": sz, "title_bold": True,
                  "legend": None, "base_sz": 1800})
res = S.run("title1", cases)
print(len(res), "cases")
for lab in sorted(res, key=lambda k: (int(k.split('_')[0][1:]), int(k.split('_')[1][1:]), k.split('_')[2])):
    t = res[lab]["title"]
    p = res[lab]["plot"]
    print(lab, "title", t["rect"], "| outer", p["outer"], "| font", t["font"])
