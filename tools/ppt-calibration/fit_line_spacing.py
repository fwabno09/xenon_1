"""Fit PowerPoint's line-spacing model to the joined calibration rows.

Model under test, per typeface and per `a:lnSpc` percentage s:   G_n = round(Y0) + round(alpha*em + n*pi*em)
with G_n PowerPoint's baseline row of line n, Y0 the box's exact text top, em the font size in pixels, alpha the first
baseline's distance below Y0 in ems and pi the line pitch in ems. For every candidate pi the cells give half-open intervals
of alpha; the best (pi, alpha) is the point covered by the most intervals. A fit that covers every cell is a model PowerPoint
agrees with at every size and phase measured; the table it prints is what to compare with the engine's own numbers.

usage: python -I fit_line_spacing.py ROWS.csv
"""
import csv
import math
import sys

import numpy as np

import os
import struct

FONT_FILES = {"arial_r": "arial.ttf", "calibri_r": "calibri.ttf", "times_r": "times.ttf", "courier_r": "cour.ttf",
              "cambria_r": "cambria.ttc", "verdana_r": "verdana.ttf", "georgia_r": "georgia.ttf",
              "tahoma_r": "tahoma.ttf", "segoeui_r": "segoeui.ttf"}


def win_metrics(path):
    """(winAscent, winDescent, unitsPerEm) of the first face in a TrueType file or collection -- read to ANALYSE the
    calibration only; nothing of the font is copied."""
    data = open(path, "rb").read()
    base = struct.unpack(">I", data[12:16])[0] if data[:4] == b"ttcf" else 0
    num = struct.unpack(">H", data[base + 4:base + 6])[0]
    tabs = {}
    for i in range(num):
        tag, _cs, off, _ln = struct.unpack(">4sIII", data[base + 12 + 16 * i:base + 28 + 16 * i])
        tabs[tag.decode("latin1")] = off
    upem = struct.unpack(">H", data[tabs["head"] + 18:tabs["head"] + 20])[0]
    o = tabs["OS/2"]
    win_a, win_d = struct.unpack(">HH", data[o + 74:o + 78])
    return win_a, win_d, upem


R_FACE = {}
for k, f in FONT_FILES.items():
    wa, wd, upem = win_metrics(os.path.join(r"C:\Windows\Fonts", f))
    R_FACE[k] = 1.2 * wa / (wa + wd)  # the authored face's ascent on the 1.2 em line box
    print(f"{k:10} winAscent {wa:5d} winDescent {wd:5d} upem {upem}  r = {R_FACE[k]:.5f}  extent {(wa + wd) / upem:.4f} em")

rows = list(csv.DictReader(open(sys.argv[1], encoding="utf-8")))
cells = {}
for r in rows:
    key, sp = r["key"], int(r["spacing"])
    em = int(r["pt"]) * 96 / 72
    y0 = float(r["y0"])
    r0 = math.floor(y0 + 0.5)
    k = round(float(r["g_edge"])) - r0
    cells.setdefault((key, sp), []).append((em, int(r["line"]), k, float(r["g_edge"])))


def best_alpha(cs, pi):
    """Max number of cells one alpha can satisfy at this pitch, and one alpha achieving it."""
    ev = []
    for em, n, k, _g in cs:
        lo = (k - 0.5) / em - n * pi
        hi = (k + 0.5) / em - n * pi
        ev.append((lo, 1))
        ev.append((hi, -1))
    ev.sort(key=lambda t: (t[0], t[1]))
    cur = best = 0
    at = None
    for x, d in ev:
        cur += d
        if cur > best:
            best, at = cur, x
    # the plateau's right end: first hi after `at`
    hi_end = min(x for x, d in ev if d == -1 and x > at)
    return best, at, hi_end


print(f"{'face':10} {'spc%':>5} {'cells':>5} {'cover':>6} {'pi/(1.2 s)':>11} {'pi range':>17} {'alpha-r (em)':>14} {'(s-1)*1.2':>10} {'engine s*r-r':>13}")
for (key, sp), cs in sorted(cells.items(), key=lambda kv: (kv[0][0], kv[0][1])):
    s = sp / 100000
    base = 1.2 * s
    grid = np.arange(base - 0.05, base + 0.05, 0.0002)
    scores = []
    for pi in grid:
        b, lo, hi = best_alpha(cs, pi)
        scores.append((b, pi, lo, hi))
    top = max(sc[0] for sc in scores)
    best = [sc for sc in scores if sc[0] == top]
    pis = [sc[1] for sc in best]
    mid = best[len(best) // 2]
    alpha = (mid[2] + mid[3]) / 2
    r = R_FACE[key]
    print(f"{key:10} {sp / 1000:5.0f} {len(cs):5d} {top / len(cs):6.1%} {mid[1] / base:11.4f} {min(pis):8.4f}..{max(pis):7.4f} {alpha - r:+14.4f} {(s - 1) * 1.2:+10.4f} {(s * r - r):+13.4f}")
