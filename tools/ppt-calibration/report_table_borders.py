"""Read PowerPoint's export of `gen_table_line_decks.py`: where each table's four border lines actually sit, from the black-on-white coverage of the rows / columns they cross.

For every table and edge it prints the exact edge position (px, the line's centre if drawn at the file's coordinate), the measured line start / end / width and the
measured centre minus the exact one, then, per slide, how the offsets depend on the edge's fractional position.

usage: python -I report_table_borders.py EXPORT_DIR      (the directory holding slide1.png ... slide6.png)
"""
import os
import sys
from collections import defaultdict

import numpy as np
from PIL import Image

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
    gw = EIGHTHS[(col * 5 + 3) % 8]
    gh = EIGHTHS[(row * 5 + 1) % 8]
    return emu(X0 + col * PITCH_X + fx) / EMU, emu(Y0 + row * PITCH_Y + fy) / EMU, emu(100 + gw) / EMU, emu(60 + gh) / EMU


def extent(profile, lo, hi, expect):
    """(start, end, width) of the dark line in profile[lo:hi] (coverage 0..1) nearest `expect`, or None."""
    cov = np.clip(profile[lo:hi], 0.0, 1.0)
    idx = [i for i in range(len(cov)) if cov[i] > 0.02]
    if not idx:
        return None
    # contiguous groups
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
        return (r0 + 0.5 - width / 2.0, r0 + 0.5 + width / 2.0, width, True)  # one row: only the width is known
    s = r0 + 1 - float(cov[g[0]])
    e = r1 + float(cov[g[-1]])
    return (s, e, width, False)


def main():
    for si, (wname, w_emu) in enumerate(WIDTHS):
        img = np.asarray(Image.open(os.path.join(D, "slide%d.png" % (si + 1))).convert("L"), float)
        cov = 1.0 - img / 255.0
        w_px = w_emu / EMU
        print("\n=== %s (%.2f px)" % (wname, w_px))
        stats = defaultdict(list)
        for row in range(ROWS):
            for col in range(COLS):
                x, y, w, h = geometry(col, row)
                xm = int(round(x + w / 2.0))
                ym = int(round(y + h / 2.0))
                for edge, pos, prof, lo_hi in (
                    ("top", y, cov[:, xm], (int(y) - 6, int(y) + 7)),
                    ("bottom", y + h, cov[:, xm], (int(y + h) - 6, int(y + h) + 7)),
                    ("left", x, cov[ym, :], (int(x) - 6, int(x) + 7)),
                    ("right", x + w, cov[ym, :], (int(x + w) - 6, int(x + w) + 7)),
                ):
                    r = extent(prof, lo_hi[0], lo_hi[1], pos)
                    if r is None:
                        stats[edge].append((pos, None, None, None, False))
                        continue
                    s, e, width, single = r
                    stats[edge].append((pos, s, e, width, single))
        for edge in ("top", "bottom", "left", "right"):
            print("  %s edge: exact -> measured start / end / width / centre-offset" % edge)
            seen = set()
            for pos, s, e, width, single in sorted(stats[edge]):
                key = round(pos % 1.0, 3)
                if key in seen:
                    continue
                seen.add(key)
                if s is None:
                    print("    %9.4f  (no line found)" % pos)
                else:
                    print("    %9.4f  start %9.4f end %9.4f width %.3f  centre %+.3f %s" % (pos, s, e, width, (s + e) / 2.0 - pos, "(one row)" if single else ""))


main()
