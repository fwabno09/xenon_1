"""Fit the segment count of PowerPoint's flattened ellipse, per size, from `gen_ellipse_size_decks.py`'s export.

The model: the ellipse inscribed in the shape's whole-pixel box (each edge rounded half down, what the engine already does) is an N-gon whose first vertex is the rightmost point and
whose vertices run clockwise on screen at equal angle steps, and a pixel's coverage is the share of an 8 x 4 grid of point samples, at the sub-cell origins `(k / 8, j / 4)`, that are
inside it (GDI+'s SmoothingModeAntiAlias). For each size it prints the N that fits best (summed absolute coverage error over the copies), the error at a few neighbouring N and with a
smooth circle.

usage: python -I fit_ellipse_polygon.py EXPORT_DIR      (the directory holding slide1.png, slide2.png)
"""
import os
import sys

import numpy as np
from matplotlib.path import Path as MPath
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
EXPORT = sys.argv[1]
sys.argv = [sys.argv[0], "."]
import gen_ellipse_size_decks as G  # noqa: E402


def snap(v):
    return float(np.ceil(v - 0.5))


def poly_cov(poly, win, nx=8, ny=4):
    px0, py0, px1, py1 = win
    xs = px0 + np.arange((px1 - px0) * nx) / nx
    ys = py0 + np.arange((py1 - py0) * ny) / ny
    X, Y = np.meshgrid(xs, ys)
    pts = np.stack([X.ravel(), Y.ravel()], axis=1)
    inside = MPath(poly).contains_points(pts, radius=-1e-9).reshape(len(ys), len(xs))
    return inside.reshape(py1 - py0, ny, px1 - px0, nx).mean(axis=(1, 3))


def ellipse_poly(x0, y0, x1, y1, n):
    cx, cy, rx, ry = (x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0
    th = 2 * np.pi * np.arange(n) / n
    return np.stack([cx + rx * np.cos(th), cy + ry * np.sin(th)], axis=1)


def main():
    counts = (8, 12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 128, 192)
    for si in range(len(G.SLIDES)):
        img = np.asarray(Image.open(os.path.join(EXPORT, "slide%d.png" % (si + 1))).convert("L"), float)
        cov = 1.0 - img / 255.0
        groups = {}
        for kind, _c, x, y, w, h in G.layout(si):
            sx0, sy0, sx1, sy1 = snap(x), snap(y), snap(x + w), snap(y + h)
            win = (int(sx0) - 3, int(sy0) - 3, int(sx1) + 4, int(sy1) + 4)
            groups.setdefault((w, h), []).append((sx0, sy0, sx1, sy1, win, cov[win[1]:win[3], win[0]:win[2]]))
        for (w, h), shapes in groups.items():
            errs = {}
            for n in counts:
                errs[n] = sum(float(np.abs(poly_cov(ellipse_poly(a, b, c, d, n), win) - t).sum()) for a, b, c, d, win, t in shapes)
            best = min(errs, key=errs.get)
            print("%5.0f x %-4.0f best N = %3d (error %6.1f over %d shapes)   N=16: %6.1f  32: %6.1f  64: %6.1f  192: %6.1f" % (
                w, h, best, errs[best], len(shapes), errs[16], errs[32], errs[64], errs[192]))


main()
