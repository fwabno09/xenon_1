"""Read `gen_bullet_decks.py`'s exports: where the FIRST line of a bulleted paragraph starts, against the second line, in PowerPoint's export and in this engine's render.

usage: python -I report_bullets.py DECK_DIR EXPORT_DIR [ENGINE_EXE]
  DECK_DIR holds bullets.pptx and meta.csv; EXPORT_DIR holds bullets/slideN.png (export_slides.ps1). With an ENGINE_EXE each slide is rendered too
  (`render ... --scale 1.0`) and its offsets printed beside PowerPoint's.

For each box (the top one right-to-left and right-aligned, the bottom one left-to-right) the ink of line 1 is split into its BULLET (the cluster at the start
side, followed by a gap of at least 0.2 em) and its TEXT; `first` is where the text starts, `second` where line 2's ink starts, and `shift` the first line's
text start measured INWARD from the second line's (positive = the first line is pushed further in than the continuation line: what a bullet wider than its hang
does). Pixels of a 960-wide export (96 dpi).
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
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"))))
BOXES = [("rtl", 31, 346), ("ltr", 378, 693)]
X0, X1 = 40, 920


def grey(p):
    return np.asarray(Image.open(p).convert("L"), dtype=np.float64)


def lines_of(img, y0, y1):
    dark = img[y0:y1, X0:X1] < 140
    rows = np.where(dark.any(1))[0]
    out, start, prev = [], None, None
    for y in rows:
        if start is None:
            start = y
        elif y - prev > 3:
            out.append((start + y0, prev + y0))
            start = y
        prev = y
    if start is not None:
        out.append((start + y0, prev + y0))
    return out


def clusters(cols, gap):
    out, start, prev = [], None, None
    for x in cols:
        if start is None:
            start = x
        elif x - prev > gap:
            out.append((start, prev))
            start = x
        prev = x
    if start is not None:
        out.append((start, prev))
    return out


def measure(img, direction, y0, y1, size_pt):
    lns = lines_of(img, y0, y1)
    # the paragraph's lines are the tall groups (a bullet alone never forms a group: it shares line 1's rows)
    lns = [l for l in lns if l[1] - l[0] > 0.3 * size_pt * 96 / 72]
    if len(lns) < 2:
        return None
    em = size_pt * 96 / 72
    res = []
    for k in (0, 1):
        a, b = lns[k]
        cols = np.where((img[a:b + 1, X0:X1] < 140).any(0))[0] + X0
        res.append(clusters(list(cols), 0.2 * em))
    first, second = res
    if direction == "rtl":
        bullet = first[-1]
        text_first = first[-2] if len(first) >= 2 and first[-1][1] - first[-1][0] < 1.3 * em else first[-1]
        edge1 = text_first[1]
        edge2 = second[-1][1]
        return {"bullet": bullet, "first": edge1, "second": edge2, "shift": edge2 - edge1}
    bullet = first[0]
    text_first = first[1] if len(first) >= 2 and first[0][1] - first[0][0] < 1.3 * em else first[0]
    edge1 = text_first[0]
    edge2 = second[0][0]
    return {"bullet": bullet, "first": edge1, "second": edge2, "shift": edge1 - edge2}


def engine_png(k):
    out = os.path.join(tempfile.gettempdir(), "report_bullets_render.png")
    subprocess.run([exe, "render", os.path.join(deck_dir, "bullets.pptx"), "--slide", str(k), "--scale", "1.0", "-o", out], capture_output=True, timeout=300)
    return grey(out)


print(f"{'slide':>5} {'bullet':>6} {'marL':>7} {'indent':>8} {'pt':>3} dir |  PowerPoint: bullet x  first second shift | engine: shift")
for row in meta:
    k = int(row["slide"])
    size = int(row["size_pt"])
    pp = grey(os.path.join(export_dir, "bullets", f"slide{k}.png"))
    en = engine_png(k) if exe else None
    for direction, y0, y1 in BOXES:
        a = measure(pp, direction, y0, y1, size)
        b = measure(en, direction, y0, y1, size) if en is not None else None
        if a is None:
            print(f"{k:5d} {row['bullet']:>6} {row['marl']:>7} {row['indent']:>8} {size:3d} {direction}  (no two lines)")
            continue
        s = f"{k:5d} {row['bullet']:>6} {row['marl']:>7} {row['indent']:>8} {size:3d} {direction} | {a['bullet'][0]:4d}..{a['bullet'][1]:4d} {a['first']:5d} {a['second']:6d} {a['shift']:+5d}"
        if b is not None:
            s += f" | {b['shift']:+5d}  (diff {b['shift'] - a['shift']:+d})"
        print(s)
