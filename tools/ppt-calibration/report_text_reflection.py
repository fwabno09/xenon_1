"""Fit PowerPoint's TEXT reflection (`a:reflection` in a run's `a:effectLst`) from the exports of `gen_text_reflection_decks.py`.

usage: python -I report_text_reflection.py EXPORTS_DIR      (EXPORTS_DIR holds trefl_a, trefl_b, trefl_c, trefl_d, each with slide1..N.png from `export_slides.ps1`)

What it measures, and what it found (rule 55 of docs/PROGRESS.md):

* `trefl_a` (the fade, blur 0): each line is MIRRORED about its baseline and the copy's alpha is a linear ramp over `u = depth / (|sy| L)`: `stA` up to `stPos`, falling to `endA` at
  `endPos`, held beyond it. `L` is the line's baseline below the top of its line box (Arial: 35.7 / 61.55 / 92.9 px at 28 / 48 / 72 pt, 20.0 px of inset subtracted from the baseline
  row), fitted with rms 0.002 of alpha over six settings per size.
* `trefl_c` (the blur): the mirror image is blurred by a gaussian of sigma = a third of `blurRad` x 0.9847 x (size / 72 pt)^(2/3), the law of a run's text shadow (fitted 0.40 / 0.90 / 1.40 px
  for 1 / 2 / 3 pt at 72 pt, predicted 0.44 / 0.88 / 1.31).
* `trefl_d` (the distance): the mirror image starts `gap = dist x size in points x 11/192` px below the baseline (4.125 x `dist` at 72 pt); the ramp then starts at `gap (1 - |sy| / 2)` and ends at
  `gap + |sy| L` (alpha 1 at the first, 0 at the second for the default ramp).
* `trefl_b` (the content): an "Ig" reflects like an "I" (the axis is the baseline, not the ink bottom), two paragraphs reflect line by line, and the same effect on the SHAPE of a no-fill text box
  mirrors the whole box about its bottom edge instead.
"""
import os
import sys

import numpy as np
from PIL import Image

EXPORTS = sys.argv[1]
SIZES = {1: 28, 2: 48, 3: 72}


def load(deck, n):
    path = os.path.join(EXPORTS, deck, f"slide{n}.png")
    return (255 - np.asarray(Image.open(path).convert("L")).astype(float)) / 255.0


def box(img, j):
    x0, y0 = 30 + (j % 4) * 240, 30 + (j // 4) * 330
    return img[y0:y0 + 300, x0:x0 + 200]


def stem(sub):
    cols = np.where(sub[:90].sum(axis=0) > 5)[0]
    return sub[:, cols[len(cols) // 2]]


def ramp(u, st_a, end_a, st_pos, end_pos):
    if u <= st_pos:
        return st_a
    if u >= end_pos:
        return end_a
    return st_a + (end_a - st_a) * (u - st_pos) / (end_pos - st_pos)


def fit_ramp():
    # (stA, endA, stPos, endPos, |sy|) of the `trefl_a` boxes 1..7 that carry no distance
    settings = {1: (1.0, 0.0, 0.0, 1.0, 1.0), 2: (0.5, 0.0, 0.0, 1.0, 1.0), 3: (1.0, 0.0, 0.0, 0.5, 1.0), 4: (1.0, 0.0, 0.3, 1.0, 1.0),
                5: (1.0, 0.5, 0.0, 1.0, 1.0), 7: (1.0, 0.0, 0.0, 1.0, 0.5)}
    print("trefl_a: axis b and fade length L (rms of alpha) per size")
    out = {}
    for n, pt in SIZES.items():
        img = load("trefl_a", n)
        ref = stem(box(img, 0))
        full = np.where(ref > 0.98)[0]
        base = full.max() + 1.0
        stem_h = base - (full.min() - ref[full.min() - 1])
        prof = {j: stem(box(img, j)) for j in settings}
        best = None
        l_lo, l_hi = {28: 30, 48: 55, 72: 85}[pt], {28: 42, 48: 68, 72: 100}[pt]
        for b in np.arange(base - 1.0, base + 1.0001, 0.05):
            for length in np.arange(l_lo, l_hi, 0.05):
                err, cnt = 0.0, 0
                for j, (st_a, end_a, st_pos, end_pos, sy) in settings.items():
                    for r in range(int(base) + 1, int(base + sy * stem_h) - 1):
                        a = ramp((r + 0.5 - b) / (sy * length), st_a, end_a, st_pos, end_pos)
                        err += (prof[j][r] - a) ** 2
                        cnt += 1
                e = (err / cnt) ** 0.5
                if best is None or e < best[0]:
                    best = (e, b, length)
        print(f"  {pt} pt: reference baseline row {base:.2f}; fitted axis {best[1]:.2f}, L {best[2]:.2f} (axis - 20 px inset = {best[1] - 20:.2f}), rms {best[0]:.4f}")
        out[pt] = best
    return out


def fit_gap(lengths):
    print("trefl_d: gap, ramp start and end per distance")
    for n, pt in SIZES.items():
        img = load("trefl_d", n)
        ref = stem(box(img, 0))
        base = np.where(ref > 0.98)[0].max() + 1.0
        for j, dpt, sy in ((1, 2, 1.0), (2, 4, 1.0), (3, 8, 1.0), (4, 16, 1.0), (7, 4, 0.5)):
            col = stem(box(img, j))
            below = col[int(base):]
            nz = np.where(below > 0.004)[0]
            s, e = nz.min(), nz.max()
            rows = np.arange(s + 2, e - 1)
            d, a = rows + 0.5, below[rows]
            m = (a > 0.05) & (a < 0.98)
            slope, icpt = np.polyfit(d[m], a[m], 1)
            gap = dpt * 4 / 3 * pt * 11 / 192
            length = lengths[pt][2]
            print(f"  {pt} pt dist {dpt:2d} pt sy {sy}: ink starts +{s}; fitted ramp alpha 1 at {(1 - icpt) / slope:6.1f} (model {gap * (1 - sy / 2):6.1f}), "
                  f"alpha 0 at {-icpt / slope:6.1f} (model {gap + sy * length:6.1f})")


if __name__ == "__main__":
    fitted = fit_ramp()
    fit_gap(fitted)
