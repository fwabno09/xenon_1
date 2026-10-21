"""Core colour, extent and underline of every box of gen_hyperlink_decks.py's slide, in the export and in this engine's render.

usage: python -I report_hyperlinks.py DECK_DIR EXPORT_PNG OURS_PNG
"""
import csv
import os
import sys
from collections import Counter

import numpy as np
from PIL import Image

deck_dir, gt_png, me_png = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
gt = np.asarray(Image.open(gt_png).convert("RGB"), dtype=int)
me = np.asarray(Image.open(me_png).convert("RGB"), dtype=int)


def analyse(img, j):
    col, row = j % 4, j // 4
    x0, y0 = int((300000 + col * 2200000) / 9525), int((500000 + row * 1900000) / 9525)
    reg = img[y0:y0 + 120, x0:x0 + 200]
    dark = reg.sum(axis=2) < 600
    if not dark.any():
        return None
    ys, xs = np.where(dark)
    core = Counter(map(tuple, reg[dark])).most_common(1)[0][0]
    rows = dark.sum(axis=1)
    underline = [y0 + i for i, v in enumerate(rows) if v >= 0.8 * (xs.max() - xs.min() + 1)]
    return tuple(int(v) for v in core), (int(xs.min() + x0), int(xs.max() + x0)), (int(ys.min() + y0), int(ys.max() + y0)), underline[-4:]


for m in meta:
    j = int(m["box"])
    print(f"{m['label']:28} export colour/x/y/underline rows {analyse(gt, j)}")
    print(f"{'':28} ours   colour/x/y/underline rows {analyse(me, j)}")
