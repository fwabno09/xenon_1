"""The envelope PowerPoint gave each `gen_warp_decks.py` case: per stem of the H row, its ink top and bottom as fractions of the frame.

usage: python -I report_warp_envelope.py DIR [CASE_NAME_SUBSTRING]      (DIR holds warp_cases.json and exports/warp/slideN.png)

A column is a STEM column when it is inked from top to bottom without a gap and at least 35% as tall as the tallest such column (the H's crossbar
columns are far shorter than the stems of their own neighbourhood). Prints x/w, top/h, bottom/h for every stem column and the extremes.
"""
import json
import os
import sys

import numpy as np
from PIL import Image

d = sys.argv[1]
want = sys.argv[2] if len(sys.argv) > 2 else ""
cases = json.load(open(os.path.join(d, "warp_cases.json")))
FX, FY = 130, 200
for i, case in enumerate(cases, 1):
    if want not in case["name"]:
        continue
    im = np.asarray(Image.open(os.path.join(d, "exports", "warp", f"slide{i}.png")).convert("L"), float)
    w, h = case["w"], case["h"]
    ink = im < 128
    sub = ink[:, FX - 40:FX + w + 40]
    spans = []
    for x in range(sub.shape[1]):
        ys = np.where(sub[:, x])[0]
        if len(ys):
            # a gap-free column: ink from its top to its bottom
            full = (ys.max() - ys.min() + 1) == len(ys)
            spans.append((x + FX - 40, ys.min(), ys.max(), full))
    if not spans:
        print(case["name"], "no ink")
        continue
    tallest = max(b - a + 1 for _, a, b, f in spans if f)
    stems = [(x, a, b) for x, a, b, f in spans if f and (b - a + 1) >= 0.35 * tallest]
    print(f"== {case['name']}  prst {case['prst']} adj {case.get('adj', 'default')}  frame {w} x {h}  stems {len(stems)}  tallest {tallest}px")
    step = max(1, len(stems) // 28)
    for x, a, b in stems[::step]:
        print(f"   x/w {(x + 0.5 - FX) / w:7.4f}   top/h {(a - FY) / h:7.4f}   bottom/h {(b + 1 - FY) / h:7.4f}")
    xs = np.array([x + 0.5 - FX for x, a, b in stems]) / w
    tops = np.array([a - FY for x, a, b in stems]) / h
    bots = np.array([b + 1 - FY for x, a, b in stems]) / h
    print(f"   top  min {tops.min():.4f} max {tops.max():.4f}   bottom min {bots.min():.4f} max {bots.max():.4f}   x range {xs.min():.3f}..{xs.max():.3f}")
