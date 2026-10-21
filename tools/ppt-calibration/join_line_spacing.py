"""Read PowerPoint's baseline rows out of the line-spacing calibration exports. No engine build is needed: the text boxes
sit at known positions, so `Y0` is known exactly and each line's baseline is the bottom edge of the flat stems of "HEIL".

usage: python -I join_line_spacing.py DECK_DIR EXPORT_DIR OUT.csv

DECK_DIR holds `meta.csv` and the decks from gen_line_spacing_decks.py; EXPORT_DIR the PNGs export_slides.ps1 wrote for
them (one directory per deck, `slide<N>.png`). One CSV row per measured line:
key,pt,spacing,box,line,y0,g_edge  -- `y0` the exact device y of the box's text top (shape top 6 px + inset).
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, out_csv = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
PHASES_PX = [0.0, 0.30, 0.72]
LINES = 4
SHAPE_TOP_PX = 6.0
INSET_PX = 4.8


def line_bottoms(gt, bgc, x0, x1, ppem):
    """Cluster the bottom edges of long vertical runs of ink into text lines; returns the sorted line baselines."""
    sub = gt[:, x0:x1]
    d = np.abs(sub - bgc).mean(axis=2)
    if not (d > 30).any():
        return []
    full = np.percentile(d[d > 30], 95)
    cov = np.clip(d / full, 0, 1)
    minrun = max(4, int(0.35 * ppem))
    bots = []
    for c in range(cov.shape[1]):
        col = cov[:, c]
        on = col >= 0.85
        r = None
        for i in range(len(on) + 1):
            v = on[i] if i < len(on) else False
            if v and r is None:
                r = i
            if (not v) and r is not None:
                if i - r >= minrun:
                    bots.append(i + (col[i] if i < len(col) else 0.0))
                r = None
    if not bots:
        return []
    bots = np.sort(np.array(bots))
    # group edges within 1.5 px of each other
    groups, cur = [], [bots[0]]
    for b in bots[1:]:
        if b - cur[-1] <= 1.5:
            cur.append(b)
        else:
            groups.append(cur)
            cur = [b]
    groups.append(cur)
    out = []
    for g in groups:
        if len(g) < 3:
            continue
        v = np.round(np.array(g) * 4) / 4
        u, c = np.unique(v, return_counts=True)
        out.append(float(u[np.argmax(c)]))
    return out


rows, bad = [], 0
for m in meta:
    key, slide, pt, sp = m["key"], int(m["slide"]), int(m["pt"]), int(m["spacing"])
    gp = os.path.join(export_dir, f"lnspc_{key}", f"slide{slide}.png")
    if not os.path.exists(gp):
        bad += 1
        continue
    gt = np.asarray(Image.open(gp).convert("RGB"), dtype=np.float64)
    bgc = gt[2, 2]
    ppem = round(pt * 96 / 72)
    for box, phase in enumerate(PHASES_PX):
        x0 = int(48 + box * 310)
        x1 = x0 + 300
        lines = line_bottoms(gt, bgc, x0, x1, ppem)
        if len(lines) != LINES:
            bad += 1
            print(f"skip {key} {pt}pt {sp} box {box}: {len(lines)} lines {lines}")
            continue
        y0 = SHAPE_TOP_PX + INSET_PX + phase
        for ln, g in enumerate(lines):
            rows.append((key, pt, sp, box, ln, y0, g))
with open(out_csv, "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["key", "pt", "spacing", "box", "line", "y0", "g_edge"])
    w.writerows(rows)
print(len(rows), "line measurements;", bad, "boxes/slides skipped")
