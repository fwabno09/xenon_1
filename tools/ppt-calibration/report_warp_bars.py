"""Read PowerPoint's WordArt GUIDE PATHS off the exports of `gen_warp_decks.py OUT warp_cases_bars.json` (and of the bar cases of `warp_cases_span.json`).

usage: python -X utf8 -I report_warp_bars.py EXPORT_DIR CASES.json [--only SUBSTR] [--verbose]
       (EXPORT_DIR holds slide1..N.png of the deck built from CASES.json; a slide PowerPoint could not save -- `export_slides.ps1 -SkipFailed` -- is skipped)

A bar case is a line of sixteen bold Arial I's, sixteen upright bars. Warped, every bar is a quadrilateral whose two SIDES are straight (to 0.06 px) and run from the band's
top guide path to its bottom one, and the side's place along the line is known: `u`, from the pens of the authored-size layout (whole pixels at 72 pt) and the I's ink.
So each side gives one point of each guide path at a known fraction of the line. Printed per path: its length, how far the measured points are from the path taken BY ARC
LENGTH (whole, and over 48/49 of it), which of the two states PowerPoint is in, and -- for a path made of straight segments -- the state the rule below predicts.

What it found (rule 58 of docs/PROGRESS.md):

* a point `u` along the line and `v` down its ink lands `v` of the way along the straight segment between the top path's point and the bottom path's point at `u`, each
  taken by ARC LENGTH (`x = u w` is 1.5 to 8 px off on `textDeflateInflate`'s curve);
* the paths are ECMA-376's own: `textDeflateInflate`'s quadratic, the waves' one cubic per period (`adj1` 12500, 6250 for the two-period presets), the cans' half-ellipse
  (`adj` 85714 / 14286, pinned 66667..100000 / 0..33333), the triangles' two segments;
* PowerPoint walks a path in 49 equal steps from single-precision points and a double-precision length `L`, and drops the last step when `(L / 49) * 49 > L`: the line is
  then spread over 48/49 of the path. For straight paths this reproduces every state measured (151 widths of `textPlain`, 41 two-segment paths); a curved path's `L`
  comes from PowerPoint's own flattening and its state is not predictable from outside.
"""
import json
import math
import os
import sys

import numpy as np
from PIL import Image
from scipy import ndimage

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
ONLY = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
VERBOSE = "--verbose" in sys.argv
# Arial Bold's "I": advance and ink, in 2048ths of the em (measured once from the face; nothing of it is copied)
UPM, ADV, XMIN, XMAX = 2048, 569, 140, 436
N = 8001


def line_u(n, sz_pt=72):
    """u of each bar's left and right side for a line of n I's: pens at whole pixels of the authored size, outlines at the rounded em."""
    em = sz_pt * 96 / 72
    k = math.floor(em + 0.5) / UPM
    pens = [math.floor(i * ADV * em / UPM + 0.5) for i in range(n)]
    x0, x1 = pens[0] + XMIN * k, pens[-1] + XMAX * k
    return [((p + XMIN * k - x0) / (x1 - x0), (p + XMAX * k - x0) / (x1 - x0)) for p in pens]


def fit_line(xs, ys):
    a = np.stack([np.ones_like(xs), xs], axis=1)
    coef, *_ = np.linalg.lstsq(a, ys, rcond=None)
    res = ys - a @ coef
    return coef[0], coef[1], float(np.abs(res).max()) if len(res) else 0.0


def bar_sides(case, image):
    """[(band, u, top point, bottom point, straightness)] of every bar side, in frame px; None when the bars cannot be told apart."""
    cov = (255.0 - image) / 255.0
    fx, fy = case.get("x", 130), case.get("y", 200)
    lab, _ = ndimage.label(cov > 0.02)
    blobs = []
    for k, sl in enumerate(ndimage.find_objects(lab), start=1):
        if float(cov[sl][lab[sl] == k].sum()) >= 150:
            blobs.append((k, sl))
    lines = case.get("lines") or [case.get("text")]
    nb = len(lines[0])
    if len(blobs) != nb * len(lines):
        return None
    blobs.sort(key=lambda b: (b[1][0].start + b[1][0].stop) / 2)
    out = []
    for band in range(len(lines)):
        row = sorted(blobs[band * nb:(band + 1) * nb], key=lambda b: b[1][1].start)
        for (k, sl), (ul, ur) in zip(row, line_u(nb, case.get("sz", 72))):
            ys, xs = sl
            sub = np.where(lab[sl] == k, cov[sl], 0.0)
            h, w = sub.shape
            ly, lx, rx = [], [], []
            for r in range(int(h * 0.2), int(h * 0.8)):
                full = np.where(sub[r] > 0.98)[0]
                if len(full) < 2:
                    continue
                a, b = full[0], full[-1]
                ly.append(ys.start + r + 0.5)
                lx.append(xs.start + a - sub[r][:a].sum())
                rx.append(xs.start + b + 1 + sub[r][b + 1:].sum())
            ly, lx, rx = np.array(ly), np.array(lx), np.array(rx)
            la, lb, lres = fit_line(ly, lx)
            ra, rb, rres = fit_line(ly, rx)
            ty, by, cx = [], [], []
            c0 = int(w * 0.3)
            for q in range(c0, max(int(w * 0.7), c0 + 2)):
                full = np.where(sub[:, q] > 0.98)[0]
                if len(full) < 2:
                    continue
                a, b = full[0], full[-1]
                cx.append(xs.start + q + 0.5)
                ty.append(ys.start + a - sub[:, q][:a].sum())
                by.append(ys.start + b + 1 + sub[:, q][b + 1:].sum())
            cx, ty, by = np.array(cx), np.array(ty), np.array(by)
            ta, tb, _ = fit_line(cx, ty)
            ba, bb, _ = fit_line(cx, by)

            def meet(sa, sb, ea, eb):
                y = (ea + eb * sa) / (1 - eb * sb)
                return sa + sb * y - fx, y - fy

            out.append((band, ul, meet(la, lb, ta, tb), meet(la, lb, ba, bb), lres))
            out.append((band, ur, meet(ra, rb, ta, tb), meet(ra, rb, ba, bb), rres))
    return out


def pin(lo, v, hi):
    return min(max(v, lo), hi)


def quad(p0, p1, p2, t):
    return (1 - t) ** 2 * p0 + 2 * t * (1 - t) * p1 + t * t * p2


def guide_paths(case, band):
    """((x, y) of the top path, (x, y) of the bottom path, top corners or None, bottom corners or None): ECMA-376's presetTextWarpDefinitions with adj2 = 0."""
    w, h = case["w"], case["h"]
    t = np.linspace(0.0, 1.0, N)
    x = t * w
    prst = case["prst"]
    level = lambda y: [(0.0, y), (w, y)]
    if prst == "textPlain":
        return (x, np.zeros(N)), (x, np.full(N, h)), level(0.0), level(h)
    if prst == "textDeflateInflate":
        dy = pin(5000, case.get("adj", 35000), 95000) * h / 100000.0
        dl, dh1, dh2 = h * 0.05, h * 0.45, h * 0.55
        if band == 0:
            return (x, np.zeros(N)), (x, quad(dh1, 2 * (dy - dl) - dh1, dh1, t)), level(0.0), None
        return (x, quad(dh2, 2 * (dy + dl) - dh2, dh2, t)), (x, np.full(N, h)), None, level(h)
    if prst in ("textWave1", "textWave2", "textDoubleWave1", "textWave4"):
        double = prst in ("textDoubleWave1", "textWave4")
        y1 = pin(0, case.get("adj", 6250 if double else 12500), 12500 if double else 20000) * h / 100000.0
        p = np.where(t < 0.5, t * 2, t * 2 - 1) if double else t.copy()
        if double:
            p[-1] = 1.0
        d = 10.0 * y1 * p * (1 - p) * (2 * p - 1) * (1.0 if prst in ("textWave1", "textDoubleWave1") else -1.0)
        return (x, y1 + d), (x, h - y1 + d), None, None
    th = np.linspace(0.0, math.pi, N)
    ex = w / 2 - (w / 2) * np.cos(th)
    if prst == "textCanUp":
        y1 = h - pin(66667, case.get("adj", 85714), 100000) * h / 100000.0
        return (ex, y1 - y1 * np.sin(th)), (ex, h - y1 * np.sin(th)), None, None
    if prst == "textCanDown":
        dy = pin(0, case.get("adj", 14286), 33333) * h / 100000.0
        return (ex, dy * np.sin(th)), (ex, h - dy + dy * np.sin(th)), None, None
    if prst in ("textTriangle", "textTriangleInverted"):
        a = pin(0, case.get("adj", 50000), 100000) / 100000.0
        v = np.abs(2 * t - 1)
        tent = lambda edge, centre: [(0.0, edge), (w / 2, centre), (w, edge)]
        if prst == "textTriangle":
            return (x, a * v * h), (x, np.full(N, h)), tent(a * h, 0.0), level(h)
        return (x, np.zeros(N)), (x, h * (1 - (1 - a) * v)), level(0.0), tent(a * h, h)
    raise KeyError(prst)


def cut_short(corners):
    """PowerPoint's own test: single-precision points, a double-precision length, 49 steps."""
    pts = [(float(np.float32(x)), float(np.float32(y))) for x, y in corners]
    length = sum(math.sqrt((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2) for a, b in zip(pts, pts[1:]))
    return (length / 49.0) * 49.0 > length


wrong = known = 0
for i, case in enumerate(CASES, start=1):
    if ONLY and ONLY not in case["name"]:
        continue
    text = (case.get("lines") or [case.get("text", "")])[0]
    if set(text) != {"I"}:
        continue
    path = os.path.join(EXPORTS, f"slide{i}.png")
    if not os.path.exists(path) or os.path.getsize(path) == 0:
        print(f'{case["name"]}: no export')
        continue
    sides = bar_sides(case, np.asarray(Image.open(path).convert("L")).astype(float))
    if sides is None:
        print(f'{case["name"]}: the bars touch (a ring, or a frame too small): not read')
        continue
    print(f'== {case["name"]}  {case["prst"]} {case["w"]:g} x {case["h"]:g}')
    for band in sorted({s[0] for s in sides}):
        mine = [s for s in sides if s[0] == band][1:-1]  # the end sides sit where a path may stand vertical: their corners are the least sure
        u = np.array([s[1] for s in mine])
        try:
            top, bottom, top_corners, bottom_corners = guide_paths(case, band)
        except KeyError:
            print("   no model for this preset")
            break
        for which, (px, py), corners, col in (("top", top, top_corners, 2), ("bottom", bottom, bottom_corners, 3)):
            mx = np.array([s[col][0] for s in mine])
            my = np.array([s[col][1] for s in mine])
            arc = np.concatenate([[0.0], np.cumsum(np.hypot(np.diff(px), np.diff(py)))])
            err = {}
            for label, span in (("whole", 1.0), ("48/49", 48.0 / 49.0)):
                d = u * span * arc[-1]
                err[label] = float(np.hypot(mx - np.interp(d, arc, px), my - np.interp(d, arc, py)).mean())
            state = min(err, key=err.get)
            line = f"   band {band} {which:6s} length {arc[-1]:8.3f}   mean distance whole {err['whole']:5.2f}  48/49 {err['48/49']:5.2f}   PowerPoint: {state}"
            if corners is not None:
                predicted = "48/49" if cut_short(corners) else "whole"
                known += 1
                wrong += predicted != state
                line += f"   rule: {predicted}" + ("" if predicted == state else "   <-- MISMATCH")
            print(line)
            if VERBOSE:
                d = u * (1.0 if state == "whole" else 48.0 / 49.0) * arc[-1]
                for uu, a, b, cq, dq in zip(u, mx, my, np.interp(d, arc, px), np.interp(d, arc, py)):
                    print(f"        u {uu:.4f}  measured ({a:7.2f}, {b:7.2f})  model ({cq:7.2f}, {dq:7.2f})")
    straight = max((s[4] for s in sides), default=0.0)
    print(f"   every bar side is straight to {straight:.2f} px")
print(f"straight guide paths: {known}, state predicted wrongly: {wrong}")
