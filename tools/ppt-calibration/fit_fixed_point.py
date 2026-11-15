"""Which fixed-point pipeline reproduces PowerPoint's anti-aliased edges to the last count?

`gen_ellipse_edge_decks.py` found PowerPoint's coverage is a count of 32 point samples (8 x 4 per pixel, at the sub-cell origins) of a flattened polygon. A straight-edged shape rotated off the
grid was still 1/32 px per edge pixel off from its exact geometry at every angle (the old `(+3/32, +5/32)` placement shift hid that), and GDI+ rasterises in 28.4 fixed point. This script scores
the candidate roundings of a path's points to 1/16 px against PowerPoint's own exports:

* **straight edges** (`gen_rot_offset_decks.py`: rects, triangles and diamonds of 40 / 60 / 100 px at 18 angles): exact corners against the same corners rounded UP to 1/16. The rounding gives
  0.0 to 8 units of error a size class (exact corners: 48 to 156);
* **curves** (the rotated ellipses of the same lab, the round rects of `gen_roundrect_decks.py`, and the 40 / 40.5 px discs of `gen_ellipse_edge_decks.py`): the rounding of a Bezier's control
  points and of the vertices its flattening produces, as a grid. Control points UP and flattened vertices to NEAREST give 0.00 units on both discs, 40 on the rotated ellipses (338 for the plain
  float polygon) and 17 on the round rects (60). Rounding the vertices up as well is worse than not rounding them (366 / 103).

The flattening is the power-of-two `m` per quarter arc with `d0 <= 0.23 m^2` (`d0`: the larger distance of a control point from the chord) `gdip.rs` uses; right at its thresholds
(radius 9 to 11, 40 to 50, 160) PowerPoint's own count is not a uniform power of two and that is what the residual is.

usage: python -I fit_fixed_point.py ROT_EXPORT_DIR RR_EXPORT_DIR ELL_EXPORT_DIR
  ROT_EXPORT_DIR  the export of `gen_rot_offset_decks.py`'s `rot_offset.pptx` (slide1..4.png: rect, ellipse, triangle, diamond; 960 x 720)
  RR_EXPORT_DIR   the export of `gen_roundrect_decks.py`'s `roundrect.pptx` (slide1..2.png; 1280 x 720)
  ELL_EXPORT_DIR  the export of `gen_ellipse_edge_decks.py`'s `ellipse_edges.pptx` (slide1..2.png; 1280 x 720)
(export with `export_slides.ps1`)
"""
import math
import os
import sys

import numpy as np
from PIL import Image

sys.stdout.reconfigure(encoding="utf-8")
HERE = os.path.dirname(os.path.abspath(__file__))
K = 0.5522847498307934
FLAT = 0.23
N = 16
MODES = {
    "none": lambda v: v,
    "ceil": lambda v: math.ceil(v * N - 1e-3) / N,
    "round": lambda v: math.floor(v * N + 0.5) / N,
    "floor": lambda v: math.floor(v * N + 1e-3) / N,
}


# ---------------------------------------------------------------- the sampler
def coverage(polys, x0, y0, x1, y1):
    """Counts of the 8 x 4 origin samples inside the polygons (non-zero winding for simple ones == even-odd), per pixel of the window, composited like sequential black blends."""
    w, h = x1 - x0, y1 - y0
    out = np.zeros((h, w))
    for poly in polys:
        edges = []
        n = len(poly)
        for i in range(n):
            a, b = poly[i], poly[(i + 1) % n]
            if a[1] == b[1]:
                continue
            lo, hi = (a, b) if a[1] < b[1] else (b, a)
            edges.append((lo[1], hi[1], lo[0], (hi[0] - lo[0]) / (hi[1] - lo[1])))
        counts = np.zeros((h, w))
        for row in range(h):
            for j in range(4):
                y = y0 + row + j / 4.0
                xs = sorted(e[2] + (y - e[0]) * e[3] for e in edges if e[0] <= y < e[1])
                if len(xs) < 2:
                    continue
                line = np.zeros(w * 8, bool)
                for a, b in zip(xs[0::2], xs[1::2]):
                    first = max(0, math.ceil((a - x0) * 8))
                    last = min(w * 8, math.ceil((b - x0) * 8))
                    if last > first:
                        line[first:last] = True
                counts[row] += line.reshape(w, 8).sum(axis=1)
        out = 1 - (1 - out) * (1 - counts / 32.0)
    return out


def gray_of(cov):
    return 255.0 - np.floor(cov * 255 + 0.5)


def load(path):
    return np.asarray(Image.open(path).convert("L"), float)


# ---------------------------------------------------------------- curves
def dist_chord(p, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    n = math.hypot(dx, dy)
    return abs((p[0] - a[0]) * dy - (p[1] - a[1]) * dx) / n


def cubic(p0, p1, p2, p3, m):
    out = []
    for k in range(1, m + 1):
        t = k / m
        u = 1 - t
        a, b, c, d = u ** 3, 3 * u * u * t, 3 * u * t * t, t ** 3
        out.append((a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]))
    return out


def flatten(seg, qc, qv):
    """One cubic: control points rounded by `qc`, flattened into the power-of-two piece count, vertices rounded by `qv`."""
    d0 = max(dist_chord(seg[1], seg[0], seg[3]), dist_chord(seg[2], seg[0], seg[3]))
    m = 1
    while d0 > FLAT * m * m:
        m *= 2
    c = [(MODES[qc](x), MODES[qc](y)) for x, y in seg]
    return [(MODES[qv](x), MODES[qv](y)) for x, y in cubic(*c, m)]


def rotate(pts, cx, cy, deg):
    t = math.radians(deg)
    c, s = math.cos(t), math.sin(t)
    return [(cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c) for x, y in pts]


def ellipse_segs(cx, cy, size, deg):
    r = size / 2.0
    q = [
        ((cx + r, cy), (cx + r, cy + K * r), (cx + K * r, cy + r), (cx, cy + r)),
        ((cx, cy + r), (cx - K * r, cy + r), (cx - r, cy + K * r), (cx - r, cy)),
        ((cx - r, cy), (cx - r, cy - K * r), (cx - K * r, cy - r), (cx, cy - r)),
        ((cx, cy - r), (cx + K * r, cy - r), (cx + r, cy - K * r), (cx + r, cy)),
    ]
    return [rotate(list(s), cx, cy, deg) for s in q]


# ---------------------------------------------------------------- the rotated-shape lab
ANGLES = [0.0] + [5.0 * k for k in range(1, 18)]
SIZES = [40, 60, 100]
CELLS = [(a, s) for s in SIZES for a in ANGLES]


def centre(i):
    col, row = i % 9, i // 9
    return 70 + col * 105, 75 + row * 110


def rot_polys(kind, qc, qv):
    polys = []
    for i, (a, s) in enumerate(CELLS):
        cx, cy = centre(i)
        h = s / 2.0
        if kind == "ellipse":
            pts = []
            for seg in ellipse_segs(cx, cy, s, a):
                pts += flatten(seg, qc, qv)
            polys.append(pts)
            continue
        base = {
            "rect": [(cx - h, cy - h), (cx + h, cy - h), (cx + h, cy + h), (cx - h, cy + h)],
            "triangle": [(cx, cy - h), (cx + h, cy + h), (cx - h, cy + h)],
            "diamond": [(cx, cy - h), (cx + h, cy), (cx, cy + h), (cx - h, cy)],
        }[kind]
        polys.append([(MODES[qc](x), MODES[qc](y)) for x, y in rotate(base, cx, cy, a)])
    return polys


def rot_error(kind, slide, qc, qv, exports):
    pp = load(os.path.join(exports, "slide%d.png" % slide))
    model = gray_of(coverage(rot_polys(kind, qc, qv), 0, 0, 960, 720))
    res = {40: 0.0, 60: 0.0, 100: 0.0}
    for i, (a, s) in enumerate(CELLS):
        cx, cy = centre(i)
        x0, y0, x1, y1 = max(0, cx - 52), max(0, cy - 55), cx + 53, cy + 55
        res[s] += np.abs(pp[y0:y1, x0:x1] - model[y0:y1, x0:x1]).sum() / 255.0
    return res


# ---------------------------------------------------------------- the round-rect lab
def round_rect_polys(shapes, qc, qv):
    out = []
    for (x, y, w, h, adj) in shapes:
        r = adj / 100000.0 * min(w, h)
        x1, y1 = x + w, y + h
        k = K
        segs = [
            ((x1 - r, y), (x1 - r + k * r, y), (x1, y + r - k * r), (x1, y + r)),
            ((x1, y1 - r), (x1, y1 - r + k * r), (x1 - r + k * r, y1), (x1 - r, y1)),
            ((x + r, y1), (x + r - k * r, y1), (x, y1 - r + k * r), (x, y1 - r)),
            ((x, y + r), (x, y + r - k * r), (x + r - k * r, y), (x + r, y)),
        ]
        q = lambda p: (MODES[qc](p[0]), MODES[qc](p[1]))
        poly = [q((x + r, y)), q((x1 - r, y))] + flatten(segs[0], qc, qv)
        poly += [q((x1, y1 - r))] + flatten(segs[1], qc, qv)
        poly += [q((x + r, y1))] + flatten(segs[2], qc, qv)
        poly += [q((x, y + r))] + flatten(segs[3], qc, qv)
        out.append(poly)
    return out


def rr_error(qc, qv, exports):
    sys.argv = ["x", "."]
    import importlib.util

    spec = importlib.util.spec_from_file_location("gen_rr", os.path.join(HERE, "gen_roundrect_decks.py"))
    gen = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gen)
    tot = 0.0
    for si, shapes in enumerate(gen.SLIDES, start=1):
        pp = load(os.path.join(exports, "slide%d.png" % si))
        for shape, poly in zip(shapes, round_rect_polys(shapes, qc, qv)):
            x, y, w, h, _adj = shape
            x0, y0, x1, y1 = x - 3, y - 3, x + w + 3, y + h + 3
            tot += np.abs(pp[y0:y1, x0:x1] - gray_of(coverage([poly], x0, y0, x1, y1))).sum() / 255.0
    return tot


# ---------------------------------------------------------------- the disc lab
def disc_error(qc, qv, exports):
    """The 40 and 40.5 px discs of `gen_ellipse_edge_decks.py` (all 48 of a slide are the same snapped box: scored once), in pixel units."""
    emu = 9525.0
    eighths = [k / 8.0 for k in range(8)]
    snap = lambda v: float(math.ceil(v - 0.5))
    tot = 0.0
    for slide, size in ((1, 40.0), (2, 40.5)):
        img = load(os.path.join(exports, "slide%d.png" % slide))
        x = round((20 + eighths[0]) * emu) / emu
        y = round((20 + eighths[0]) * emu) / emu
        sx0, sy0, sx1, sy1 = snap(x), snap(y), snap(x + size), snap(y + size)
        win = (int(sx0) - 3, int(sy0) - 3, int(sx1) + 4, int(sy1) + 4)
        cx, cy, rx, ry = (sx0 + sx1) / 2, (sy0 + sy1) / 2, (sx1 - sx0) / 2, (sy1 - sy0) / 2
        qq = [((1, 0), (1, K), (K, 1), (0, 1)), ((0, 1), (-K, 1), (-1, K), (-1, 0)), ((-1, 0), (-1, -K), (-K, -1), (0, -1)), ((0, -1), (K, -1), (1, -K), (1, 0))]
        poly = []
        for seg in qq:
            poly += flatten([(cx + rx * a, cy + ry * b) for a, b in seg], qc, qv)
        cov = coverage([poly], *win)
        target = np.floor((1.0 - img[win[1]:win[3], win[0]:win[2]] / 255.0) * 32 + 0.5) / 32.0
        tot += np.abs(np.floor(cov * 32 + 0.5) / 32.0 - target).sum()
    return tot


def main():
    if len(sys.argv) != 4:
        print(__doc__)
        sys.exit(2)
    rot, rr, ell = sys.argv[1:4]
    print("== straight edges: exact corners against corners rounded UP to 1/16 (units of error per size class, 40 / 60 / 100 px) ==")
    for kind, slide in (("rect", 1), ("triangle", 3), ("diamond", 4)):
        for name, qc in (("exact", "none"), ("up", "ceil"), ("nearest", "round")):
            r = rot_error(kind, slide, qc, "none", rot)
            print("  %-9s %-8s %7.1f %7.1f %7.1f" % (kind, name, r[40], r[60], r[100]))
    print("== curves: rounding of the control points x rounding of the flattened vertices ==")
    print("  %-6s %-7s | %-14s %-12s %-12s" % ("ctrl", "vertex", "rotated ellipses", "round rects", "discs"))
    for qc in ("none", "ceil", "round"):
        for qv in ("none", "ceil", "round"):
            e = sum(rot_error("ellipse", 2, qc, qv, rot).values())
            print("  %-6s %-7s | %14.1f %12.1f %12.2f" % (qc, qv, e, rr_error(qc, qv, rr), disc_error(qc, qv, ell)))


if __name__ == "__main__":
    main()
