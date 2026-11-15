"""Read PowerPoint's export of `gen_line_edge_decks.py`: where each straight line shape's two edges sit, from the black-on-white coverage of the rows / columns it crosses.

For every width it prints, per fractional position of the line's centre, the measured start / end / width and the measured centre minus the exact one, for the horizontal
lines (the edges are rows) and the vertical ones (the edges are columns).

usage: python -I report_line_edges.py EXPORT_DIR      (the directory holding slide1.png ... slide6.png)
"""
import os
import sys

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

D = sys.argv[1]
EMU = 9525.0
WIDTHS = [("0.5pt", 6350), ("0.75pt", 9525), ("1pt", 12700), ("1.5pt", 19050), ("2pt", 25400), ("3pt", 38100)]
COLS, ROWS = 8, 6
PITCH_X, PITCH_Y = 150, 110
X0, Y0 = 20, 20
EIGHTHS = [k / 8.0 for k in range(8)]


def emu(px):
    return round(px * EMU)


def geometry(col, row):
    fx = EIGHTHS[col]
    fy = EIGHTHS[(row * 3) % 8]
    fx2 = EIGHTHS[(col * 5 + 3) % 8]
    return (emu(X0 + col * PITCH_X + fx) / EMU, emu(Y0 + row * PITCH_Y + fy) / EMU, 100.0,
            emu(X0 + col * PITCH_X + 120 + fx2) / EMU, emu(Y0 + row * PITCH_Y) / EMU, 60.0)


def extent(profile, lo, hi, expect):
    cov = np.clip(profile[lo:hi], 0.0, 1.0)
    idx = [i for i in range(len(cov)) if cov[i] > 0.02]
    if not idx:
        return None
    groups, cur = [], [idx[0]]
    for i in idx[1:]:
        if i == cur[-1] + 1:
            cur.append(i)
        else:
            groups.append(cur)
            cur = [i]
    groups.append(cur)
    g = min(groups, key=lambda grp: abs((lo + grp[0] + lo + grp[-1] + 1) / 2.0 - expect))
    r0, r1 = lo + g[0], lo + g[-1]
    width = float(cov[g[0]:g[-1] + 1].sum())
    if r0 == r1:
        return (r0 + 0.5 - width / 2.0, r0 + 0.5 + width / 2.0, width, True)
    s = r0 + 1 - float(cov[g[0]])
    e = r1 + float(cov[g[-1]])
    return (s, e, width, False)


def main():
    for si, (wname, w_emu) in enumerate(WIDTHS):
        img = np.asarray(Image.open(os.path.join(D, "slide%d.png" % (si + 1))).convert("L"), float)
        cov = 1.0 - img / 255.0
        print("\n=== %s (%.2f px)" % (wname, w_emu / EMU))
        horiz, vert = {}, {}
        for row in range(ROWS):
            for col in range(COLS):
                hx, hy, hl, vx, vy, vl = geometry(col, row)
                r = extent(cov[:, int(round(hx + hl / 2.0))], int(hy) - 6, int(hy) + 7, hy)
                horiz.setdefault(round(hy % 1.0, 3), []).append((hy, r))
                r = extent(cov[int(round(vy + vl / 2.0)), :], int(vx) - 6, int(vx) + 7, vx)
                vert.setdefault(round(vx % 1.0, 3), []).append((vx, r))
        for label, table in (("horizontal line: exact y -> measured rows", horiz), ("vertical line: exact x -> measured columns", vert)):
            print("  " + label)
            for key in sorted(table):
                pos, r = table[key][0]
                if r is None:
                    print("    %9.4f  (no line found)" % pos)
                else:
                    s, e, width, single = r
                    print("    %9.4f  start %9.4f end %9.4f width %.3f  centre %+.3f %s" % (pos, s, e, width, (s + e) / 2.0 - pos, "(one row)" if single else ""))


main()
