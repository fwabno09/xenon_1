"""Width of each string of gen_width_decks.py: ink left/right edge (sub-pixel from the edge columns' coverage) in the export and in this
engine's render; prints the width in px for both and the difference.

usage: python -I report_widths.py DECK_DIR EXPORT_DIR OURS_DIR
(OURS_DIR/wid_<key>/slide<N>.png, rendered with: xenon render DECK.pptx --slide N --scale 1.0 -o ...)
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, ours_dir = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
STRINGS = (os.environ["XENON_WID_STRINGS"].split("|") if os.environ.get("XENON_WID_STRINGS") else
           ["AVATAR WAVE", "To Wave Type", "Summary of Lower-Level Identity", "office fifth affix", "Typography Yo.", "LTLTLT P. V. Y.",
            "the quick brown fox", "1234567890 $%&"])  # the same XENON_WID_STRINGS the decks were made with
EMU = 9525


def box_y(sz_pt, j):
    return 120000 + j * int(sz_pt * 12700 * 1.5) + (j % 2) * 3000


def extent(img, y0, y1):
    win = (255 - img[y0:y1, 20:940]) / 255.0
    col = win.max(axis=0)
    idx = np.where(col > 0.02)[0]
    if len(idx) == 0:
        return None
    a, b = idx[0], idx[-1]
    left = 20 + a + (1 - min(col[a], 1.0))
    right = 20 + b + min(col[b], 1.0)
    return left, right


for m in meta:
    key, slide, sz = m["key"], int(m["slide"]), int(m["sz_pt"])
    gp = os.path.join(export_dir, f"wid_{key}", f"slide{slide}.png")
    op = os.path.join(ours_dir, f"wid_{key}", f"slide{slide}.png")
    if not (os.path.exists(gp) and os.path.exists(op)):
        continue
    gt = np.asarray(Image.open(gp).convert("L"), dtype=float)
    me = np.asarray(Image.open(op).convert("L"), dtype=float)
    print(f"== {key} {sz} pt")
    for j, text in enumerate(STRINGS):
        y0 = int(box_y(sz, j) / EMU)
        y1 = y0 + int(sz * 12700 * 1.4 / EMU) + 2
        eg, eo = extent(gt, y0, y1), extent(me, y0, y1)
        if eg is None or eo is None:
            continue
        wg, wo = eg[1] - eg[0], eo[1] - eo[0]
        print(f"  {text:34} GT {wg:8.2f} ours {wo:8.2f}  diff {wo - wg:+6.2f}   (left edges: GT {eg[0]:.2f} ours {eo[0]:.2f})")
