"""Outline of every box of gen_line_ref_decks.py's slide, in the export and in this engine's render: the colour, and the width in pixels, of what sits just outside the
box's FFFFCC fill on its top edge (a box is 1,800,000 x 1,200,000 EMU, 189 x 126 px, on a 960 x 720 canvas).

usage: python -I report_line_ref.py DECK_DIR EXPORT_PNG OURS_PNG
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, gt_png, me_png = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
gt = np.asarray(Image.open(gt_png).convert("RGB"), dtype=int)
me = np.asarray(Image.open(me_png).convert("RGB"), dtype=int)


def analyse(img, j):
    col, row = j % 4, j // 4
    x0, y0 = (300000 + col * 2150000) / 9525, (400000 + row * 1900000) / 9525
    xm = int(x0 + 94)
    top = int(round(y0))
    # the column through the box's top edge: from 6 px above to 4 px inside
    cells = [tuple(int(v) for v in img[y, xm]) for y in range(top - 6, top + 5)]
    # ink = anything that is neither the white slide nor the FFFFCC fill
    ink = [(top - 6 + i, c) for i, c in enumerate(cells) if c not in ((255, 255, 255), (255, 255, 204))]
    return ink


for m in meta:
    j = int(m["box"])
    print(f"{m['label']:30} export {analyse(gt, j)}")
    print(f"{'':30} ours   {analyse(me, j)}")
