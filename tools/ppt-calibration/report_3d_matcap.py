"""Cut the lit HEMISPHERES of `gen_3d_decks.py`'s `matcap3d.pptx` out of its exports: each is the colour-by-normal map of its light rig, material and base
colour (front orthographic camera, directional lights: shading depends on the surface normal only).

usage: python -X utf8 -I report_3d_matcap.py EXPORT_DIR matcap3d_cases.json [--npz OUT.npz] [--only SUBSTR] [--sheet OUT.png]

Prints, per case: the colour at the pole (the normal looking at the camera), the mean, the brightest point and its normal, and the colour 60 degrees off the
pole towards the top, right, bottom and left. `--npz` stores every disc resampled on a 65 x 65 grid of normals (`nx`, `ny` in -1..1, y DOWN as on the slide;
points outside the unit disc are NaN) under its case name; `--sheet` writes the discs side by side for a look.
"""
import json
import math
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
ONLY = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
NPZ = sys.argv[sys.argv.index("--npz") + 1] if "--npz" in sys.argv else None
SHEET = sys.argv[sys.argv.index("--sheet") + 1] if "--sheet" in sys.argv else None
GRID = 65

_slides = {}


def slide(n):
    if n not in _slides:
        _slides[n] = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{n}.png")).convert("RGB")).astype(float)
    return _slides[n]


def sample(img, x, y):
    """Bilinear sample at pixel-centre coordinates (x, y in px, the pixel (i, j) covering [i, i+1) x [j, j+1))."""
    fx, fy = x - 0.5, y - 0.5
    x0, y0 = int(math.floor(fx)), int(math.floor(fy))
    tx, ty = fx - x0, fy - y0
    h, w = img.shape[:2]
    x0c, x1c = min(max(x0, 0), w - 1), min(max(x0 + 1, 0), w - 1)
    y0c, y1c = min(max(y0, 0), h - 1), min(max(y0 + 1, 0), h - 1)
    return (img[y0c, x0c] * (1 - tx) + img[y0c, x1c] * tx) * (1 - ty) + (img[y1c, x0c] * (1 - tx) + img[y1c, x1c] * tx) * ty


def matcap(case):
    x, y, w, h = case["box"]
    img = slide(case["slide"])
    cx, cy, r = x + w / 2, y + h / 2, w / 2
    out = np.full((GRID, GRID, 3), np.nan)
    for j in range(GRID):
        for i in range(GRID):
            nx, ny = (i - GRID // 2) / (GRID // 2), (j - GRID // 2) / (GRID // 2)
            if nx * nx + ny * ny > 0.97 ** 2:      # the rim is anti-aliased against the slide
                continue
            out[j, i] = sample(img, cx + nx * r, cy + ny * r)
    return out


def at(mc, nx, ny):
    return mc[int(round(GRID // 2 + ny * (GRID // 2))), int(round(GRID // 2 + nx * (GRID // 2)))]


store = {}
tiles = []
S60 = math.sin(math.radians(60))
for case in CASES:
    if ONLY and ONLY not in case["name"]:
        continue
    mc = matcap(case)
    store[case["name"]] = mc.astype(np.float32)
    lum = np.nanmean(mc, axis=2)
    j, i = np.unravel_index(np.nanargmax(lum), lum.shape)
    bn = ((i - GRID // 2) / (GRID // 2), (j - GRID // 2) / (GRID // 2))
    fmt = lambda c: "%3.0f %3.0f %3.0f" % tuple(c)
    print("%-44s pole %s | mean %s | max %s at n=(%+.2f,%+.2f) | 60deg T %s R %s B %s L %s" % (
        case["name"][:44], fmt(at(mc, 0, 0)), fmt(np.nanmean(mc.reshape(-1, 3), axis=0)), fmt(mc[j, i]), bn[0], bn[1],
        fmt(at(mc, 0, -S60)), fmt(at(mc, S60, 0)), fmt(at(mc, 0, S60)), fmt(at(mc, -S60, 0))))
    if SHEET:
        x, y, w, h = case["box"]
        tiles.append(slide(case["slide"])[y:y + h, x:x + w].astype(np.uint8))
if NPZ:
    np.savez_compressed(NPZ, **store)
    print("wrote", NPZ, len(store), "matcaps")
if SHEET and tiles:
    per = 12
    rows = [np.concatenate(tiles[k:k + per] + [np.full_like(tiles[0], 255)] * (per - len(tiles[k:k + per])), axis=1) for k in range(0, len(tiles), per)]
    Image.fromarray(np.concatenate(rows, axis=0)).save(SHEET)
    print("wrote", SHEET)
