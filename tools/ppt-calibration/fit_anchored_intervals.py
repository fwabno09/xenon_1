"""Feasible block heights of anchored text, per (typeface, size, spacing, lines, anchor) and rounding of the block top.

Given the line-box model already measured (H = 1.2 s em, first baseline alpha(s)), a cell says
  Q = G_k - round(alpha*em + k*H)  =  rho(bt),  bt = T + inset + off,
  off = (inner - block)/2 (ctr)  or  inner - block (b),
for rho in {round, ceil, floor} and T the shape's exact top. Each cell therefore bounds the unknown block height to an
interval; the group's answer is their intersection. Printed next to the candidates: n*H ("scaled") and (n-1)*H + 1.2em.

usage: python -I fit_anchored_intervals.py ROWS.csv [spacing_pct ...]
"""
import collections
import csv
import math
import sys

R_FACE = {"arial_r": 0.97238, "calibri_r": 0.93600, "times_r": 0.96561}
INSET = 4.8


def rnd(x):
    return math.floor(x + 0.5)


def alpha_em(r, s):
    if abs(s - 1.0) < 1e-9:
        return r
    c = max(0.0, 0.9 - r)
    q = 0.9 * s - c
    if s > 1.0:
        return max(q, 0.0)
    return max(q, r + 1.2 * (s - 1), 0.0)


rows = list(csv.DictReader(open(sys.argv[1], encoding="utf-8")))
want = {int(x) for x in sys.argv[2:]}
groups = collections.defaultdict(list)
for r in rows:
    sp = int(r["spacing"])
    if want and sp // 1000 not in want:
        continue
    groups[(r["key"], int(r["pt"]), sp, int(r["lines"]), r["anchor"])].append(r)

# (lo, hi) such that rho(bt) = Q  <=>  bt in [lo, hi)
RHO = {"round": (-0.5, 0.5), "ceil": (-1.0, 0.0), "floor": (0.0, 1.0)}
print(f"{'face':9}{'pt':>3}{'spc':>5} n anc | feasible block (px) round / ceil / floor | candidates: scaled n*H, unscaled")
for key in sorted(groups, key=lambda k: (k[0], k[2], k[1], k[3], k[4])):
    face, pt, sp, n, anchor = key
    em = pt * 96 / 72
    s = sp / 100000
    r = R_FACE[face]
    H = 1.2 * s * em
    asc = alpha_em(r, s) * em
    out = []
    for name, (a, b) in RHO.items():
        lo, hi = -1e9, 1e9
        for c in groups[key]:
            k = int(c["line"])
            Q = round(float(c["g_edge"])) - rnd(asc + k * H)
            T = float(c["top"])
            cy = float(c["cy"])
            inner = cy - 2 * INSET
            # bt = T + INSET + off ; need Q + a <= bt < Q + b
            if anchor == "ctr":
                # off = inner/2 - block/2  ->  block = inner + 2*(T + INSET) - 2*bt ... solve for block
                base = T + INSET + inner / 2
                # bt = base - block/2  ->  block = 2*(base - bt)
                blo, bhi = 2 * (base - (Q + b)), 2 * (base - (Q + a))
            else:
                base = T + INSET + inner
                blo, bhi = base - (Q + b), base - (Q + a)
            # bt in [Q+a, Q+b)  ->  block in (blo, bhi]
            lo, hi = max(lo, blo), min(hi, bhi)
        out.append((name, lo, hi))
    scaled = n * H
    unscaled = (n - 1) * H + 1.2 * em
    cols = "  ".join(f"{name}[{lo:7.2f},{hi:7.2f}]" if lo < hi else f"{name}[ -- empty -- ]" for name, lo, hi in out)
    inside = "".join(("S" if lo < scaled <= hi else ".") for name, lo, hi in out) + " " + "".join(("U" if lo < unscaled <= hi else ".") for name, lo, hi in out)
    print(f"{face[:8]:9}{pt:3d}{sp // 1000:5d} {n} {anchor:3} | {cols} | {scaled:7.2f} {unscaled:7.2f}  {inside}")
