"""Where does the horizontal start of a line of text sit, in PowerPoint's export and in this engine's render? Reads the decks of
gen_xphase_decks.py: per (typeface, size) and box phase (the box's left edge steps through a pixel in 1/8 px), the sub-pixel LEFT EDGE
of the first five flat stems of "HEIL" (H, H, E, I, L) on a row 70% of the way down the capitals, minus the box's exact left edge
plus inset. Linear coverage is assumed at the edge pixels (first and last inked pixel of a stem).

usage: python -I report_xphase.py DECK_DIR EXPORT_DIR [OURS_DIR]
  EXPORT_DIR / OURS_DIR hold xph_<key>/slide<N>.png (the exporter's layout; render ours the same way:
  xenon render DECK.pptx --slide N --scale 1.0 -o OURS_DIR/xph_<key>/slide<N>.png)
Prints, per typeface and size, the eight phases' offsets of stem 0 (edge - exact left, px) for the export, and for ours when given,
then the mean offset (ours - export) per stem.

With --run (decks made with XENON_XPH_TEXT=llllllllll, one stem per glyph) it prints instead, for the boxes in BOX= (default 0), the left
edge of each of the ten stems relative to the box's exact left and the SPACINGS between them -- whole numbers in the export, in the hinted
and the unhinted regime alike (Arial 18 pt: 5 6 5 5 6 5 5 6 5; 32 pt: 10 9 10 9 ...), which is how the glyph-origin rule
(`render::glyph_offset_px`) was read off.
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

RUN_MODE = "--run" in sys.argv
args = [a for a in sys.argv[1:] if a != "--run"]
deck_dir, export_dir = args[0:2]
ours_dir = args[2] if len(args) > 2 else None
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
BOXES, EMU_PER_PX = 8, 9525
X0, COL_W, ROW_H, Y0 = 300000, 2200000, 1300000, 300000


def box_geom(j, lins):
    x = X0 + (j % 4) * COL_W + round(j * EMU_PER_PX / BOXES)
    return x / EMU_PER_PX + lins / EMU_PER_PX, (Y0 + (j // 4) * ROW_H) / EMU_PER_PX


def stems_left_edges(img, x_exact, y_top):
    """Left edges (sub-pixel) of the first five stems on a row 70% down the cap height; None when not found."""
    x0 = int(x_exact) - 6
    y0 = int(y_top)
    win = (255 - img[y0:y0 + 110, x0:x0 + 140]) / 255.0
    rows = np.where(win.max(axis=1) > 0.5)[0]
    if len(rows) < 6:
        return None
    top, bot = rows.min(), rows.max()
    row = int(round(top + 0.70 * (bot - top)))
    line = win[row]
    edges, i, n = [], 0, len(line)
    while i < n and len(edges) < 5:
        if line[i] > 0.03:
            j = i
            while j < n and line[j] > 0.03:
                j += 1
            if j - i >= 2:  # a stem, not a speck
                first = line[i]
                edges.append(x0 + i + (1.0 - min(first, 1.0)))
            i = j
        else:
            i += 1
    return edges if len(edges) == 5 else None


def load(base, key, slide):
    return np.asarray(Image.open(os.path.join(base, f"xph_{key}", f"slide{slide}.png")).convert("L"), dtype=float)


def run_stems(img, x_exact, y_top, n=10):
    """(left edge, right edge) of the first n stems on the row half way down a run of identical flat-stemmed glyphs."""
    x0, y0 = int(x_exact) - 6, int(y_top)
    win = (255 - img[y0:y0 + 110, x0:x0 + 330]) / 255.0
    rows = np.where(win.max(axis=1) > 0.5)[0]
    if len(rows) < 6:
        return None
    line = win[int(round(rows.min() + 0.5 * (rows.max() - rows.min())))]
    out, i, m = [], 0, len(line)
    while i < m and len(out) < n:
        if line[i] > 0.03:
            j = i
            while j < m and line[j] > 0.03:
                j += 1
            out.append((x0 + i + (1 - min(line[i], 1.0)), x0 + j - 1 + min(line[j - 1], 1.0)))
            i = j
        else:
            i += 1
    return out if len(out) == n else None


if RUN_MODE:
    boxes = [int(v) for v in os.environ.get("BOX", "0").split(",")]
    for m in meta:
        key, slide, sz, lins = m["key"], int(m["slide"]), int(m["sz_pt"]), int(m["lins"])
        try:
            images = [("export", load(export_dir, key, slide))] + ([("ours", load(ours_dir, key, slide))] if ours_dir else [])
        except FileNotFoundError:
            continue
        print(f"== {key} {sz} pt (ppem {sz * 96 / 72:.2f})")
        for j in boxes:
            xe, yt = box_geom(j, lins)
            for label, img in images:
                st = run_stems(img, xe, yt)
                if st is None:
                    print(f"  box {j} {label}: no stems")
                    continue
                left = [a for a, _ in st]
                print(f"  box {j} {label:6} edges rel. exact: " + " ".join(f"{e - xe:6.3f}" for e in left))
                print(f"         {'':6} spacings:        " + " ".join(f"{left[k + 1] - left[k]:6.3f}" for k in range(len(left) - 1)))
    sys.exit(0)


keys = []
for m in meta:
    if m["key"] not in keys:
        keys.append(m["key"])
for key in keys:
    print("==", key)
    for m in [mm for mm in meta if mm["key"] == key]:
        slide, sz, lins = int(m["slide"]), int(m["sz_pt"]), int(m["lins"])
        try:
            gt = load(export_dir, key, slide)
            me = load(ours_dir, key, slide) if ours_dir else None
        except FileNotFoundError:
            continue
        g_off, o_off = [], []
        for j in range(BOXES):
            xe, yt = box_geom(j, lins)
            eg = stems_left_edges(gt, xe, yt)
            eo = stems_left_edges(me, xe, yt) if me is not None else None
            g_off.append(None if eg is None else [e - xe for e in eg])
            o_off.append(None if eo is None else [e - xe for e in eo])
        fmt = lambda v: "  ?  " if v is None else f"{v[0]:5.2f}"
        line = f"{sz:3d} pt  export stem0 offsets by phase 0..7/8: " + " ".join(fmt(v) for v in g_off)
        print(line)
        if me is not None:
            print("        ours   stem0 offsets by phase           : " + " ".join(fmt(v) for v in o_off))
            ok = [(a, b) for a, b in zip(g_off, o_off) if a is not None and b is not None]
            if ok:
                d = np.mean([[bo - ao for ao, bo in zip(a, b)] for a, b in ok], axis=0)
                print("        mean (ours - export) per stem: " + " ".join(f"{v:+.3f}" for v in d))
