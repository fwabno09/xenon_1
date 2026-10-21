"""Where are an underline, a strikethrough and a double underline, relative to the baseline, in PowerPoint's export and in this engine's render?
Reads the decks of gen_underline_decks.py. The baseline is the bottom edge of the left stem of the "H" of the plain box (sub-pixel, linear
coverage at the edge row); a decoration is read in the columns past the box's "HI", where the tail of no-break spaces leaves no glyph ink:
each band of rows there is reported as (top edge, thickness) in pixels, the top edge measured DOWN from the baseline (negative = above it).

usage: python -I report_underline.py DECK_DIR EXPORT_DIR [OURS_DIR]
  EXPORT_DIR / OURS_DIR hold <key>/slide<N>.png (render ours the same way:
  xenon render DECK.pptx --slide N --scale 1.0 -o OURS_DIR/<key>/slide<N>.png)
Prints, per typeface and size, the bands of each decoration kind for the four columns (regular/bold at phase 0 and 1/2 px), the export's
first, ours below it when given.
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir = sys.argv[1:3]
ours_dir = sys.argv[3] if len(sys.argv) > 3 else None
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
EMU_PER_PX = 9525
X0, COL_W, Y0, ROW_H = 285750, 2200000, 285750, 1257300
COLUMNS = [(0, 0.0), (0, 0.5), (1, 0.0), (1, 0.5)]
KINDS = ["sng", "strike", "dbl", "heavy"]  # rows 1..4
W_PX, H_PX = COL_W // EMU_PER_PX, ROW_H // EMU_PER_PX


def window(img, c, r, phase):
    x = X0 // EMU_PER_PX + c * (COL_W // EMU_PER_PX)
    y = (Y0 + r * ROW_H + round(phase * EMU_PER_PX)) / EMU_PER_PX
    y0 = int(y)
    return (255.0 - img[y0:y0 + H_PX, x:x + W_PX]) / 255.0, y0


def baseline_and_right(win):
    """(baseline edge, cap top edge, right-most inked column) of the plain box, or None."""
    cmax = win.max(axis=0)
    cols = np.where(cmax > 0.5)[0]
    if len(cols) == 0:
        return None
    first = cols[0]
    run = [first]
    while run[-1] + 1 < len(cmax) and cmax[run[-1] + 1] > 0.5:
        run.append(run[-1] + 1)
    stem = max(run, key=lambda x: win[:, x].sum())
    col = win[:, stem]
    rows = np.where(col > 0.02)[0]
    r_first, r_last = rows.min(), rows.max()
    # a thin stem straddles two pixel columns, so its darkness is below 1 even on a fully covered row: normalise by a row inside the stem
    col = np.minimum(col / col[r_first + int(0.25 * (r_last - r_first))], 1.0)
    rows = np.where(col > 0.02)[0]
    r_first, r_last = rows.min(), rows.max()
    bottom = r_last + col[r_last]
    top = r_first + (1.0 - col[r_first])
    right = np.where(cmax > 0.02)[0].max()
    return bottom, top, right


def bands(win, right, tail_start=5, tail_w=30):
    """Bands of rows in the no-ink tail columns: [(top edge, thickness)] in window coordinates."""
    seg = win[:, right + tail_start:right + tail_start + tail_w]
    if seg.shape[1] < tail_w:
        return None
    c = seg.mean(axis=1)
    out, y = [], 0
    while y < len(c):
        if c[y] > 0.02:
            j = y
            while j < len(c) and c[j] > 0.02:
                j += 1
            band = c[y:j]
            thick = float(band.sum())
            top = y + (1.0 - min(band[0], 1.0)) if len(band) > 1 else y + (1.0 - band[0]) / 2.0
            out.append((top, thick))
            y = j
        else:
            y += 1
    return out


def measure(base, key, slide):
    img = np.asarray(Image.open(os.path.join(base, key, f"slide{slide}.png")).convert("L"), dtype=float)
    res = {}
    for ci, (bold, phase) in enumerate(COLUMNS):
        plain, _ = window(img, ci, 0, phase)
        info = baseline_and_right(plain)
        if info is None:
            continue
        bottom, top, right = info
        rec = {"base": bottom, "cap": bottom - top}
        for k, kind in enumerate(KINDS):
            win, _ = window(img, ci, k + 1, phase)
            bs = bands(win, right)
            rec[kind] = None if bs is None else [(t - bottom, th) for t, th in bs]
        res[(bold, phase)] = rec
    return res


def fmt(rec, kind):
    b = rec.get(kind) if rec else None
    if not b:
        return "      -      "
    return " ".join(f"{t:5.2f}/{th:4.2f}" for t, th in b[:2]).ljust(11 if len(b) == 1 else 23)


for m in meta:
    key, slide, sz = m["key"], int(m["slide"]), float(m["sz_pt"])
    try:
        gt = measure(export_dir, key, slide)
        me = measure(ours_dir, key, slide) if ours_dir else None
    except FileNotFoundError:
        continue
    for (bold, phase), rec in sorted(gt.items()):
        head = f"{m['face']:16} {sz:6.2f}pt b{bold} ph{phase:3.1f} base {rec['base']:7.2f} cap {rec['cap']:5.2f}"
        print(head + " | export " + " | ".join(f"{k}:{fmt(rec, k)}" for k in KINDS))
        if me and (bold, phase) in me:
            o = me[(bold, phase)]
            print(f"{'':16} {'':6}   {'':2} {'':5} base {o['base']:7.2f} cap {o['cap']:5.2f} | ours   " + " | ".join(f"{k}:{fmt(o, k)}" for k in KINDS))
