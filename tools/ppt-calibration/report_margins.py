"""Ink extents of every box of gen_margin_decks.py's two slides, in the export and in this engine's render: the first and last ink column (sub-pixel, by the coverage of the outermost
column), next to the box's left edge, centre and right edge (the box is 300 px wide at x = 15 + 315 * column px; the text insets are 9.6 px).

usage: python -I report_margins.py DECK_DIR EXPORT_DIR OURS_DIR   (EXPORT_DIR holds slide1.png, slide2.png; OURS_DIR ours1.png, ours2.png)
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, ours_dir = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta_margins.csv"), encoding="utf-8")))
EMU = 9525.0
COL_STEP, ROW_STEP, X0, Y0 = 3000000, 666750, 142875, 285750


def extents(img, j):
    col, row = j % 3, j // 3
    x0, y0 = X0 / EMU + col * COL_STEP / EMU, Y0 / EMU + row * ROW_STEP / EMU
    reg = 1.0 - img[int(y0):int(y0) + 60, int(x0) - 4:int(x0) + 304] / 255.0
    cols = reg.max(axis=0)
    idx = np.where(cols > 0.04)[0]
    if len(idx) == 0:
        return None
    lo, hi = idx.min(), idx.max()
    left = int(x0) - 4 + lo + (1 - min(cols[lo], 1.0))
    right = int(x0) - 4 + hi + min(cols[hi], 1.0)
    return left - x0, right - x0


for si, wrap in enumerate(["none", "square"]):
    gt = np.asarray(Image.open(os.path.join(export_dir, f"slide{si + 1}.png")).convert("L"), dtype=float)
    me = np.asarray(Image.open(os.path.join(ours_dir, f"ours{si + 1}.png")).convert("L"), dtype=float)
    print(f"--- wrap={wrap}: ink [left, right] px from the box's left edge (box 0..300, insets 9.6)")
    for m in meta:
        j = int(m["box"])
        a, b = extents(gt, j), extents(me, j)
        fa = "none" if a is None else f"[{a[0]:6.2f}, {a[1]:6.2f}] centre {(a[0] + a[1]) / 2:6.2f}"
        fb = "none" if b is None else f"[{b[0]:6.2f}, {b[1]:6.2f}] centre {(b[0] + b[1]) / 2:6.2f}"
        flag = "" if a is None or b is None or abs(a[0] - b[0]) < 1.0 else f"   <-- ours {b[0] - a[0]:+.2f} px"
        print(f"algn {m['algn']:3} marL {int(m['marL']) / EMU:5.1f}px indent {int(m['indent']) / EMU:6.1f}px | export {fa} | ours {fb}{flag}")
