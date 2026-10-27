"""How PowerPoint emboldens a CHART label of a face with one weight (Lucida Sans Unicode), read off its own exports of `gen_chart_bold_decks.py`'s decks.

A glyph drawn together with a copy of itself shifted right by `a` pixels grows, in every pixel row, each run of ink by `a` at its right end (while the gap to the
next run is wider than `a`): the added ink is `a` times the runs counted over the rows, so `a` = (ink of the bold - ink of the regular) / (ink runs of the
regular), inside the labels' own neighbourhood (the bars and the rest of the slide are identical in both exports). Put in by this renderer at 0.5, 1.0 and 1.5 px
the estimate comes back at 0.50, 1.0 and 1.5 px (3% under at 10 pt and 1.5 px). `fit` is the best shift of the regular export united with itself (the coverage
of a sub-pixel shift is the linear interpolation of the row, the union their maximum), which agrees below 27 px to the em and under-reads above it. The `ink`
column is the bold's text ink over the regular's (neutral pixels only: the teal bars are excluded by saturation).

usage: python report_chart_bold.py EXPORT_DIR [PREFIX]
  EXPORT_DIR holds <PREFIX>_<size>_b0/slide5.png and _b1 as export_slides.ps1 writes them (PREFIX defaults to `data`, the `--labels data` decks).
Only the rows above 330 are read (the data labels; the category labels hang below the plot).

MEASURED (aascu slide 5, 10 to 72 pt, 13 to 96 px to the em): the smear is 1.08, 1.04, 1.04, 0.90, 1.16, 1.53 and 2.21 px at 10, 14, 20, 28, 36, 48 and 72 pt --
a device pixel up to an em of about 42 px and a 42nd of the em from there up; left edges stay (a translated or two-sided union fits worse). A label turned 45 degrees
gets much less: the same chart's category labels add 17 to 22% of ink at every size from 10 to 28 pt (a straight label 58% at 10 pt, 18% at 28), 1.1 to 1.3 at 90
degrees; the shifted union fits them in no direction.
"""
import os
import sys

import numpy as np
from PIL import Image
from scipy.ndimage import binary_dilation, shift as ndshift

EXPORTS = sys.argv[1] if len(sys.argv) > 1 else "exports"
PREFIX = sys.argv[2] if len(sys.argv) > 2 else "data"
ROWS = 330


def load(sz, b):
    return np.asarray(Image.open(os.path.join(EXPORTS, f"{PREFIX}_{sz}_b{b}", "slide5.png")).convert("RGB"), dtype=np.float64)


def sizes():
    found = set()
    for name in os.listdir(EXPORTS):
        if name.startswith(PREFIX + "_") and name.endswith("_b0"):
            found.add(int(name[len(PREFIX) + 1:-3]))
    return sorted(found)


for sz in sizes():
    r, b = load(sz, 0), load(sz, 1)
    gr, gb = r.mean(2), b.mean(2)
    cr, cb = (255.0 - gr) / 255.0, (255.0 - gb) / 255.0
    diff = np.abs(cb - cr) > 0.03
    diff[ROWS:, :] = False
    mask = binary_dilation(diff, iterations=4)
    ppem = sz / 100 * 96 / 72
    gain = float((cb - cr)[mask].sum())
    ink = cr >= 0.5
    runs = int(((ink[:, :-1] & ~ink[:, 1:]) & mask[:, :-1]).sum())
    err = lambda m: float(np.abs(m - cb)[mask].mean())
    fit = min((err(np.maximum(cr, ndshift(cr, (0, a), order=1, mode="constant", cval=0.0))), a) for a in np.arange(0.0, 4.01, 0.05))
    neutral = ((r.max(2) - r.min(2)) < 25) & ((b.max(2) - b.min(2)) < 25) & mask
    ratio = float((255 - gb)[neutral].sum() / (255 - gr)[neutral].sum())
    print(f"{sz / 100:g} pt ({ppem:5.1f} px em): smear {gain / runs:.2f} px (1/{ppem / (gain / runs):.0f} em)   fit {fit[1]:.2f} px   ink x{ratio:.3f}")
