"""Ink extents of every row of gen_table_width_decks.py's tables, in the export and in this engine's render: the first and last ink column (sub-pixel, by the coverage of the outermost
column) and the width, per string and size, with the difference ours - export.

usage: python -I report_table_widths.py EXPORT_DIR OURS_DIR NAME [sizes] [strings]   (EXPORT_DIR holds slide1.png ..; OURS_DIR ours1.png ..; sizes e.g. 12,20)
Environment: the generator's XENON_TW_SIZES / XENON_TW_STRINGS when they were used.
"""
import os
import sys

import numpy as np
from PIL import Image

export_dir, ours_dir = sys.argv[1:3]
SIZES_PT = [int(v) for v in os.environ.get("XENON_TW_SIZES", "12,20").split(",")]
STRINGS = os.environ.get("XENON_TW_STRINGS", "AVATAR WAVE|To Wave Type|Summary of Lower-Level Identity|office fifth affix|Typography Yo.|LTLTLT P. V. Y.|the quick brown fox|1234567890 $%&").split("|")
X0, Y0 = 500000 / 9525.0, 300000 / 9525.0


def ink_extent(img, y0, y1):
    reg = 1.0 - img[int(y0):int(y1), int(X0) - 6:] / 255.0
    cols = reg.max(axis=0)
    idx = np.where(cols > 0.04)[0]
    if len(idx) == 0:
        return None
    lo, hi = idx.min(), idx.max()
    return int(X0) - 6 + lo + (1 - min(cols[lo], 1.0)), int(X0) - 6 + hi + min(cols[hi], 1.0)


total = 0.0
n = 0
for si, sz in enumerate(SIZES_PT):
    gt = np.asarray(Image.open(os.path.join(export_dir, f"slide{si + 1}.png")).convert("L"), dtype=float)
    me = np.asarray(Image.open(os.path.join(ours_dir, f"ours{si + 1}.png")).convert("L"), dtype=float)
    h = sz * 12700 * 2.0 / 9525.0
    print(f"--- {sz} pt")
    for j, text in enumerate(STRINGS):
        y0, y1 = Y0 + j * h, Y0 + (j + 1) * h
        a, b = ink_extent(gt, y0, y1), ink_extent(me, y0, y1)
        if a is None or b is None:
            print(f"{text:34} missing (export {a}, ours {b})")
            continue
        wa, wb = a[1] - a[0], b[1] - b[0]
        total += wb - wa
        n += 1
        print(f"{text:34} export [{a[0]:7.2f}, {a[1]:7.2f}] width {wa:7.2f} | ours [{b[0]:7.2f}, {b[1]:7.2f}] width {wb:7.2f} | ours - export {wb - wa:+6.2f}")
print(f"mean width difference over {n} rows: {total / max(n, 1):+.3f} px")
