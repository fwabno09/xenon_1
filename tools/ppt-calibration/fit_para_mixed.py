"""Mixed-size paragraph spacing: paragraphs alternate between two sizes (e0, e1, e0, e1, e0), all with the same spcBef/spcAft.

Per group, cells say G_k - round(Y0) = round(alpha' + sum of the first k steps) with the steps alternating s01 (e0 -> e1) and s10
(e1 -> e0). The feasible (s01, s10) region is found by a pruned grid, then every candidate reading of the step is tested as a
point: step(above, below) = (1.2 - r)*e_above + r*e_below + gap, with the gap's two halves (spcAft of the paragraph above,
spcBef of the paragraph below) each resolved against one of {own size, the other paragraph's size, the larger, the smaller}.

usage: python -I fit_para_mixed.py ROWS.csv
"""
import collections
import csv
import itertools
import math
import sys

R_FACE = {"arial_r": 0.97238, "calibri_r": 0.93600, "times_r": 0.96561}


def spec_px(spec, base_em_px):
    if spec == "none":
        return 0.0
    kind, val = spec.split(":")
    val = int(val)
    if kind == "pts":
        return val / 100 * 96 / 72
    return val / 100000 * 1.2 * base_em_px


def alpha_interval(cells, steps):
    """alpha' interval for given (s01, s10); cells = [(k, Q)]"""
    lo, hi = -1e9, 1e9
    for k, q in cells:
        off = 0.0
        for j in range(k):
            off += steps[j % 2]
        lo = max(lo, q - 0.5 - off)
        hi = min(hi, q + 0.5 - off)
    return lo, hi


rows = list(csv.DictReader(open(sys.argv[1], encoding="utf-8")))
groups = collections.defaultdict(list)
for r in rows:
    groups[(r["key"], r["sizes"], r["before"], r["after"])].append(r)

BASES = {
    "own": lambda own, other: own,
    "other": lambda own, other: other,
    "max": lambda own, other: max(own, other),
    "min": lambda own, other: min(own, other),
}
print(f"{'face':8}{'sizes':>6} {'before':>10} {'after':>10} | feasible s01 / s10 (px)       | readings (after-base, before-base) inside")
tally = collections.Counter()
ngroups = 0
for key in sorted(groups):
    face, sizes, bef, aft = key
    e0, e1 = (int(x) * 96 / 72 for x in sizes.split("/"))
    r = R_FACE[face]
    cells = []
    for c in groups[key]:
        r0 = math.floor(float(c["y0"]) + 0.5)
        cells.append((int(c["para"]), round(float(c["g_edge"])) - r0))
    q = dict(cells)  # per-box duplicates share Q; keep one per k via set of pairs
    cells = sorted(set(cells))
    # pruned grid: s01 from Q1-Q0, s10 from Q2-Q1
    q0 = [qq for k, qq in cells if k == 0]
    q1 = [qq for k, qq in cells if k == 1]
    q2 = [qq for k, qq in cells if k == 2]
    if not (q0 and q1 and q2):
        continue
    s01_c = (min(q1) - max(q0), max(q1) - min(q0))
    s10_c = (min(q2) - max(q1), max(q2) - min(q1))
    feas = []
    n01 = int((s01_c[1] - s01_c[0] + 2.2) / 0.02) + 1
    n10 = int((s10_c[1] - s10_c[0] + 2.2) / 0.02) + 1
    for i in range(n01):
        s01 = s01_c[0] - 1.1 + i * 0.02
        for j in range(n10):
            s10 = s10_c[0] - 1.1 + j * 0.02
            lo, hi = alpha_interval(cells, (s01, s10))
            if lo < hi:
                feas.append((s01, s10))
    if not feas:
        print(f"{face[:7]:8}{sizes:>6} {bef:>10} {aft:>10} | INFEASIBLE")
        continue
    ngroups += 1
    f01 = (min(f[0] for f in feas), max(f[0] for f in feas))
    f10 = (min(f[1] for f in feas), max(f[1] for f in feas))
    ok_names = []
    for (ab, bb) in itertools.product(BASES, BASES):
        # step e0 -> e1: above = e0 (spcAft at base ab), below = e1 (spcBef at base bb)
        st01 = (1.2 - r) * e0 + r * e1 + spec_px(aft, BASES[ab](e0, e1)) + spec_px(bef, BASES[bb](e1, e0))
        st10 = (1.2 - r) * e1 + r * e0 + spec_px(aft, BASES[ab](e1, e0)) + spec_px(bef, BASES[bb](e0, e1))
        lo, hi = alpha_interval(cells, (st01, st10))
        if lo < hi:
            ok_names.append(f"{ab}/{bb}")
            tally[f"after={ab},before={bb}"] += 1
    print(f"{face[:7]:8}{sizes:>6} {bef:>10} {aft:>10} | [{f01[0]:6.2f},{f01[1]:6.2f}] / [{f10[0]:6.2f},{f10[1]:6.2f}] | {' '.join(ok_names)}")
print(f"\n{ngroups} groups; readings (spcAft base, spcBef base) consistent with every cell:")
for k, v in sorted(tally.items(), key=lambda kv: -kv[1]):
    print(f"  {k:28} {v:3d} / {ngroups}")
