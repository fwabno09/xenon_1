"""Fit PowerPoint's anchored-block model to the joined rows of gen_anchored_spacing_decks.py.

For a block of n lines under spacing s (line box H = 1.2 s em, first baseline alpha(s) below a box's top), a centre- or
bottom-anchored block starts at  T + inset + off,  off = (inner - block)/2 (ctr) or inner - block (b), with T the shape's top
(exact, or rounded/floored/ceiled to a whole pixel first) and `block` either the n scaled boxes ("scaled": n*H) or the
engine's current "unscaled last line" ((n-1)*H + 1.2 em). Line k's baseline row is then  Q(T + inset + off) + round(alpha + k H)
with Q = ceil or round. Every combination is scored by the share of cells it reproduces.

usage: python -I fit_anchored.py ROWS.csv
"""
import collections
import csv
import itertools
import math
import sys

R_FACE = {"arial_r": 0.97238, "calibri_r": 0.93600, "times_r": 0.96561}
INSET = 4.8
EPS = 1e-6


def rnd(x):
    return math.floor(x + 0.5)


def alpha_em(r, s):
    one = 1.0
    if abs(s - one) < 1e-9:
        return r
    c = max(0.0, 0.9 - r)
    q = 0.9 * s - c
    if s > one:
        return max(q, 0.0)
    return max(q, r + 1.2 * (s - 1), 0.0)


rows = list(csv.DictReader(open(sys.argv[1], encoding="utf-8")))
cells = []
for r in rows:
    em = int(r["pt"]) * 96 / 72
    s = int(r["spacing"]) / 100000
    n = int(r["lines"])
    cells.append(dict(
        key=r["key"], pt=int(r["pt"]), em=em, s=s, n=n, k=int(r["line"]), anchor=r["anchor"],
        top=float(r["top"]), cy=float(r["cy"]), G=round(float(r["g_edge"])),
        r=R_FACE[r["key"]], set=int(r["set"]),
    ))

TOPS = {
    "exact": lambda t: t,
    "round": lambda t: rnd(t),
    "floor": lambda t: math.floor(t),
    "ceil": lambda t: math.ceil(t - EPS),
}
BLOCKS = {
    "scaled n*H": lambda m, H: m["n"] * H,
    "unscaled last": lambda m, H: (m["n"] - 1) * H + 1.2 * m["em"],
}
Q = {"ceil": lambda x: math.ceil(x - EPS), "round": rnd}


def predict(m, top_v, block_v, q_v):
    H = 1.2 * m["s"] * m["em"]
    top = TOPS[top_v](m["top"])
    inner = m["cy"] - 2 * INSET
    block = BLOCKS[block_v](m, H)
    off = (inner - block) / 2 if m["anchor"] == "ctr" else inner - block
    bt = top + INSET + off
    return Q[q_v](bt) + rnd(alpha_em(m["r"], m["s"]) * m["em"] + m["k"] * H)


combos = list(itertools.product(TOPS, BLOCKS, Q))
print(f"{len(cells)} cells\n")
print(f"{'top':6} {'block':14} {'Q':6} " + "".join(f"{x:>8}" for x in ("all", "s=80", "s=90", "s=100", "s=120")))
res = []
for combo in combos:
    ok = collections.Counter()
    tot = collections.Counter()
    for m in cells:
        hit = predict(m, *combo) == m["G"]
        for lab in ("all", f"s={round(m['s'] * 100)}"):
            tot[lab] += 1
            ok[lab] += hit
    res.append((ok["all"] / tot["all"], combo, {k: ok[k] / tot[k] for k in tot}))
for score, combo, by in sorted(res, key=lambda t: -t[0])[:12]:
    print(f"{combo[0]:6} {combo[1]:14} {combo[2]:6} " + "".join(f"{by.get(x, 0):8.1%}" for x in ("all", "s=80", "s=90", "s=100", "s=120")))
