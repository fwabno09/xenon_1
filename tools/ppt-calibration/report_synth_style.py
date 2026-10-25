"""How PowerPoint fakes bold and italic for Lucida Sans Unicode (a face with one weight and no italic): read it off the exports of
wid_lu_{r,b,i,bi} -- `gen_width_decks.py` with XENON_WID_STYLES=lu_r,lu_b,lu_i,lu_bi, 24 / 48 / 96 pt, the three strings below.

BOLD: ink area, ink extents and the stem widths along a middle row, against the regular. ITALIC: the per-row ink centroid of the italic
minus the regular's is a straight line in the height above the baseline; its slope is the shear (tan of the lean), its intercept a shift.

usage: python -I report_synth_style.py EXPORT_DIR      (EXPORT_DIR holds wid_lu_r/slide1.png ... as export_slides.ps1 writes them)
"""
import os
import sys

import numpy as np
from PIL import Image

EXPORTS = sys.argv[1] if len(sys.argv) > 1 else "pp"
SIZES = [24, 48, 96]
STR = ["HIlxo mnrw", "Euclid wrote", "0123456789"]


def load(style, slide):
    p = os.path.join(EXPORTS, f"wid_{style}", f"slide{slide}.png")
    im = np.asarray(Image.open(p).convert("L"), dtype=np.float64)
    return (255.0 - im) / 255.0


def box_y_px(sz, j):
    emu = 120000 + j * int(sz * 12700 * 1.5) + (j % 2) * 3000
    return emu / 9525.0


def region(img, sz, j):
    y0 = int(box_y_px(sz, j)) - 2
    h = int(sz * 12700 * 1.5 / 9525.0)
    return img[max(0, y0): y0 + h, :]


def ink_stats(r):
    cols = np.where(r.sum(0) > 0.05)[0]
    rows = np.where(r.sum(1) > 0.05)[0]
    return r.sum(), cols.min(), cols.max(), rows.min(), rows.max()


def stems(r, y):
    """Run lengths (px, with sub-pixel coverage) of ink along row y."""
    row = r[y]
    out, cur = [], 0.0
    for v in row:
        if v > 0.02:
            cur += v
        elif cur:
            out.append(round(float(cur), 2))
            cur = 0.0
    return out


def main():
    print("== BOLD against regular ==")
    for si, sz in enumerate(SIZES):
        for j in range(3):
            a = region(load("lu_r", si + 1), sz, j)
            b = region(load("lu_b", si + 1), sz, j)
            ia, ib = ink_stats(a), ink_stats(b)
            print(f"{sz:3d}pt {STR[j]:14s} ink {ia[0]:8.1f} -> {ib[0]:8.1f} (x{ib[0] / ia[0]:.3f})  cols {ia[1]}-{ia[2]} -> {ib[1]}-{ib[2]}  rows {ia[3]}-{ia[4]} -> {ib[3]}-{ib[4]}")
    # stem width through the vertical middle of 'H' (first string): row at the x-height centre
    for si, sz in enumerate(SIZES):
        a = region(load("lu_r", si + 1), sz, 0)
        b = region(load("lu_b", si + 1), sz, 0)
        ia = ink_stats(a)
        y = (ia[3] + ia[4]) // 2
        print(f"{sz:3d}pt stems through the middle row {y}: regular {stems(a, y)[:6]}   bold {stems(b, y)[:6]}")

    print("== ITALIC against regular: per-row centroid shift = s*(baseline-y) + c ==")
    for si, sz in enumerate(SIZES):
        for j in range(2):
            a = region(load("lu_r", si + 1), sz, j)
            b = region(load("lu_i", si + 1), sz, j)
            xs = np.arange(a.shape[1], dtype=np.float64)
            ys, dx, w = [], [], []
            for y in range(a.shape[0]):
                sa, sb = a[y].sum(), b[y].sum()
                if sa > 1.0 and sb > 1.0:
                    ys.append(y)
                    dx.append((b[y] * xs).sum() / sb - (a[y] * xs).sum() / sa)
                    w.append(min(sa, sb))
            ys, dx, w = np.array(ys), np.array(dx), np.array(w)
            ia = ink_stats(a)
            baseline = ia[4] if j == 0 else None  # 'H' has a flat foot: the lowest ink row of string 0 is its baseline
            if j == 1:
                baseline = ink_stats(region(load("lu_r", si + 1), sz, 1))[4]
            # regress dx on (baseline - y)
            t = baseline - ys
            A = np.vstack([t, np.ones_like(t)]).T
            W = np.sqrt(w)[:, None]
            coef, *_ = np.linalg.lstsq(A * W, dx * W[:, 0], rcond=None)
            res = dx - A @ coef
            print(f"{sz:3d}pt {STR[j]:14s} shear s = {coef[0]:.4f} (angle {np.degrees(np.arctan(coef[0])):.2f} deg)  shift c = {coef[1]:+.2f} px = {coef[1] / (sz * 96 / 72):+.4f} em  rms residual {np.sqrt((res ** 2 * w).sum() / w.sum()):.3f} px  rows {len(ys)}")
            ib = ink_stats(b)
            print(f"        ink {ia[0]:.1f} -> {ib[0]:.1f}  cols {ia[1]}-{ia[2]} -> {ib[1]}-{ib[2]}")

    print("== BOLD ITALIC against bold: the same shear? ==")
    for si, sz in enumerate(SIZES):
        a = region(load("lu_b", si + 1), sz, 0)
        b = region(load("lu_bi", si + 1), sz, 0)
        xs = np.arange(a.shape[1], dtype=np.float64)
        ys, dx, w = [], [], []
        for y in range(a.shape[0]):
            sa, sb = a[y].sum(), b[y].sum()
            if sa > 1.0 and sb > 1.0:
                ys.append(y)
                dx.append((b[y] * xs).sum() / sb - (a[y] * xs).sum() / sa)
                w.append(min(sa, sb))
        ys, dx, w = np.array(ys), np.array(dx), np.array(w)
        baseline = ink_stats(region(load("lu_r", si + 1), sz, 0))[4]
        t = baseline - ys
        A = np.vstack([t, np.ones_like(t)]).T
        W = np.sqrt(w)[:, None]
        coef, *_ = np.linalg.lstsq(A * W, dx * W[:, 0], rcond=None)
        print(f"{sz:3d}pt shear s = {coef[0]:.4f}  shift c = {coef[1]:+.2f} px")


if __name__ == "__main__":
    main()
