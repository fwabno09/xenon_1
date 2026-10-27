"""Read the export of gen_rot_size_decks.py (or this engine's render of it): per case, the coverage mass against the exact area and the centroid
against the exact centre, by size step k (rows) and x phase j (columns).

usage: python -I report_rot_size.py DIR      (DIR holds slide1.png..slide3.png)
"""
import os
import sys

import numpy as np
from PIL import Image

CASES = [("sq15", 15, 0), ("sq40", 40, 0), ("rect15", 15, 1)]
PITCH_X, PITCH_Y, X0, Y0 = 110, 85, 40, 30
EMU = 9525


def geometry(kind, j, k):
    left = round((X0 + j * PITCH_X + j / 8.0) * EMU) / EMU
    top = Y0 + k * PITCH_Y
    if kind == 0:
        return left, top, 40 + k / 8.0, 40 + k / 8.0
    return left, top, 50.0, 30 + k / 8.0


def main():
    d = sys.argv[1]
    for i, (name, deg, kind) in enumerate(CASES):
        img = np.asarray(Image.open(os.path.join(d, f"slide{i + 1}.png")).convert("RGB")).astype(float)
        w_all = (255.0 - (0.299 * img[:, :, 0] + 0.587 * img[:, :, 1] + 0.114 * img[:, :, 2])) / 255.0
        mass_err = np.zeros((8, 8))
        dx = np.zeros((8, 8))
        dy = np.zeros((8, 8))
        for k in range(8):
            for j in range(8):
                left, top, w, h = geometry(kind, j, k)
                cx, cy = left + w / 2, top + h / 2
                r = int(max(w, h) * 0.8) + 8
                x0, x1, y0, y1 = max(0, int(cx) - r), int(cx) + r, max(0, int(cy) - r), int(cy) + r
                win = w_all[y0:y1, x0:x1]
                yy, xx = np.mgrid[y0:y1, x0:x1]
                m = win.sum()
                mass_err[k, j] = m / (w * h) - 1
                dx[k, j] = (win * (xx + 0.5)).sum() / m - cx
                dy[k, j] = (win * (yy + 0.5)).sum() / m - cy
        print("== %s: mass / exact area - 1 by size step (rows k=0..7 of 1/8 px) averaged over phases: %s" % (name, " ".join("%+.4f" % v for v in mass_err.mean(axis=1))))
        print("   centroid dx by phase j (averaged over sizes): %s   (sd over all %.3f)" % (" ".join("%+.3f" % v for v in dx.mean(axis=0)), dx.std()))
        print("   centroid dy by size k  (averaged over phases): %s   (sd over all %.3f)" % (" ".join("%+.3f" % v for v in dy.mean(axis=1)), dy.std()))
        print("   mean dx %+.3f dy %+.3f" % (dx.mean(), dy.mean()))


main()
