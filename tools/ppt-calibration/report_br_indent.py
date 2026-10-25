"""PowerPoint's export against this engine's render of calib_br_indent.pptx (gen_br_indent_decks.py): the ink left edge of every text line in every box.
usage: python -I report_br_indent.py POWERPOINT.png ENGINE.png
Boxes are the ten 300 x 128 px boxes the generator lays out (two columns, five rows); a bullet mark is its own ink run at the line's left, so the first line of a
bulleted box shows the mark's left edge and the text's left edge both (`mark` / `text`)."""
import sys

import numpy as np
from PIL import Image

NAMES = ["hang", "first", "zero_bullet", "hang_bullet", "none", "hang_long", "first_long", "zero_bullet_long", "hang_bullet_long", "none_long"]
COL_STEP, ROW_STEP, X0, Y0 = 4500000, 1333500, 142875, 142875
PX = 9525


def lines(img, box):
    x0 = (X0 + (box % 2) * COL_STEP) // PX
    y0 = (Y0 + (box // 2) * ROW_STEP) // PX
    g = np.asarray(img.convert("L")).astype(int)[y0:y0 + 128, x0:x0 + 300] < 140
    rows = g.any(axis=1)
    out, y = [], 0
    while y < len(rows):
        if rows[y]:
            s = y
            while y < len(rows) and rows[y]:
                y += 1
            band = g[s:y]
            cols = np.where(band.any(axis=0))[0]
            # runs of ink separated by gaps wider than 5 px: the first is the bullet mark when one exists
            runs, start, prev = [], cols[0], cols[0]
            for c in cols[1:]:
                if c - prev > 5:
                    runs.append((int(start), int(prev)))
                    start = c
                prev = c
            runs.append((int(start), int(prev)))
            out.append((s, runs))
        else:
            y += 1
    return out


pp, en = Image.open(sys.argv[1]), Image.open(sys.argv[2])
for i, name in enumerate(NAMES):
    a, b = lines(pp, i), lines(en, i)
    print(f"{i} {name}: PowerPoint {len(a)} lines, engine {len(b)} lines")
    for k in range(max(len(a), len(b))):
        pa = a[k][1][0][0] if k < len(a) else None
        pb = b[k][1][0][0] if k < len(b) else None
        print(f"    line {k + 1}: left {pa} | {pb}   {'' if pa == pb else '<-- differs'}")
