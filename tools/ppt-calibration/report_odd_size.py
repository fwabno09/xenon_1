"""Read the export of `gen_odd_size_decks.py`: each shape's coverage-weighted centroid against where its exact geometry puts it.

For every shape of the three slides (ellipse, funnel, rect: the rect is the control, its edges should land on whole pixels) the centroid of its ink in the 907 x 605 export is
compared with its box centre (ellipse, rect) in two readings: A, the slide mapped at a flat 9,525 EMU a pixel (what the engine does), B, the slide stretched to the export
(x * 907 / 907.17, y * 605 / 604.67). Prints the deviation of each in px, with the shape's sub-pixel phases and its position, and the mean, spread and the least-squares slope
against position for each axis (the stretch is a slope: 0.33 px over the slide's height).

usage: python -I report_odd_size.py EXPORT_DIR      (EXPORT_DIR/slide1..3.png = ellipse, funnel, rect)
"""
import os
import sys

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gen_odd_size_decks as G  # noqa: E402  (builds nothing on import: guarded by __main__)

EXPORT = sys.argv[1]
SW, SH = 907.0, 605.0
IDEAL_W, IDEAL_H = G.SLIDE_W / 9525.0, G.SLIDE_H / 9525.0
SX, SY = SW / IDEAL_W, SH / IDEAL_H
NAMES = ["ellipse", "funnel", "rect"]


def centroid(img, x, y, size):
    x0, y0 = int(x) - 4, int(y) - 4
    cell = 1.0 - np.asarray(img.convert("L"), float)[y0: y0 + size + 9, x0: x0 + size + 9] / 255.0
    ys, xs = np.mgrid[0: cell.shape[0], 0: cell.shape[1]]
    m = cell.sum()
    return (cell * (xs + 0.5)).sum() / m + x0, (cell * (ys + 0.5)).sum() / m + y0, m


for si, name in enumerate(NAMES, start=1):
    img = Image.open(os.path.join(EXPORT, "slide%d.png" % si))
    rows = []
    for row in range(G.ROWS):
        for col in range(G.COLS):
            ex, ey = G.geometry(col, row)
            x, y = ex / 9525.0, ey / 9525.0
            cx, cy, mass = centroid(img, x, y, G.SIZE)
            rows.append((x, y, cx, cy, mass))
    arr = np.array(rows)
    mass = arr[:, 4]
    # exact centre = box centre for ellipse / rect; for the funnel use the mean offset as the unknown constant
    ax = arr[:, 2] - (arr[:, 0] + G.SIZE / 2)
    ay = arr[:, 3] - (arr[:, 1] + G.SIZE / 2)
    bx = arr[:, 2] - (arr[:, 0] + G.SIZE / 2) * SX
    by = arr[:, 3] - (arr[:, 1] + G.SIZE / 2) * SY
    print("== %s (mass mean %.1f, spread %.2f)" % (name, mass.mean(), mass.std()))
    for lab, dx, dy in (("A flat 9525", ax, ay), ("B stretched", bx, by)):
        sx = np.polyfit(arr[:, 0], dx, 1)[0]
        sy = np.polyfit(arr[:, 1], dy, 1)[0]
        print("  %-12s dx mean %+.3f sd %.3f slope/px %+.5f | dy mean %+.3f sd %.3f slope/px %+.5f" % (lab, dx.mean(), dx.std(), sx, dy.mean(), dy.std(), sy))
    if name != "funnel":
        print("  phase table (x phase, y phase, left px, top px) -> centroid deviation under A:")
        for r in rows[:: max(1, len(rows) // 12)]:
            x, y, cx, cy, _ = r
            print("    left %8.3f top %8.3f   dx %+.3f dy %+.3f" % (x, y, cx - (x + G.SIZE / 2), cy - (y + G.SIZE / 2)))
