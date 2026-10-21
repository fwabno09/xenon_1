"""Effective size under `a:normAutofit fontScale` (decks of gen_fontscale_decks.py): per base size and scale, the cap height (rows) and the
ink width (px) of "HEIL" in the export and in this engine's render, and the em they imply (cap height over the face's cap ratio is
ambiguous at hinted sizes, so the WIDTH, which is linear in the em, is the reading: width_px / width_at_the_unscaled_size * base).

usage: python -I report_fontscale.py DECK_DIR EXPORT_DIR OURS_DIR     (each holding fs_<key>/slide<N>.png)
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, ours_dir = sys.argv[1:4]
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
SCALES = [100000, 92500, 85000, 77500, 70000, 62500, 55000, 47500]
EMU = 9525


def box_window(j):
    col, row = j % 4, j // 4
    return int((200000 + col * 2200000) / EMU), int((200000 + row * 1500000) / EMU)


def measure(img, j):
    x0, y0 = box_window(j)
    win = (255 - img[y0:y0 + 140, x0:x0 + 230]) / 255.0
    rows = np.where(win.max(axis=1) > 0.5)[0]
    cols = np.where(win.max(axis=0) > 0.02)[0]
    if len(rows) == 0 or len(cols) == 0:
        return None
    col_cov = win.max(axis=0)
    a, b = cols[0], cols[-1]
    left = a + (1 - min(col_cov[a], 1.0))
    right = b + min(col_cov[b], 1.0)
    # cap height: the longest run of ink in the first column that has a run of 6+ rows at full coverage (the H's left stem)
    best = None
    for c in range(int(a), int(a) + 12):
        col = win[:, c]
        on = np.where(col > 0.9)[0]
        if len(on) >= 6 and (best is None or len(on) > best[0]):
            best = (len(on), c)
    if best is None:
        return right - left, float("nan")
    col = win[:, best[1]]
    on = np.where(col > 0.9)[0]
    top = on[0] - (col[on[0] - 1] if on[0] > 0 else 0)
    bot = on[-1] + 1 + (col[on[-1] + 1] if on[-1] + 1 < len(col) else 0)
    return right - left, bot - top


def load(base, key, slide):
    return np.asarray(Image.open(os.path.join(base, f"fs_{key}", f"slide{slide}.png")).convert("L"), dtype=float)


for m in meta:
    key, slide, base = m["key"], int(m["slide"]), int(m["base_pt"])
    try:
        gt, me = load(export_dir, key, slide), load(ours_dir, key, slide)
    except FileNotFoundError:
        continue
    print(f"== {key} base {base} pt   (width relative to the unscaled box: GT | ours; cap rows GT | ours)")
    g0, o0 = measure(gt, 0), measure(me, 0)
    for j, scale in enumerate(SCALES):
        g, o = measure(gt, j), measure(me, j)
        if g is None or o is None:
            continue
        eff = base * scale / 100000.0
        print(f"  scale {scale / 1000:5.1f}%  nominal {eff:6.2f} pt   rel width {g[0] / g0[0]:.4f} | {o[0] / o0[0]:.4f}  (scale itself {scale / 100000:.4f})   cap {g[1]:6.2f} | {o[1]:6.2f}")
