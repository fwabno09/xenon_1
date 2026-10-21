"""Read PowerPoint's baseline rows out of the paragraph-spacing calibration exports (no engine build: the boxes sit at known
positions, so Y0 is exact and each paragraph's baseline is the bottom edge of the flat stems of "HEIL").

usage: python -I join_para_spacing.py DECK_DIR EXPORT_DIR OUT.csv
CSV rows: key,sizes,lnspc,before,after,box,para,y0,g_edge
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, out_csv = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
PHASES_PX = [0.0, 0.30, 0.72]
PARAS = 5
SHAPE_TOP_PX, INSET_PX = 6.0, 4.8


def line_bottoms(gt, bgc, x0, x1, ppem):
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
    key, slide = m["key"], int(m["slide"])
    sizes = [int(x) for x in m["sizes"].split("/")]
    ppem = round(min(sizes) * 96 / 72)
    gp = os.path.join(export_dir, f"para_{key}", f"slide{slide}.png")
    if not os.path.exists(gp):
        bad += 1
        continue
    gt = np.asarray(Image.open(gp).convert("RGB"), dtype=np.float64)
    bgc = gt[2, 2]
    for box, phase in enumerate(PHASES_PX):
        x0 = int(48 + box * 310)
        found = line_bottoms(gt, bgc, x0, x0 + 300, ppem)
        if len(found) != PARAS:
            bad += 1
            print(f"skip {key} slide {slide} box {box}: {len(found)} lines")
            continue
        y0 = SHAPE_TOP_PX + INSET_PX + phase
        for p, g in enumerate(found):
            rows.append((key, m["sizes"], m["lnspc"], m["before"], m["after"], box, p, y0, g))
with open(out_csv, "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["key", "sizes", "lnspc", "before", "after", "box", "para", "y0", "g_edge"])
    w.writerows(rows)
print(len(rows), "paragraph measurements;", bad, "boxes/slides skipped")
