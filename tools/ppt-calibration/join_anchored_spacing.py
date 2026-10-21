"""Read PowerPoint's baseline rows out of the anchored-with-spacing calibration exports. No engine build is needed: the
boxes sit at known positions (see gen_anchored_spacing_decks.py), so the shape's exact top and height are computed here and
each line's baseline is the bottom edge of the flat stems of "HEIL" inside the box's window.

usage: python -I join_anchored_spacing.py DECK_DIR EXPORT_DIR OUT.csv
One CSV row per measured line: key,pt,anchor,lines,spacing,set,box,line,top,cy,g_edge,tins,bins  (top, cy and the insets in exact
pixels; a deck without inset columns means 4.8 px each).
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, out_csv = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
BOXES, SETS, PH, BASE_H, EMU_PER_PX = 8, 3, 24, 2000000, 9525


def line_bottoms(gt, bgc, x0, x1, y0, y1, ppem):
    sub = gt[y0:y1, x0:x1]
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
                    bots.append(y0 + i + (col[i] if i < len(col) else 0.0))
                r = None
    if not bots:
        return []
    bots = np.sort(np.array(bots))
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


geom = {}
bp = os.path.join(deck_dir, "boxes.csv")
if os.path.exists(bp):
    for b in csv.DictReader(open(bp, encoding="utf-8")):
        geom[(b["key"], int(b["slide"]), int(b["box"]))] = (int(b["x"]), int(b["y"]), int(b["cy"]))
rows, bad = [], 0
for m in meta:
    key, slide, pt, anchor, lines, sp, k = m["key"], int(m["slide"]), int(m["pt"]), m["anchor"], int(m["lines"]), int(m["spacing"]), int(m["set"])
    gp = os.path.join(export_dir, f"anch_{key}", f"slide{slide}.png")
    if not os.path.exists(gp):
        bad += 1
        continue
    gt = np.asarray(Image.open(gp).convert("RGB"), dtype=np.float64)
    bgc = gt[2, 2]
    ppem = round(pt * 96 / 72)
    for j in range(BOXES):
        col, row = j % 4, j // 4
        phase = k * BOXES + j
        if (key, slide, j) in geom:
            gx, gy, gcy = geom[(key, slide, j)]
            cy, top, x0 = gcy / EMU_PER_PX, gy / EMU_PER_PX, int(gx / EMU_PER_PX)
        else:
            cy = (BASE_H + round(phase * EMU_PER_PX / PH)) / EMU_PER_PX
            top = (300000 + row * 3200000 + round(k * EMU_PER_PX / SETS)) / EMU_PER_PX
            x0 = int((300000 + col * 2200000) / EMU_PER_PX)
        y0 = max(int(top) - 10, 0)
        y1 = min(int(top + cy) + 10, gt.shape[0])
        found = line_bottoms(gt, bgc, x0, x0 + 105, y0, y1, ppem)
        if len(found) != lines:
            bad += 1
            continue
        for ln, g in enumerate(found):
            rows.append((key, pt, anchor, lines, sp, k, j, ln, top, cy, g, int(m.get("tins") or 45720) / EMU_PER_PX, int(m.get("bins") or 45720) / EMU_PER_PX))
with open(out_csv, "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["key", "pt", "anchor", "lines", "spacing", "set", "box", "line", "top", "cy", "g_edge", "tins", "bins"])
    w.writerows(rows)
print(len(rows), "line measurements;", bad, "boxes/slides skipped")
