"""Fit the shadow of the "I" stem of every box of gen_text_shadow_decks.py's slides: the shadow is the stem's ink (box 0, no shadow, is the reference) shifted by dx, blurred by a
Gaussian of sigma and darkened by alpha, with the ink drawn over it. Fitted along a row through the stem's middle (dx, sigma) and down a column through it (dy, sigma), next to what
the deck wrote (dist * cos dir, dist * sin dir, blurRad / 3). Black ink on white.

usage: python -I report_text_shadow.py EXPORT_DIR [OURS_DIR]   (each holds slide1.png .. slide3.png; OURS_DIR may hold ours1.png .. ours3.png)
Environment: the same XENON_TSHADOW_SIZES and XENON_TSHADOW_SETTINGS as the generator when they were used.
"""
import os
import sys

import numpy as np
from PIL import Image
from scipy.optimize import least_squares
from scipy.special import erf

EMU = 9525.0
SIZES = [2800, 4800, 7200]
if os.environ.get("XENON_TSHADOW_SIZES"):
    SIZES = [int(v) for v in os.environ["XENON_TSHADOW_SIZES"].split(",")]
SETTINGS = [None, (0, 38100, 2700000, 100), (12700, 38100, 2700000, 100), (25400, 38100, 2700000, 100), (38100, 38100, 2700000, 100),
            (38100, 38100, 0, 100), (38100, 38100, 5400000, 100), (63500, 63500, 2700000, 60)]
if os.environ.get("XENON_TSHADOW_SETTINGS"):
    SETTINGS = [None if t == "none" else tuple(int(v) for v in t.split(":")) for t in os.environ["XENON_TSHADOW_SETTINGS"].split(";")][:8]
COL_STEP, ROW_STEP, X0, Y0 = 240, 200, 30, 50
BOX_W, BOX_H = 200, 160


def phi(z):
    return 0.5 * (1 + erf(z / np.sqrt(2)))


def darkness(path):
    return 1.0 - np.asarray(Image.open(path).convert("L"), dtype=float) / 255.0


def edges(profile):
    """Sub-pixel [a, b) of the one ink run of a 1-D coverage profile (pixel k covers [k, k + 1))."""
    idx = np.where(profile > 0.02)[0]
    lo, hi = idx.min(), idx.max()
    return lo + (1 - profile[lo]), hi + profile[hi]


def shadow_profile(coords, a, b, shift, sigma, alpha, sub=8):
    """Mean over each pixel of alpha * (Phi((x - a - shift) / sigma) - Phi((x - b - shift) / sigma))."""
    offs = (np.arange(sub) + 0.5) / sub
    x = coords[:, None] + offs[None, :]
    s = max(sigma, 0.03)
    return (alpha * (phi((x - a - shift) / s) - phi((x - b - shift) / s))).mean(axis=1)


def fit_axis(coords, ink, obs, a, b, expect_shift, expect_sigma, alpha0):
    def resid(p):
        sh = shadow_profile(coords, a, b, p[0], p[1], p[2])
        return ink + (1 - ink) * sh - obs

    best = None
    for s0 in (expect_sigma, 0.5, 1.5):
        r = least_squares(resid, [expect_shift, max(s0, 0.1), alpha0], bounds=([-20, 0.03, 0.0], [20, 15, 1.2]))
        if best is None or r.cost < best.cost:
            best = r
    return best.x, float(np.abs(best.fun).max())


def run(deck_dir, pattern, label):
    for si, sz in enumerate(SIZES):
        path = os.path.join(deck_dir, pattern.format(n=si + 1))
        if not os.path.exists(path):
            continue
        d = darkness(path)
        # box 0: the ink reference
        reg = d[Y0:Y0 + BOX_H, X0:X0 + BOX_W]
        ys_ink, xs_ink = np.where(reg > 0.5)
        xm, ym = int(np.median(xs_ink)) + X0, int(np.median(ys_ink)) + Y0
        row0 = d[ym, :]
        col0 = d[:, xm]
        xa, xb = edges(row0[X0:X0 + BOX_W])
        xa, xb = xa + X0, xb + X0
        ya, yb = edges(col0[Y0:Y0 + BOX_H])
        ya, yb = ya + Y0, yb + Y0
        print(f"--- {label} slide {si + 1} ({sz // 100} pt): stem x [{xa:.2f}, {xb:.2f}) width {xb - xa:.2f}, glyph y [{ya:.2f}, {yb:.2f}) height {yb - ya:.2f}")
        xs = np.arange(int(xa) - 14, int(xb) + 40, dtype=float)
        ys = np.arange(int(ya) - 14, int(yb) + 40, dtype=float)
        ink_x = row0[xs.astype(int)]
        ink_y = col0[ys.astype(int)]
        for j, st in enumerate(SETTINGS):
            if st is None:
                continue
            blur, dist, direction, alpha = st
            col, row = j % 4, j // 4
            ox, oy = col * COL_STEP, row * ROW_STEP
            obs_x = d[ym + oy, xs.astype(int) + ox]
            obs_y = d[ys.astype(int) + oy, xm + ox]
            ang = np.deg2rad(direction / 60000.0)
            ex_dx, ex_dy = dist / EMU * np.cos(ang), dist / EMU * np.sin(ang)
            ex_sig = blur / EMU / 3
            (dx, sgx, ax), errx = fit_axis(xs, ink_x, obs_x, xa, xb, ex_dx, ex_sig, alpha / 100)
            (dy, sgy, ay), erry = fit_axis(ys, ink_y, obs_y, ya, yb, ex_dy, ex_sig, alpha / 100)
            print(f"box {j}: blur {blur / EMU:5.2f}px dist {dist / EMU:4.1f}px dir {direction / 60000:3.0f} alpha {alpha:3d}% | expect dx {ex_dx:5.2f} dy {ex_dy:5.2f} sigma {ex_sig:4.2f} "
                  f"| x: dx {dx:5.2f} sigma {sgx:4.2f} alpha {ax:4.2f} err {errx:.3f} | y: dy {dy:5.2f} sigma {sgy:4.2f} alpha {ay:4.2f} err {erry:.3f}")


export_dir = sys.argv[1]
run(export_dir, "slide{n}.png", "export")
if len(sys.argv) > 2:
    run(sys.argv[2], "ours{n}.png", "ours")
