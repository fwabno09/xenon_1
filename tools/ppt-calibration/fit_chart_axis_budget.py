"""Bracket PowerPoint's tick budget N (the most intervals its automatic value axis carries) by chart height and text size, from sweep_axis2.py's results.
For each case: R = 1.05 * ymax (zero-based axis), chosen major m; the nice number just below m would have given R / m_below intervals: that many was TOO MANY (N < it);
R / m intervals were accepted (N >= it)."""
import json, re, sys
res = json.load(open("chartsweep/axis2_results.json"))
def nice_below(m):
    # the nice number (1, 2, 5 x 10^k) just below m
    import math
    k = math.floor(math.log10(m) + 1e-9)
    mant = m / 10 ** k
    for lo, prev in ((1.0, (5.0, k - 1)), (2.0, (1.0, k)), (5.0, (2.0, k))):
        if abs(mant - lo) < 1e-6:
            return prev[0] * 10 ** prev[1]
    return None
by = {}
for lab, d in res.items():
    h, sz, v = re.match(r"h(\d+)_s(\d+)_v([\d.]+)", lab).groups()
    h, sz, v = int(h), int(sz), float(v)
    sc = dict(kv.split("=") for kv in d["valax"]["scale"].split())
    m, mx = float(sc["major"]), float(sc["max"])
    R = 1.05 * v
    acc = R / m
    mb = nice_below(m)
    rej = R / mb if mb else None
    ins = [float(x) for x in d["plot"]["inside"].split()]
    by.setdefault((h, sz), []).append((v, m, mx, acc, rej, ins[3]))
print("h   sz  inside_h | accepted <=  | rejected >  => N in [lo, hi)   | label height 1.2207 sz | inside_h / (1.2207 sz)")
for (h, sz), rows in sorted(by.items()):
    lo = max(r[3] for r in rows)
    hi = min(r[4] for r in rows if r[4] is not None)
    print(f"{h:4d} {sz:3d} {rows[0][5]:7.1f} | {lo:6.2f} | {hi:6.2f} => N in [{lo:.2f}, {hi:.2f}) | {1.2207*sz:5.1f} | {rows[0][5]/(1.2207*sz):5.1f}")
