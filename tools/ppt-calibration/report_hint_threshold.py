"""Where does PowerPoint stop hinting, and what does it draw instead? Reads the exports of
gen_hint_threshold_decks.py and prints, per typeface style and size, for the eight boxes:

  * how many put the baseline on a WHOLE row (hinted) -- the rest sit on quarter-pixel positions;
  * the heights of the flat stems of "HEIL" (bottom edge minus top edge, partial coverage included,
    read to a quarter pixel), and the fractional parts of the bottom edge.

With --boxes STYLE SIZE_CPT it prints one line per box instead: the exact shape top, inset and text top
the generator wrote next to the stem's bottom and top edges, which is how the unhinted baseline rule
(true baseline = exact text top + round(ascent), edge taken UP to a quarter) was read off.

usage: python -I report_hint_threshold.py DECK_DIR EXPORT_DIR
       python -I report_hint_threshold.py DECK_DIR EXPORT_DIR --boxes times_r 2600
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir = sys.argv[1:3]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
BOXES = 8
EMU_PER_PX = 9525


def stems(img, x0, y0, y1, ppem):
    """(bottom, top) of every long flat stem in the box's window, partial coverage included."""
    cov = (255 - img[y0:y1, x0:x0 + 105]) / 255.0
    found = []
    minrun = max(4, int(0.35 * ppem))
    for c in range(cov.shape[1]):
        col = cov[:, c]
        on = col >= 0.85
        r = None
        for i in range(len(on) + 1):
            v = on[i] if i < len(on) else False
            if v and r is None:
                r = i
            if (not v) and r is not None:
                if i - r >= minrun:
                    top = y0 + r - (col[r - 1] if r > 0 else 0.0)
                    bot = y0 + i + (col[i] if i < len(col) else 0.0)
                    found.append((bot, top))
                r = None
    return found


def box_edges(img, j, ppem):
    """Most common stem (bottom, top) of box j, each to a quarter pixel; None if the box has no stems."""
    col, row = j % 4, j // 4
    x0 = int((300000 + col * 2200000) / EMU_PER_PX)
    y0 = int((300000 + row * 1300000) / EMU_PER_PX)
    found = stems(img, x0, y0, y0 + 100, ppem)
    if len(found) < 3:
        return None
    out = []
    for k in (0, 1):
        v = np.round(np.array([f[k] for f in found]) * 4) / 4
        u, c = np.unique(v, return_counts=True)
        out.append(float(u[np.argmax(c)]))
    return tuple(out)


def load(key, sz):
    m = next(mm for mm in meta if mm["key"] == key and int(mm["sz_cpt"]) == sz)
    path = os.path.join(export_dir, f"hint_{key}", f"slide{m['slide']}.png")
    return np.asarray(Image.open(path).convert("L"), dtype=float)


if len(sys.argv) > 3 and sys.argv[3] == "--boxes":
    key, sz = sys.argv[4], int(sys.argv[5])
    ppem = sz / 100 * 96 / 72
    img = load(key, sz)
    print(f"{key} {sz / 100} pt, ppem {ppem:.2f}")
    for j in range(BOXES):
        edges = box_edges(img, j, ppem)
        row = j // 4
        shape_top = (300000 + row * 1300000) / EMU_PER_PX
        inset = (45720 + round(j * EMU_PER_PX / BOXES)) / EMU_PER_PX
        if edges is None:
            print(f"box {j}: no stems")
            continue
        bottom, top = edges
        print(f"box {j} row {row}: shape top {shape_top:.3f} inset {inset:.3f} text top {shape_top + inset:.3f}"
              f"  bottom {bottom:.2f} top {top:.2f}  height {bottom - top:.2f}")
    sys.exit(0)

keys = []
for m in meta:
    if m["key"] not in keys:
        keys.append(m["key"])
sizes = sorted(set(int(m["sz_cpt"]) for m in meta))
for key in keys:
    print("==", key)
    for sz in sizes:
        ppem = sz / 100 * 96 / 72
        img = load(key, sz)
        whole = tot = 0
        heights, fracs = set(), set()
        for j in range(BOXES):
            edges = box_edges(img, j, ppem)
            if edges is None:
                continue
            bottom, top = edges
            tot += 1
            whole += abs(bottom - round(bottom)) < 1e-6
            heights.add(round(bottom - top, 2))
            fracs.add(round(bottom % 1, 2))
        print(f"{sz / 100:6.2f} pt  ppem {ppem:6.2f}  whole-row baselines {whole}/{tot}  heights {sorted(heights)}  "
              f"bottom fractions {sorted(fracs)}")
