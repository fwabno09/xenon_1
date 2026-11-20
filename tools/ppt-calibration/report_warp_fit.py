"""Read how PowerPoint FITS a WordArt line to its frame off the exports of `gen_warp_decks.py OUT warp_cases_fit.json` (and of the `textPlain` sweep of
`warp_cases_span.json`).

usage: python -X utf8 -I report_warp_fit.py EXPORT_DIR CASES.json [--only SUBSTR] [--spans]
       (EXPORT_DIR holds slide1..N.png of the deck built from CASES.json, or an engine's renders of the same deck under the same names)

Per case: the ink's bounding box relative to the frame and, per line, every letter's ink span across (sub-pixel, from the column sums). With `--spans`, for the one-line
`textPlain` cases only: the share of the frame's width the ink covers, beside the state PowerPoint's own 49-step rule predicts for a straight path that long.

What it found (rule 58 of docs/PROGRESS.md), with rows of H, I, T, L, J and A in a 700 x 300 px frame:

* the line's INK is stretched edge to edge, across and down: 0.00 .. 700.00 and 0 .. 300 at every authored size from 14 to 72 pt, with `wrap` none or square, with insets
  of 0 to 48 px (none of them moves a pixel); a leading or a trailing space counts for its advance (`" IIII"` starts 183 px in, `"IIII "` ends at 518);
* the letters keep the pens of the line laid out at its AUTHORED size -- whole pixels there: four I's are 27, 26, 27 px apart at 72 pt and 5, 5, 6 at 14 pt -- with
  unhinted outlines at the ROUNDED em (a 14 pt I is 1.8% wider against its pitch than a 72 pt one: 19 px to the em for 18.67);
* several lines share ONE scale, the widest line's ink being the frame's width, and a narrower line sits by its paragraph's alignment (`l` and `just` left, `ctr`, `r`);
* `textPlain` is one band for the whole block of lines; `textDeflateInflate` gives each of its two lines a band of its own;
* at some widths the ink stops at 48/49 of the frame: PowerPoint walks a guide path in 49 steps and drops the last when `(L / 49) * 49 > L` (`L` the path's length in
  px, single-precision points, double-precision arithmetic): whole pixel widths of residue 2, 5, 15, 18, 25, 28, 38 or 41 modulo 49 from 784 px up, none below.
"""
import json
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
ONLY = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
SPANS = "--spans" in sys.argv


def spans_of(image, y0, y1):
    """Column runs of ink in rows y0..y1 with sub-pixel ends (an edge column's coverage against its inner neighbour's)."""
    colsum = ((255 - image[y0:y1]) / 255.0).sum(axis=0)
    xi = np.where(colsum > 0.5)[0]
    if len(xi) == 0:
        return []
    runs, start = [], xi[0]
    for a, b in zip(xi[:-1], xi[1:]):
        if b - a > 1:
            runs.append((start, a))
            start = b
    runs.append((start, xi[-1]))
    out = []
    for a, b in runs:
        inner_l = colsum[a + 1] if a + 1 <= b else colsum[a]
        inner_r = colsum[b - 1] if b - 1 >= a else colsum[b]
        out.append((a + 1 - min(1.0, colsum[a] / inner_l), b + min(1.0, colsum[b] / inner_r)))
    return out


def cut_short(width_px):
    length = float(np.float32(width_px))
    return (length / 49.0) * 49.0 > length


short, wrong, swept = [], 0, 0
for i, case in enumerate(CASES, start=1):
    if ONLY and ONLY not in case["name"]:
        continue
    path = os.path.join(EXPORTS, f"slide{i}.png")
    if not os.path.exists(path) or os.path.getsize(path) == 0:
        continue
    image = np.asarray(Image.open(path).convert("L")).astype(float)
    fx, fy, fw, fh = case.get("x", 130), case.get("y", 200), case["w"], case["h"]
    ink = image < 128
    rows = np.where(ink.any(axis=1))[0]
    if len(rows) == 0:
        print(f'{case["name"]}: no ink')
        continue
    lines = case.get("lines") or [1]
    if SPANS:
        if case["prst"] != "textPlain" or len(lines) != 1 or case.get("tail") or case.get("text", "").strip() != case.get("text", ""):
            continue
        left, right = spans_of(image, rows[0], rows[-1] + 1)[0][0], spans_of(image, rows[0], rows[-1] + 1)[-1][1]
        span = (right - fx) / fw
        state, rule = span < 0.995, cut_short(fw)
        swept += 1
        wrong += state != rule
        if state:
            short.append(fw)
        if state != rule:
            print(f'{case["name"]:26s} width {fw:10.4f}   ink {left - fx:6.2f} .. {right - fx:8.2f}   span {span:.4f}   rule says {"48/49" if rule else "whole"}   <-- MISMATCH')
        continue
    cols = np.where(ink.any(axis=0))[0]
    print(f'{case["name"]:26s} ink x {cols[0] - fx:7.1f} .. {cols[-1] + 1 - fx:7.1f} of {fw:g}   y {rows[0] - fy:6.1f} .. {rows[-1] + 1 - fy:6.1f} of {fh:g}')
    if len(lines) == 1:
        bands = [(rows[0], rows[-1] + 1)]
    else:
        # two lines: cut at the emptiest row near the middle of the ink
        mid = (rows[0] + rows[-1]) // 2
        lo, hi = mid - int(fh * 0.2), mid + int(fh * 0.2)
        split = lo + int(np.argmin(ink.sum(axis=1)[lo:hi]))
        bands = [(rows[0], split), (split, rows[-1] + 1)]
    for a, b in bands:
        print("      rows %4d..%4d: %s" % (a - fy, b - fy, " ".join("[%.2f %.2f]" % (l - fx, r - fx) for l, r in spans_of(image, a, b))))
if SPANS:
    print(f"textPlain widths read: {swept}; cut to 48/49 at: {' '.join('%g' % w for w in short)}")
    print(f"states the 49-step rule gets wrong: {wrong}")
