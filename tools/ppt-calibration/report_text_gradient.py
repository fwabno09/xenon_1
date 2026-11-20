"""Read the box PowerPoint runs a gradient TEXT fill over, off the exports of `gen_text_gradient_decks.py`.

usage: python -X utf8 -I report_text_gradient.py EXPORT_DIR CASES.txt     (EXPORT_DIR holds slide1..N.png; CASES.txt is the `tgrad_cases.txt` the generator writes)

The staircase gradient is black, grey (0x90), black, grey in four equal bands, so every black/grey boundary found INSIDE a letter is a quarter of the gradient's box. What it
found (rule 57 of docs/PROGRESS.md), with the frame at (60, 60) px and 96 pt Arial (a 128 px em):

* down: the box is the LINE's own box -- band edges at 98.9 / 137.0 on line one and 252.1 / 290.9 / 329.0 on line two of `v_two`, i.e. 38.4 px quarters from the line's top (60.0,
  213.6): 1.2 em in all, the baseline 0.9724 em below its top; `v_sizes` (a 48 pt run after a 96 pt one) and `v_descender` have the same edges, and at 150% line spacing
  (`v_lnspc`) the box stays the line's own (edges 147.0 / 185.3 / 224.0: the top is the baseline less 0.9724 em, not the pitch's);
* across: the box runs from the line's pen origin to the end of its last advance, over ALL of the line's runs and with leading and trailing spaces counted (`h_spaces`: edges at
  171.1 and 391.6 inside the first and last H, the quarters of six advances from x = 60.9; `h_two_runs` is pixel-identical to `h_one`);
* a line a WordArt warp bends (`v_wave`, `h_wave`): the bands stay STRAIGHT in device space, over the warped ink's bounding box (rows 212.5 / 361 / 510 of a frame 60..660);
* the blend is the one a shape's gradient takes: `v_smooth` (two stops) eases on the erf S-curve in 2.2 space (grey 97 at 22.5% of the box, 182 at 48.5%), five stops blend
  in plain sRGB.
"""
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, NAMES = sys.argv[1], open(sys.argv[2]).read().split()


def load(name):
    return np.asarray(Image.open(os.path.join(EXPORTS, f"slide{NAMES.index(name) + 1}.png")).convert("L")).astype(float)


def band_edges(profile, origin):
    """Sub-pixel positions where an ink profile steps between black and the staircase's grey (0x90). A step is black on one side and grey two pixels on (one blended pixel
    may sit between them), which a letter's own anti-aliased edge against the white page never is."""
    out = []
    for i in range(len(profile) - 2):
        a, m, b = profile[i], profile[i + 1], profile[i + 2]
        if not (min(a, b) < 40 and 110 < max(a, b) < 180):
            continue
        if (a - 72) * (m - 72) <= 0 and m != a:
            pos = origin + i + 0.5 + (72 - a) / (m - a)
        elif m != b:
            pos = origin + i + 1.5 + (72 - m) / (b - m)
        else:
            continue
        if not out or pos - out[-1] > 1.5:
            out.append(pos)
    return out


def ink_box(image):
    ys, xs = np.where(image < 250)
    return xs.min(), ys.min(), xs.max(), ys.max()


def lines_of(image):
    rows = np.where((image < 250).any(axis=1))[0]
    breaks = np.where(np.diff(rows) > 5)[0]
    starts = [rows[0]] + [rows[b + 1] for b in breaks]
    ends = [rows[b] for b in breaks] + [rows[-1]]
    return list(zip(starts, ends))


for name in ("v_one", "v_two", "v_sizes", "v_descender", "v_lnspc"):
    if name not in NAMES:
        continue
    image = load(name)
    x0 = ink_box(image)[0] + 6
    for k, (top, bottom) in enumerate(lines_of(image), start=1):
        edges = band_edges(image[top + 2:bottom + 1, x0], top + 2)
        print(f"{name:12s} line {k}: ink rows {top}..{bottom}; band edges at y = {' '.join('%.1f' % e for e in edges)}")
for name in ("h_one", "h_two_runs", "h_centre", "h_spaces"):
    if name not in NAMES:
        continue
    image = load(name)
    x0, y0, x1, y1 = ink_box(image)
    row = (y0 + y1) // 2
    solid = [x for x in range(x0, x1 + 1) if (image[row - 2:row + 3, x] < 200).all()]
    edges = [e for e in band_edges(image[row, x0:x1 + 1], x0) if int(e) in solid or int(e) + 1 in solid]
    print(f"{name:12s} ink x {x0}..{x1}; band edges inside ink at x = {' '.join('%.1f' % e for e in edges)}")
for name in ("v_wave",):
    if name not in NAMES:
        continue
    image = load(name)
    level = [np.median(image[y][image[y] < 250]) if (image[y] < 250).sum() > 20 else -1 for y in range(image.shape[0])]
    steps = [y for y in range(1, len(level)) if level[y] >= 0 and level[y - 1] >= 0 and abs(level[y] - level[y - 1]) > 60]
    x0, y0, x1, y1 = ink_box(image)
    print(f"{name:12s} ink rows {y0}..{y1}; rows where the bands change: {steps}")
if "v_smooth" in NAMES:
    image = load("v_smooth")
    x0, y0, x1, y1 = ink_box(image)
    samples = [(round((y + 0.5 - 60.0) / 153.6, 3), int(image[y, x0 + 6])) for y in range(y0 + 2, y1 - 1, 16)]
    print(f"v_smooth     grey by fraction of the line box (top 60, 153.6 px): {samples}")
