"""Read `gen_tab_decks.py`'s exports: the ink edge of the A that ends each case's paragraph, in points from the text box's left edge, in PowerPoint's export and in this
engine's render.

usage: python -I report_tabs.py DECK_DIR EXPORT_DIR [ENGINE_EXE]
  DECK_DIR holds tabs.pptx and meta.csv; EXPORT_DIR holds tabs/slideN.png (export_slides.ps1). With an ENGINE_EXE each slide is rendered too (`render ... --scale 1.0`).

A case's paragraph is one line; its LAST ink cluster (clusters split by a gap of 0.4 em) is the A. `edge` says which side is read: `l` its left edge, `r` its right edge, `c` its
centre. The box starts at x = 48 px (36 pt) and has zero insets, so `pt` is the distance from the text origin.
"""
import csv
import os
import subprocess
import sys
import tempfile

import numpy as np
from PIL import Image

deck_dir, export_dir = sys.argv[1], sys.argv[2]
exe = os.path.abspath(sys.argv[3]) if len(sys.argv) > 3 else None
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
BOX_X, BOX_Y, LINE = 48, 31.5, 38.4  # px: the box's left edge and top, and one 24 pt line (1.2 em)
EM = 24 * 96 / 72


def grey(p):
    return np.asarray(Image.open(p).convert("L"), dtype=np.float64)


def clusters(cols, gap):
    out, start, prev = [], None, None
    for x in cols:
        if start is None:
            start = x
        elif x - prev > gap:
            out.append((int(start), int(prev)))
            start = x
        prev = x
    if start is not None:
        out.append((int(start), int(prev)))
    return out


def a_edges(img, row):
    y0, y1 = int(BOX_Y + row * LINE), int(BOX_Y + (row + 1) * LINE)
    cols = np.where((img[y0:y1, :] < 140).any(0))[0]
    cl = clusters(list(cols), 0.4 * EM)
    return cl[-1] if cl else None


def pt(x):
    return round((x - BOX_X) * 0.75, 1)


def engine_png(slide):
    out = os.path.join(tempfile.gettempdir(), "report_tabs_render.png")
    subprocess.run([exe, "render", os.path.join(deck_dir, "tabs.pptx"), "--slide", str(slide), "--scale", "1.0", "-o", out], capture_output=True, timeout=300)
    return grey(out)


print(f"{'#':>2} {'label':50s} edge | PowerPoint pt | engine pt (diff)")
cache = {}
n = 0
for row in meta:
    slide, r, edge, label = int(row["slide"]), int(row["row"]), row["edge"], row["label"]
    n += 1
    pp = grey(os.path.join(export_dir, "tabs", f"slide{slide}.png"))
    a = a_edges(pp, r)
    val = None if a is None else pt({"l": a[0], "r": a[1], "c": (a[0] + a[1]) / 2}[edge])
    s = f"{n:2d} {label:50s} {edge:>4} | {val if val is not None else '-':>13}"
    if exe:
        if slide not in cache:
            cache[slide] = engine_png(slide)
        b = a_edges(cache[slide], r)
        v2 = None if b is None else pt({"l": b[0], "r": b[1], "c": (b[0] + b[1]) / 2}[edge])
        s += f" | {v2 if v2 is not None else '-':>8}" + (f" ({v2 - val:+.1f})" if (v2 is not None and val is not None) else "")
    print(s)
