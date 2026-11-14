"""Compare three models of a fade's 8-bit alpha (old = round at the pixel centre, new = truncate with the direction lead, hyb = truncate only where the ramp is steep) with
every ramp of the alpha lab (`gen_alpha_ramp_decks.py`), alpha8 rows read from PowerPoint's exports; blurred (sigma 2) 1-D error per row and in total.

usage: python -I fade_models.py EXPORT_DIR      (the directory holding the lab's slide1.png ... slide6.png)
"""
import os
import sys

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter1d

LAB = sys.argv[1]
img = {i: np.asarray(Image.open(os.path.join(LAB, "slide%d.png" % i)).convert("RGB"), float) for i in range(1, 7)}


def blur(a):
    return gaussian_filter1d(a, 2.0, mode="nearest", truncate=3.0)


def seg_slopes(ps, al, t, w):
    """levels per pixel of the segment containing each t."""
    out = np.zeros(len(t))
    for i, tt in enumerate(t):
        for (p0, a0), (p1, a1) in zip(zip(ps, al), zip(ps[1:], al[1:])):
            if p0 <= tt < p1:
                out[i] = abs(a1 - a0) / ((p1 - p0) * w)
                break
    return out


def model(left, w, ps, al, direction, kind, s0=None):
    xs = np.arange(left, left + w)
    if direction == "right":
        tc = (xs + 0.5 - left) / w
        tn = (xs + 1.5 - left) / w
    else:
        tc = (left + w - (xs + 0.5)) / w
        tn = tc
    old = np.floor(np.interp(np.clip(tc, 0, 1), ps, al) + 0.5)
    new = np.floor(np.interp(np.clip(tn, 0, 1), ps, al) + 1e-9)
    if kind == "old":
        return old
    if kind == "new":
        return new
    slope = seg_slopes(ps, al, np.clip(tc, 0, 1), w)
    return np.where(slope >= s0, new, old)


def stops(*pairs):
    ps = [p for p, _ in pairs]
    al = [a for _, a in pairs]
    return ps, al


F5 = stops((0.0, 0.0), (0.19, 97.0), (0.35, 201.0), (0.58, 255.0), (1.0, 255.0))
two = lambda a0, a1: stops((0.0, a0), (1.0, a1))  # noqa: E731
ROWS = [
    # name, observed alpha8 row, left, w, stops, direction
    ("256 0>100 right", img[1][40, 100:356, 0], 100, 256, two(0, 255), "right"),
    ("512 0>100 right", img[1][100, 100:612, 0], 100, 512, two(0, 255), "right"),
    ("640 0>100 right", img[3][30, 100:740, 0], 100, 640, two(0, 255), "right"),
    ("768 0>100 right", img[3][115, 100:868, 0], 100, 768, two(0, 255), "right"),
    ("1024 0>100 right", img[3][200, 100:1124, 0], 100, 1024, two(0, 255), "right"),
    ("1100 0>100 right", img[3][285, 100:1200, 0], 100, 1100, two(0, 255), "right"),
    ("1024 100>79 right", img[3][370, 100:1124, 0], 100, 1024, two(255, 201), "right"),
    ("1024 79>100 right", img[3][455, 100:1124, 0], 100, 1024, two(201, 255), "right"),
    ("1024 0>38 right", img[3][540, 100:1124, 0], 100, 1024, two(0, 97), "right"),
    ("1024 3-stop right", img[3][625, 100:1124, 0], 100, 1024, stops((0.0, 0.0), (0.5, 255.0), (1.0, 201.0)), "right"),
    ("512 fade-out right", 255 - img[5][330, 100:612, 1], 100, 512, two(255, 0), "right"),
    ("256 left", img[4][80, 300:556, 0], 300, 256, two(0, 255), "left"),
    ("512 5-stop left", img[4][430, 300:812, 0], 300, 512, F5, "left"),
    ("1024 5-stop left", img[1][160, 0:1024, 0], 0, 1024, F5, "left"),
]
# vertical rows (down / up), 256 px: columns of slide 4
down = img[4][50:306, 130, 0]
up = img[4][50:306, 230, 0]
ROWS += [("256 down", down, 50, 256, two(0, 255), "right"), ("256 up", up, 50, 256, two(0, 255), "left")]

kinds = [("old", None), ("new", None)] + [("hyb%.1f" % s, s) for s in (0.3, 0.5, 0.7, 0.9, 1.1)]
print("%-20s" % "row" + "".join("%9s" % k for k, _ in kinds))
tot = {k: 0.0 for k, _ in kinds}
for name, obs, left, w, (ps, al), d in ROWS:
    line = "%-20s" % name
    for k, s0 in kinds:
        m = model(left, w, ps, al, d, "old" if k == "old" else ("new" if k == "new" else "hyb"), s0)
        err = float(np.abs(blur(m) - blur(obs)).mean())
        tot[k] += err
        line += "%9.3f" % err
    print(line)
print("%-20s" % "SUM" + "".join("%9.3f" % tot[k] for k, _ in kinds))
