"""Where PowerPoint draws the axis labels relative to the plot's INSIDE rectangle, from its own PNG exports of sweep_textpos.py.

Cases: kind col|bar|line, text size 8 10 14 20, bold or not; a 480 x 320 chart at (20, 20) pt; categories Aa Bb Cc Dd; values 0..5.
"""
import itertools, json, sys
import numpy as np
from PIL import Image
from scipy import ndimage

S = 4 / 3
res = json.load(open("chartsweep/textpos1_results.json"))
order = [f"{kind}_s{sz}_b{int(bold)}" for kind, sz, bold in itertools.product(("col", "bar", "line"), (8, 10, 14, 20), (False, True))]


def png(label):
    return np.asarray(Image.open(f"chartsweep/png/textpos1_0/slide{order.index(label) + 1}.png").convert("RGB")).astype(np.int32)


def comps(img, x0, y0, x1, y1, thresh=100):
    reg = img[int(y0):int(y1), int(x0):int(x1)]
    mask = np.abs(reg - 255).sum(axis=2) > thresh
    lab, n = ndimage.label(mask, structure=np.ones((3, 3)))
    out = []
    for k in range(1, n + 1):
        ys, xs = np.where(lab == k)
        out.append((xs.min() + int(x0), ys.min() + int(y0), xs.max() + 1 + int(x0), ys.max() + 1 + int(y0), len(xs)))
    return out


def inside(label):
    return [float(v) for v in res[label]["plot"]["inside"].split()]


def pt(px):
    return px / S - 24
