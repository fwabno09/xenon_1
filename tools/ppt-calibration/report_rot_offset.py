"""Read the export of gen_rot_offset_decks.py: the centroid offset (export minus exact) of a rotated shape against its rotation angle and size.

usage: python -I report_rot_offset.py EXPORT_DIR [ENGINE_DIR]

Per shape kind, a table with one row per angle (0, 5, ... 85 degrees) and the offsets (dx, dy) for the 40, 60 and 100 px sizes; the exact centroid
is the shape's centre (a triangle's is 1/6 of its height below it, rotated with it).
"""
import math
import os
import sys

import numpy as np
from PIL import Image

KINDS = ["rect", "ellipse", "triangle", "diamond"]
ANGLES = [0.0] + [5.0 * k for k in range(1, 18)]
SIZES = [40, 60, 100]
COLS, PITCH_X, PITCH_Y, X0, Y0 = 9, 105, 110, 20, 25


def cells():
    return [(a, s) for s in SIZES for a in ANGLES]


def centre(i, size):
    col, row = i % COLS, i // COLS
    return X0 + col * PITCH_X + 50, Y0 + row * PITCH_Y + 50


def measure(img, i, size):
    cx, cy = centre(i, size)
    half = int(size * 0.75) + 6      # a rotated square's corners reach 0.71 of its side from the centre
    x0, x1, y0, y1 = cx - half, cx + half, cy - half, cy + half
    if x0 < 0 or y0 < 0 or x1 > img.size[0] or y1 > img.size[1]:
        return None
    a = np.asarray(img.convert("RGB")).astype(float)[y0:y1, x0:x1]
    w = (255.0 - (0.299 * a[:, :, 0] + 0.587 * a[:, :, 1] + 0.114 * a[:, :, 2])) / 255.0
    yy, xx = np.mgrid[y0:y1, x0:x1]
    m = w.sum()
    return (w * (xx + 0.5)).sum() / m, (w * (yy + 0.5)).sum() / m


def main():
    d = sys.argv[1]
    for k, kind in enumerate(KINDS):
        img = Image.open(os.path.join(d, f"slide{k + 1}.png"))
        table = {}
        for i, (angle, size) in enumerate(cells()):
            got = measure(img, i, size)
            if got is None:
                continue
            mx, my = got
            cx, cy = centre(i, size)
            ex, ey = float(cx), float(cy)
            if kind == "triangle":
                # the centroid is size/6 below the centre in the shape's own frame (apex at the top), rotated clockwise by `angle`
                t = math.radians(angle)
                ex -= size / 6.0 * math.sin(t)
                ey += size / 6.0 * math.cos(t)
            table[(angle, size)] = (mx - ex, my - ey)
        print("== %s: centroid offset (export - exact), px" % kind)
        print("  angle   " + "   ".join("size %3d (dx, dy)" % s for s in SIZES))
        for a in ANGLES:
            print("  %5.1f   " % a + "   ".join(("(%+.3f, %+.3f)" % table[(a, s)]) if (a, s) in table else "      n/a       " for s in SIZES))


main()
