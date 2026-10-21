"""Which resampling kernel does the export of gen_picture_decks.py's slides agree with? For every slide (one scale) and every band of the test image (A: edges, B: chirp, C: noise) the
mean absolute difference (grey levels) between the export and the source resampled onto the destination rectangle with each candidate kernel, with the minification pre-filter ("aa": the
kernel stretched by 1 / scale) and without ("pt": the kernel sampled at the destination pixel centres only), and the same for this engine's own render.

usage: python -I fit_picture_kernel.py DECK_DIR EXPORT_DIR OURS_DIR     (DECK_DIR holds source.png and meta_pictures.csv; EXPORT_DIR slide1.png ..; OURS_DIR ours1.png ..)
"""
import csv
import math
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir, ours_dir = sys.argv[1:4]
src = np.asarray(Image.open(os.path.join(deck_dir, "source.png")).convert("L"), dtype=float)
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta_pictures.csv"), encoding="utf-8")))
H, W = src.shape


def cubic(b, c):
    def k(t):
        t = abs(t)
        if t < 1:
            return ((12 - 9 * b - 6 * c) * t ** 3 + (-18 + 12 * b + 6 * c) * t ** 2 + (6 - 2 * b)) / 6
        if t < 2:
            return ((-b - 6 * c) * t ** 3 + (6 * b + 30 * c) * t ** 2 + (-12 * b - 48 * c) * t + (8 * b + 24 * c)) / 6
        return 0.0
    return np.vectorize(k)


def lanczos(a):
    def k(t):
        t = abs(t)
        if t < 1e-9:
            return 1.0
        if t >= a:
            return 0.0
        return a * math.sin(math.pi * t) * math.sin(math.pi * t / a) / (math.pi ** 2 * t ** 2)
    return np.vectorize(k)


KERNELS = {  # name: (function, support radius in kernel units)
    "nearest": (lambda t: (np.abs(t) < 0.5).astype(float), 0.5),
    "box": (lambda t: (np.abs(t) < 0.5).astype(float) + 0.5 * (np.abs(np.abs(t) - 0.5) < 1e-9), 0.5),
    "triangle": (lambda t: np.maximum(0.0, 1 - np.abs(t)), 1.0),
    "catmull": (cubic(0, 0.5), 2.0),
    "cubic-0.75": (np.vectorize(lambda t: (lambda a, x: (a + 2) * x ** 3 - (a + 3) * x ** 2 + 1 if x <= 1 else (a * x ** 3 - 5 * a * x ** 2 + 8 * a * x - 4 * a if x < 2 else 0.0))(-0.75, abs(t))), 2.0),
    "mitchell": (cubic(1 / 3, 1 / 3), 2.0),
    "bspline": (cubic(1, 0), 2.0),
    "lanczos2": (lanczos(2), 2.0),
    "lanczos3": (lanczos(3), 3.0),
}


def matrix(n_src, start_px, n_dst, origin_px, scale, kernel, support, aa):
    """Rows: destination pixels start_px .. start_px + n_dst - 1; columns: source pixels. Pixel p covers [p, p + 1); source pixel j covers [j, j + 1) in source units."""
    f = max(1.0, 1.0 / scale) if aa else 1.0
    m = np.zeros((n_dst, n_src))
    js = np.arange(n_src) + 0.5
    for i in range(n_dst):
        u = (start_px + i + 0.5 - origin_px) / scale
        t = (js - u) / f
        w = kernel(t)
        w = np.where(np.abs(t) <= support + 1e-9, w, 0.0)
        s = w.sum()
        m[i] = w / s if s != 0 else w
    return m


def area_matrix(n_src, start_px, n_dst, origin_px, scale):
    """Exact area averaging (Fant): destination pixel p covers [(p - origin) / scale, (p + 1 - origin) / scale) in source units; each source pixel weighs its overlap with that footprint."""
    m = np.zeros((n_dst, n_src))
    for i in range(n_dst):
        a = (start_px + i - origin_px) / scale
        c = (start_px + i + 1 - origin_px) / scale
        lo, hi = int(math.floor(a)), int(math.ceil(c))
        for j in range(max(lo, 0), min(hi, n_src)):
            ov = min(c, j + 1) - max(a, j)
            if ov > 0:
                m[i, j] = ov
        s = m[i].sum()
        if s > 0:
            m[i] /= s
    return m


def err(a, b):
    return float(np.abs(a - b).mean())


for m in meta:
    si, s = int(m["slide"]), float(m["scale"])
    x0, y0, w, h = float(m["x_px"]), float(m["y_px"]), float(m["w_px"]), float(m["h_px"])
    gt = np.asarray(Image.open(os.path.join(export_dir, f"slide{si}.png")).convert("L"), dtype=float)
    me = np.asarray(Image.open(os.path.join(ours_dir, f"ours{si}.png")).convert("L"), dtype=float)
    xs, ys = int(math.floor(x0)) + 3, int(math.floor(y0)) + 3
    xe, ye = int(math.floor(x0 + w)) - 3, int(math.floor(y0 + h)) - 3
    n_x, n_y = xe - xs, ye - ys
    if n_x < 8 or n_y < 8:
        continue
    print(f"=== slide {si}: scale {s}, destination {w:.2f} x {h:.2f} px at ({x0}, {y0})")
    bands = {"A edges": (0, 128), "B chirp": (128, 256), "C noise": (256, 384)}
    results = {}
    for aa in (True, False):
        for name, (kernel, support) in KERNELS.items():
            if not aa and s >= 1:
                continue  # without the pre-filter a magnification is the same as with it
            mx = matrix(W, xs, n_x, x0, s, kernel, support, aa)
            my = matrix(H, ys, n_y, y0, s, kernel, support, aa)
            model = my @ src @ mx.T
            for band, (r0, r1) in bands.items():
                d0 = int(math.ceil(y0 + r0 * s + 3)) - ys
                d1 = int(math.floor(y0 + r1 * s - 3)) - ys
                if d1 - d0 < 3:
                    continue
                g = gt[ys + d0:ys + d1, xs:xe]
                results.setdefault(band, {})[f"{name}{'-aa' if aa else '-pt'}"] = err(model[d0:d1], g)
    if s < 1:
        # two-stage ("mip"): halve k times by exact 2x2 box averaging, k = floor(log2(1 / s)), then resample the reduced image to the destination with each kernel
        k = int(math.floor(math.log2(1.0 / s) + 1e-9))
        red = src
        for _ in range(k):
            red = (red[0::2, 0::2] + red[1::2, 0::2] + red[0::2, 1::2] + red[1::2, 1::2]) / 4.0
        s2 = s * (2 ** k)
        rh, rw = red.shape
        for aa in (True, False):
            for name, (kernel, support) in KERNELS.items():
                if name in ("nearest", "box"):
                    continue
                mx = matrix(rw, xs, n_x, x0, s2, kernel, support, aa)
                my = matrix(rh, ys, n_y, y0, s2, kernel, support, aa)
                model2 = my @ red @ mx.T
                for band, (r0, r1) in bands.items():
                    d0 = int(math.ceil(y0 + r0 * s + 3)) - ys
                    d1 = int(math.floor(y0 + r1 * s - 3)) - ys
                    if d1 - d0 >= 3:
                        results.setdefault(band, {})[f"mip{k}+{name}{'-aa' if aa else '-pt'}"] = err(model2[d0:d1], gt[ys + d0:ys + d1, xs:xe])
        mx, my = area_matrix(W, xs, n_x, x0, s), area_matrix(H, ys, n_y, y0, s)
        model = my @ src @ mx.T
        for band, (r0, r1) in bands.items():
            d0 = int(math.ceil(y0 + r0 * s + 3)) - ys
            d1 = int(math.floor(y0 + r1 * s - 3)) - ys
            if d1 - d0 >= 3:
                results.setdefault(band, {})["AREA(exact)"] = err(model[d0:d1], gt[ys + d0:ys + d1, xs:xe])
    for band in bands:
        if band not in results:
            continue
        r0, r1 = bands[band]
        d0 = int(math.ceil(y0 + r0 * s + 3))
        d1 = int(math.floor(y0 + r1 * s - 3))
        ours = err(me[d0:d1, xs:xe], gt[d0:d1, xs:xe])
        top = sorted(results[band].items(), key=lambda kv: kv[1])[:int(os.environ.get("XENON_FIT_TOP", "5"))]
        print(f"  {band}: ours {ours:6.2f} | best: " + ", ".join(f"{k} {v:5.2f}" for k, v in top))
