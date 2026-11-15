"""Read PowerPoint's export of `gen_ellipse_edge_decks.py`: where each filled disc's four extremes sit, from the black-on-white coverage of the central column (top and bottom) and the
central row (left and right), against the exact positions.

usage: python -I report_ellipse_edges.py EXPORT_DIR      (the directory holding slide1.png, slide2.png)
"""
import os
import sys
from collections import defaultdict

import numpy as np
from PIL import Image

D = sys.argv[1]
EMU = 9525.0
SIZES = [("40 px", 40.0), ("40.5 px", 40.5)]
COLS, ROWS = 8, 6
PITCH_X, PITCH_Y = 150, 110
X0, Y0 = 20, 20
EIGHTHS = [k / 8.0 for k in range(8)]


def emu(px):
    return round(px * EMU)


def origin(col, row):
    return (emu(X0 + col * PITCH_X + EIGHTHS[col]) / EMU, emu(Y0 + row * PITCH_Y + EIGHTHS[(row * 3) % 8]) / EMU)


def edges(profile, lo, hi):
    """First and last edge of the dark run in profile[lo:hi] (coverage 0..1): (start, end)."""
    cov = np.clip(profile[lo:hi], 0.0, 1.0)
    idx = np.where(cov > 0.02)[0]
    if len(idx) == 0:
        return None
    r0, r1 = lo + idx[0], lo + idx[-1]
    return r0 + 1 - float(cov[idx[0]]), r1 + float(cov[idx[-1]])


def main():
    for si, (label, size) in enumerate(SIZES):
        img = np.asarray(Image.open(os.path.join(D, "slide%d.png" % (si + 1))).convert("L"), float)
        cov = 1.0 - img / 255.0
        print("\n=== discs %s" % label)
        stats = {"top": defaultdict(list), "bottom": defaultdict(list), "left": defaultdict(list), "right": defaultdict(list)}
        for row in range(ROWS):
            for col in range(COLS):
                x0, y0 = origin(col, row)
                xc = int(round(x0 + size / 2.0 - 0.5))
                yc = int(round(y0 + size / 2.0 - 0.5))
                v = edges(cov[:, xc], int(y0) - 4, int(y0 + size) + 5)
                h = edges(cov[yc, :], int(x0) - 4, int(x0 + size) + 5)
                if v:
                    stats["top"][round(y0 % 1.0, 3)].append(v[0] - y0)
                    stats["bottom"][round((y0 + size) % 1.0, 3)].append(v[1] - (y0 + size))
                if h:
                    stats["left"][round(x0 % 1.0, 3)].append(h[0] - x0)
                    stats["right"][round((x0 + size) % 1.0, 3)].append(h[1] - (x0 + size))
        for edge in ("top", "bottom", "left", "right"):
            print("  %s extreme: fractional part of the exact position -> mean measured minus exact (px)" % edge)
            line = []
            for key in sorted(stats[edge]):
                line.append("%.3f:%+.3f" % (key, float(np.mean(stats[edge][key]))))
            print("    " + "  ".join(line))


main()
