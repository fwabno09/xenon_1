"""Fit PowerPoint's paragraph spacing to the joined rows of gen_para_spacing_decks.py (uniform mode).

Per group (typeface, size, lnSpc, spcBef, spcAft) the cells say  G_k - round(Y0) = round(alpha' + k*P)  for k = 0..4. The
feasible (alpha', P) region is intersected over cells; printed next to it are the candidate readings:
  alpha': the a:lnSpc first baseline alone ("no leading spcBef")  /  plus spcBef
  P     : line box H + spcBef + spcAft ("sum") / H + max(spcBef, spcAft) / H alone,
with a percentage spacing read against the 1.2 em line height ("pct of 1.2em") or the 1.0 em font size ("pct of em").

usage: python -I fit_para_spacing.py ROWS.csv
"""
import collections
import csv
import math
import sys

import numpy as np

R_FACE = {"arial_r": 0.97238, "calibri_r": 0.93600, "times_r": 0.96561}


def alpha_em(r, s):
    if abs(s - 1.0) < 1e-9:
        return r
    c = max(0.0, 0.9 - r)
    q = 0.9 * s - c
    if s > 1.0:
        return max(q, 0.0)
    return max(q, r + 1.2 * (s - 1), 0.0)


def spec_px(spec, em, pct_base_em):
    if spec == "none":
        return 0.0
    kind, val = spec.split(":")
    val = int(val)
    if kind == "pts":
        return val / 100 * 96 / 72
    return val / 100000 * pct_base_em * em


rows = list(csv.DictReader(open(sys.argv[1], encoding="utf-8")))
groups = collections.defaultdict(list)
for r in rows:
    groups[(r["key"], r["sizes"], int(r["lnspc"]), r["before"], r["after"])].append(r)

print(f"{'face':9}{'pt':>3}{'lnSpc':>6} {'before':>11} {'after':>11} | {'P interval (px)':>17} | {'alpha interval':>17} | candidates: H+b+a  H+max  (pct of em: H+b+a)   alpha: a(l)  a(l)+b")
out_rows = []
for key in sorted(groups, key=lambda k: (k[0], k[1], k[2], k[3], k[4])):
    face, sizes, ln, bef, aft = key
    sz = int(sizes.split("/")[0])
    em = sz * 96 / 72
    cells = []
    for r in groups[key]:
        r0 = math.floor(float(r["y0"]) + 0.5)
        cells.append((int(r["para"]), round(float(r["g_edge"])) - r0))
    feas = []
    for P in np.arange(5.0, 260.0, 0.01):
        lo, hi = -1e9, 1e9
        for k, q in cells:
            lo = max(lo, q - 0.5 - k * P)
            hi = min(hi, q + 0.5 - k * P)
        if lo < hi:
            feas.append((P, lo, hi))
    if not feas:
        print(f"{face[:8]:9}{sz:3d}{ln // 1000:6d} {bef:>11} {aft:>11} |  INFEASIBLE")
        continue
    Ps = [f[0] for f in feas]
    pmid = feas[len(feas) // 2]
    H = 1.2 * (ln / 100000) * em
    r = R_FACE[face]
    b12, a12 = spec_px(bef, em, 1.2), spec_px(aft, em, 1.2)
    b10, a10 = spec_px(bef, em, 1.0), spec_px(aft, em, 1.0)
    cand = {"H+b+a": H + b12 + a12, "H+max": H + max(b12, a12), "H+b+a(em)": H + b10 + a10}
    al0 = alpha_em(r, ln / 100000) * em
    al1 = al0 + b12
    inside = {k: (min(Ps) - 0.005 <= v <= max(Ps) + 0.005) for k, v in cand.items()}
    # alpha' at the candidate pitch itself (the joint feasibility the model asserts), not at the mid of the feasible P range
    pc = cand["H+b+a"]
    lo_c, hi_c = -1e9, 1e9
    for k, q in cells:
        lo_c = max(lo_c, q - 0.5 - k * pc)
        hi_c = min(hi_c, q + 0.5 - k * pc)
    amin, amax = (lo_c, hi_c) if lo_c < hi_c else (pmid[1], pmid[2])
    in_a = ("A" if amin - 0.01 <= al0 < amax + 0.01 else ".") + ("B" if amin - 0.01 <= al1 < amax + 0.01 else ".")
    flags = " ".join(f"{k}={v:7.2f}{'*' if inside[k] else ' '}" for k, v in cand.items())
    print(f"{face[:8]:9}{sz:3d}{ln // 1000:6d} {bef:>11} {aft:>11} | [{min(Ps):7.2f},{max(Ps):7.2f}] | [{amin:6.2f},{amax:6.2f}] | {flags} | {al0:6.2f} {al1:6.2f} {in_a}")
    out_rows.append((key, min(Ps), max(Ps), cand, inside, in_a))

# summary: which candidate reading holds how often
tot = collections.Counter()
n = 0
for key, pmin, pmax, cand, inside, in_a in out_rows:
    n += 1
    for k, v in inside.items():
        tot[k] += v
    tot["alpha no-leading"] += in_a[0] == "A"
    tot["alpha +spcBef"] += in_a[1] == "B"
print(f"\n{n} groups; readings that fall inside the feasible interval:")
for k, v in tot.items():
    print(f"  {k:18} {v:4d} / {n}")
