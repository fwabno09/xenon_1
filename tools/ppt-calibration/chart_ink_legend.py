"""Where PowerPoint draws each legend swatch and label inside the legend's rectangle (chart object model), from its own PNG exports.

Cases of sweep_legend.py (legend1_0 / legend1_1): pos in r l t b, n series 1 2 3 5, names A B, text size 10 14 18, a 480 x 320 column chart at (20, 20) pt.
"""
import itertools, json, sys
import numpy as np
from PIL import Image
from scipy import ndimage

S = 4 / 3
res = json.load(open("chartsweep/legend1_results.json"))
order = [f"{pos}_n{n}_{nk}_s{sz}" for pos, n, nk, sz in itertools.product(("r", "l", "t", "b"), (1, 2, 3, 5), ("A", "B"), (10, 14, 18))]


def png(label):
    i = order.index(label)
    deck, slide = ("legend1_0", i + 1) if i < 50 else ("legend1_1", i - 50 + 1)
    return np.asarray(Image.open(f"chartsweep/png/{deck}/slide{slide}.png").convert("RGB")).astype(np.int32)


def comps(img, x0, y0, x1, y1):
    """Connected ink components inside a pixel box: [(bbox px, is_swatch)]; a swatch is a big filled compact block."""
    reg = img[int(y0):int(y1), int(x0):int(x1)]
    bg = np.array([255, 255, 255])
    d = np.abs(reg - bg).sum(axis=2)
    mask = d > 60
    lab, n = ndimage.label(mask, structure=np.ones((3, 3)))
    out = []
    for k in range(1, n + 1):
        ys, xs = np.where(lab == k)
        out.append((xs.min() + int(x0), ys.min() + int(y0), xs.max() + 1 + int(x0), ys.max() + 1 + int(y0), len(xs)))
    return out


def rel(box, l, t):
    """px bbox -> pt relative to the legend rect (object model coords: frame at 20 pt, +4 shift)."""
    return [round(box[0] / S - 24 - l, 2), round(box[1] / S - 24 - t, 2), round(box[2] / S - 24 - l, 2), round(box[3] / S - 24 - t, 2)]


if __name__ == "__main__":
    for label in sys.argv[1:]:
        d = res[label]
        l, t, w, h = [float(v) for v in d["legend"]["rect"].split()]
        img = png(label)
        x0, y0, x1, y1 = (24 + l) * S - 3, (24 + t) * S - 3, (24 + l + w) * S + 3, (24 + t + h) * S + 3
        cs = comps(img, x0, y0, x1, y1)
        print(label, "legend rect", [l, t, w, h])
        for c in sorted(cs, key=lambda c: (c[1], c[0])):
            print("   comp", rel(c, l, t), "px", c[4])
