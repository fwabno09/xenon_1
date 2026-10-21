"""Verdict of every box of gen_break_decks.py, in the export and in this engine's render: is there a line break after the character? The box's first line is "xx nnnnnnC" when a break after C is allowed
and "xx" alone when it is not, so the verdict is the right edge of line 1's ink (wide / narrow) and the number of text lines.

usage: python -I report_breaks.py DECK_DIR EXPORT_DIR OURS_DIR   (EXPORT_DIR holds slide1.png ..; OURS_DIR ours1.png ..)
"""
import csv
import os
import sys
import unicodedata

import numpy as np
from PIL import Image

deck_dir, export_dir, ours_dir = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta_breaks.csv"), encoding="utf-8")))
EMU = 9525.0
COLS = 3
COL_STEP, ROW_STEP = 3100000, 600000
X0, Y0 = 250000, 150000


def verdict(img, j):
    col, row = j % COLS, j // COLS
    x0, y0 = (X0 + col * COL_STEP) / EMU, (Y0 + row * ROW_STEP) / EMU
    reg = 1.0 - img[int(y0) + 6:int(y0) + 60, int(x0):int(x0) + 322] / 255.0  # below the previous row's descenders, left of the next column's box
    rows = reg.max(axis=1)
    lines, inline = [], False
    for i, v in enumerate(rows):
        if v > 0.3 and not inline:
            inline = True
            s = i
        elif v <= 0.3 and inline:
            inline = False
            lines.append((s, i))
    if inline:
        lines.append((s, len(rows)))
    lines = [(a, e) for a, e in lines if e - a >= 8]  # a text line is 13+ px of ink; shorter bands are stray descenders
    if not lines:
        return None
    s, e = lines[0]
    cols = reg[s:e].max(axis=0)
    idx = np.where(cols > 0.3)[0]
    right = idx.max() + 1 - 9.6 if len(idx) else 0.0
    return "WIDE" if right > 60 else "narrow", right, len(lines)


bad = []
for m in meta:
    si, j, cp = int(m["slide"]), int(m["box"]), int(m["codepoint"])
    gt = np.asarray(Image.open(os.path.join(export_dir, f"slide{si}.png")).convert("L"), dtype=float)
    me = np.asarray(Image.open(os.path.join(ours_dir, f"ours{si}.png")).convert("L"), dtype=float)
    a, b = verdict(gt, j), verdict(me, j)
    name = unicodedata.name(chr(cp), "?")
    flag = ""
    if a is None or b is None or a[0] != b[0]:
        flag = "   <-- DIFFERS"
        bad.append((cp, name, a, b))
    print(f"U+{cp:04X} {name[:34]:34} export {a[0] if a else None} (right {a[1]:5.1f}, {a[2]} lines) | ours {b[0] if b else None} (right {b[1]:5.1f}, {b[2]} lines){flag}")
print(f"\n{len(bad)} of {len(meta)} characters differ")
