"""PowerPoint's PEN: what a shape's outline is, measured on the stroke labs and scored with a numpy copy of the 8 x 4 origin sampler (`fit_fixed_point.py`'s).

Three decks, all black outlines on white, five or three pens each, exported with `export_slides.ps1` (960 x 720):

* `gen_stroke_decks.py`  (strokes.pptx):  squares, lines, ellipses and triangles TURNED 5 to 85 degrees, pens 0.75 / 1 / 2 / 3 / 4.5 pt.
* `gen_stroke0_decks.py` (strokes0.pptx): the same kinds plus round rects and diamonds UNTURNED, at eighth-pixel positions.
* `gen_stroke_thin_decks.py` (strokes_thin.pptx): turned squares and lines with pens 0.25 / 0.5 / 0.75 / 1 / 1.5 pt.

What it finds (numbers are units of error = sum |model - export| / 255 over the cells):

1. **A shape turned off the grid has a pen of its EXACT width, never under 1 px**: 0.25, 0.5 and 0.75 pt all carry 1.00 px of ink, 1 pt 1.33, 1.5 pt 2.00 (`ink`), and its outline is the polygon of the offset
   segments, perpendicular to them, from the corners rounded up to 1/16 px (turned squares: 45.8 units over 9 angles at 0.75 pt; a 1 px pen measured along the minor axis instead: 264).
2. **An unturned shape has a pen of a whole number of pixels** (1 pt 1.33 px -> 1, 2 pt 2.67 -> 3, 0.25 to 0.75 pt -> 1), and **an ODD pen is centred on pixel centres: the path moves (+0.5, +0.5)** before it is widened
   (3 px triangles: 1639.6 units over nine cells without, 101.5 with the segment pieces alone; 0.0 with the offset polygon's miter joins, which the engine takes from `tiny_skia`'s stroker).
3. **A one-pixel pen on an unturned shape is a THIN LINE**: every segment is a parallelogram whose thickness is 1 px along the MINOR axis (a shallow segment thick vertically, a steep one horizontally), not
   perpendicular to it, so a diagonal carries 1/sqrt(2) of the ink per pixel of length: the ink is 0.707 (diamond), 0.923 (triangle) and 0.910 (ellipse) of perimeter x width, and the model (path +0.5, ceil16
   vertices, union of the pieces) gets 4.5 (triangle), 4.4 (diamond) and 5.6 (ellipse, with the fills' curve pipeline) units over nine cells (a perpendicular pen 136 for the triangle).

usage: python -I fit_pen.py STROKES_EXPORT STROKES0_EXPORT STROKES_THIN_EXPORT
"""
import math
import os
import sys

import numpy as np
from PIL import Image

sys.stdout.reconfigure(encoding="utf-8")
N = 16


def ceil16(v):
    return math.ceil(v * N - 1e-3) / N


def samples(poly, x0, y0, x1, y1):
    """Boolean grid (rows * 4, columns * 8) of the origin samples inside one simple polygon."""
    w, h = x1 - x0, y1 - y0
    edges = []
    n = len(poly)
    for i in range(n):
        a, b = poly[i], poly[(i + 1) % n]
        if a[1] == b[1]:
            continue
        lo, hi = (a, b) if a[1] < b[1] else (b, a)
        edges.append((lo[1], hi[1], lo[0], (hi[0] - lo[0]) / (hi[1] - lo[1])))
    grid = np.zeros((h * 4, w * 8), bool)
    for r in range(h * 4):
        y = y0 + r / 4.0
        xs = sorted(e[2] + (y - e[0]) * e[3] for e in edges if e[0] <= y < e[1])
        for a, b in zip(xs[0::2], xs[1::2]):
            first = max(0, math.ceil((a - x0) * 8))
            last = min(w * 8, math.ceil((b - x0) * 8))
            if last > first:
                grid[r, first:last] = True
    return grid


def gray(grid, w, h):
    return 255.0 - np.floor(grid.reshape(h, 4, w, 8).sum(axis=(1, 3)) / 32.0 * 255 + 0.5)


def load(directory, slide):
    return np.asarray(Image.open(os.path.join(directory, "slide%d.png" % slide)).convert("L"), float)


def centre(col, row):
    return 20 + col * 105 + 50, 25 + row * 110 + 50


def rotate(pts, cx, cy, deg):
    t = math.radians(deg)
    c, s = math.cos(t), math.sin(t)
    return [(cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c) for x, y in pts]


def piece(p, q, pen, mode):
    """The parallelogram of one segment: `perp` offsets perpendicular to it, `minor` along the minor axis."""
    dx, dy = q[0] - p[0], q[1] - p[1]
    if mode == "minor":
        o = (0.0, pen / 2) if abs(dx) >= abs(dy) else (pen / 2, 0.0)
    else:
        length = math.hypot(dx, dy)
        o = (-dy / length * pen / 2, dx / length * pen / 2)
    return [(ceil16(p[0] + o[0]), ceil16(p[1] + o[1])), (ceil16(q[0] + o[0]), ceil16(q[1] + o[1])),
            (ceil16(q[0] - o[0]), ceil16(q[1] - o[1])), (ceil16(p[0] - o[0]), ceil16(p[1] - o[1]))]


def cell_error(img, cx, cy, path, pen, mode):
    x0, y0, x1, y1 = max(0, cx - 52), max(0, cy - 55), min(960, cx + 53), min(720, cy + 55)
    grid = np.zeros(((y1 - y0) * 4, (x1 - x0) * 8), bool)
    for i in range(len(path)):
        grid |= samples(piece(path[i], path[(i + 1) % len(path)], pen, mode), x0, y0, x1, y1)
    return np.abs(img[y0:y1, x0:x1] - gray(grid, x1 - x0, y1 - y0)).sum() / 255.0


def main():
    if len(sys.argv) != 4:
        print(__doc__)
        sys.exit(2)
    turned, unturned, thin = sys.argv[1:4]
    print("== 1. turned squares: error over the 9 angles, perpendicular vs minor-axis pen (the pen in px) ==")
    img = load(turned, 1)
    for row, pen in ((0, 1.0), (1, 4.0 / 3.0), (2, 8.0 / 3.0)):
        errs = {}
        for mode in ("perp", "minor"):
            tot = 0.0
            for col in range(9):
                cx, cy = centre(col, row)
                path = rotate([(cx - 30, cy - 30), (cx + 30, cy - 30), (cx + 30, cy + 30), (cx - 30, cy + 30)], cx, cy, 5.0 + 10.0 * col)
                tot += cell_error(img, cx, cy, path, pen, mode)
            errs[mode] = tot
        print("   row %d pen %.3f px: perpendicular %7.1f   minor axis %7.1f" % (row, pen, errs["perp"], errs["minor"]))
    print("== 2. ink of PowerPoint / (perimeter x nominal pen) for turned squares and lines, pens 0.25 .. 1.5 pt (effective pen px = ink / perimeter) ==")
    for slide, per, name in ((1, 240.0, "square"), (2, 70.0, "line")):
        im = load(thin, slide)
        out = []
        for row, wpt in enumerate((0.25, 0.5, 0.75, 1.0, 1.5)):
            inks = []
            for col in range(9):
                cx, cy = centre(col, row)
                win = im[max(0, cy - 55):cy + 55, max(0, cx - 55):min(960, cx + 55)]
                inks.append((255 - win).sum() / 255.0)
            out.append("%.2f pt: %.3f px" % (wpt, np.mean(inks) / per))
        print("   %-6s " % name + "   ".join(out))
    print("== 3. unturned triangle outlines (box snapped to whole pixels): error over nine cells by pen model and path shift ==")
    img = load(unturned, 4)
    snap = lambda v: math.ceil(v - 0.5)
    for row, pen, label in ((0, 1.0, "1 px pen"), (2, 3.0, "3 px pen")):
        line = []
        for mode in ("minor", "perp"):
            for shift in (0.0, 0.5):
                tot = 0.0
                for col in range(9):
                    cx, cy = centre(col, row)
                    x0 = snap(cx - 30 + (col % 8) / 8.0) + shift
                    y0 = snap(cy - 30 + (col * 3 % 8) / 8.0) + shift
                    path = [(x0 + 30, y0), (x0 + 60, y0 + 60), (x0, y0 + 60)]
                    tot += cell_error(img, cx, cy, path, pen, mode)
                line.append("%s shift %.1f: %7.1f" % (mode, shift, tot))
        print("   %s: " % label + "   ".join(line))


if __name__ == "__main__":
    main()
