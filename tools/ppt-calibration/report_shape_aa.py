"""Read the export of gen_shape_aa_decks.py: for every shape, the coverage-weighted centroid and mass in the image against the exact ones.

usage: python -I report_shape_aa.py EXPORT_DIR [ENGINE_DIR]      (EXPORT_DIR holds slide1.png..slide8.png; ENGINE_DIR the same from this engine)

Prints, per shape kind, the mean offset of the centroid (export minus exact, px) over the 64 phases, its spread, the mass against the exact area, and
the offsets by x phase (columns) and by y phase (rows) in 1/8 px steps.
"""
import math
import os
import sys

import numpy as np
from PIL import Image

KINDS = ["ellipse", "triangle", "diamond", "roundrect", "rect15", "rect45", "rect90", "rect7"]
SIZE, COLS, ROWS, PITCH_X, PITCH_Y, X0, Y0 = 60, 8, 8, 110, 85, 30, 20
AREA = {"ellipse": math.pi * 30 * 30, "triangle": 1800.0, "diamond": 1800.0, "roundrect": 3600 - (4 - math.pi) * 100, "rect15": 3600.0, "rect45": 3600.0, "rect90": 3600.0, "rect7": 3600.0}
EMU = 9525


def exact(kind, col, row):
    left = round((X0 + col * PITCH_X + col / 8.0) * EMU) / EMU
    top = round((Y0 + row * PITCH_Y + row / 8.0) * EMU) / EMU
    cx, cy = left + SIZE / 2, top + SIZE / 2
    if kind == "triangle":
        cy = top + SIZE * 2 / 3
    return cx, cy


def measure(img, col, row):
    left, top = X0 + col * PITCH_X, Y0 + row * PITCH_Y
    pad = 14
    x0, x1, y0, y1 = left - pad, left + SIZE + pad, top - pad, top + SIZE + pad
    a = np.asarray(img.convert("RGB")).astype(float)[y0:y1, x0:x1]
    w = (255.0 - (0.299 * a[:, :, 0] + 0.587 * a[:, :, 1] + 0.114 * a[:, :, 2])) / 255.0
    yy, xx = np.mgrid[y0:y1, x0:x1]
    m = w.sum()
    return (w * (xx + 0.5)).sum() / m, (w * (yy + 0.5)).sum() / m, m


def main():
    d = sys.argv[1]
    for k, kind in enumerate(KINDS):
        img = Image.open(os.path.join(d, f"slide{k + 1}.png"))
        dx = np.zeros((ROWS, COLS))
        dy = np.zeros((ROWS, COLS))
        mass = np.zeros((ROWS, COLS))
        for row in range(ROWS):
            for col in range(COLS):
                mx, my, m = measure(img, col, row)
                ex, ey = exact(kind, col, row)
                dx[row, col], dy[row, col], mass[row, col] = mx - ex, my - ey, m / AREA[kind]
        print("%-9s centroid offset (export - exact): dx %+.3f (sd %.3f)  dy %+.3f (sd %.3f)   mass / exact area %.4f" % (
            kind, dx.mean(), dx.std(), dy.mean(), dy.std(), mass.mean()))
        print("   dx by x phase (cols 0..7 eighths): %s" % " ".join("%+.3f" % v for v in dx.mean(axis=0)))
        print("   dy by y phase (rows 0..7 eighths): %s" % " ".join("%+.3f" % v for v in dy.mean(axis=1)))
        print("   dx by y phase: %s" % " ".join("%+.3f" % v for v in dx.mean(axis=1)))
        print("   dy by x phase: %s" % " ".join("%+.3f" % v for v in dy.mean(axis=0)))


main()
