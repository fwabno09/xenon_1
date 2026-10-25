"""Engine render vs PowerPoint export of the same synthetic chart slide: where is the ink, in pixels, region by region.

usage: python -I cmp_ink.py ENGINE_EXE
Prints, per case, engine-minus-PowerPoint differences (px; positive = engine is right of / below PowerPoint) of
  value labels (left strip): ink right edge, and each label row's vertical centre;
  category labels (strip below the plot): ink top, ink bottom (baseline for 'Aa..'), per-label x centres;
  (bar charts: the roles swap).
"""
import json, os, subprocess, sys
import numpy as np
from PIL import Image
from scipy import ndimage

S = 4 / 3
HERE = os.path.dirname(os.path.abspath(__file__))


def run_engine(exe, deck, slide, out):
    subprocess.run([exe, "render", deck, "--slide", str(slide), "--scale", "1.0", "-o", out], check=True, capture_output=True)
    return np.asarray(Image.open(out).convert("RGB")).astype(np.int32)


def mask_of(img, box, thresh=120):
    x0, y0, x1, y1 = [int(round(v)) for v in box]
    reg = img[y0:y1, x0:x1]
    return np.abs(reg - 255).sum(axis=2) > thresh, (x0, y0)


def runs(prof):
    out, start = [], None
    for i, v in enumerate(prof):
        if v and start is None:
            start = i
        if not v and start is not None:
            out.append((start, i)); start = None
    if start is not None:
        out.append((start, len(prof)))
    return out


def rows_runs(img, box):
    m, (ox, oy) = mask_of(img, box)
    return [(a + oy, b + oy) for a, b in runs(m.any(axis=1))], m, (ox, oy)


def ink_box(img, box):
    m, (ox, oy) = mask_of(img, box)
    ys, xs = np.where(m)
    if len(xs) == 0:
        return None
    return (xs.min() + ox, ys.min() + oy, xs.max() + 1 + ox, ys.max() + 1 + oy)
