"""Read the export of `gen_symbol_decks.py`: where does PowerPoint put the "I" after a symbol-font glyph and a space, and which advance model predicts it?

For each size (one slide each) and the two boxes that carry a space (A: Wingdings `U+F0E0`, C: Symbol `U+F0DE`), the left ink column of the "I" (the last ink run of
the row band) is compared with three predictions of the pen position, all from the box's whole-pixel left edge (50 px):
  mu    the glyph advances (2006/2048 em for the arrow, Arial's 569 for the space) rounded to master units (1/8 pt), the pen at `round_half_up(cumulative mu / 6)`;
        what the engine does for any run
  hdmx  the fonts' own device advances (`hdmx`) at the nearest listed ppem: the arrow's 26 px at 27 ppem, Arial's space 8 px
  em    the arrow a whole em wide (what a one-box fit on `lo_sd_tdf106638` seemed to ask for), then the space as `mu`
The bar's left column is `origin + round(Arial "I" left side bearing at that ppem)`. Residuals are prediction minus export, in whole pixels.

Measured (14 sizes, 10 to 48 pt, 28 boxes): `mu` is the closest model (mean +0.68 px, between 0 and +2, exact at 20 and 24 pt), `hdmx` mean +0.75 but from -3 to +5
(+5 at 48 pt), `em` mean +1.29. So the glyph's real advance in master units is the right one. (A fit of the arrow's advance on `lo_sd_tdf106638` alone asked for a
whole em, 2048/2048, and scored 0.069 against 0.112; at the other 13 sizes one em overshoots, so that is not a property of the glyph, and it is left open.)

usage: python -I report_symbol.py EXPORT_DIR      (EXPORT_DIR/slideN.png for the sizes of gen_symbol_decks.py)
"""
import math
import os
import sys

import numpy as np
from fontTools.ttLib import TTFont
from PIL import Image

EXPORT = sys.argv[1]
SIZES = [10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 32, 36, 40, 48]
ROW, Y0, X0 = 150, 30, 50
FONTS = os.environ.get("WINDIR", r"C:\Windows") + "\\Fonts\\"


def left_of_last_run(path, box):
    a = np.asarray(Image.open(path).convert("L"), float)
    band = 255 - a[Y0 + box * ROW: Y0 + box * ROW + 100, :]
    xs = np.nonzero(band.sum(axis=0) > 25)[0]
    runs, s, q = [], xs[0], xs[0]
    for x in xs[1:]:
        if x - q > 3:
            runs.append((s, q))
            s = x
        q = x
    runs.append((s, q))
    return int(runs[-1][0])


def rhu(x):
    return math.floor(x + 0.5)


wing, sym, arial = (TTFont(FONTS + n) for n in ("wingding.ttf", "symbol.ttf", "arial.ttf"))
lsb_i = arial["hmtx"]["I"][1]
space = arial["hmtx"]["space"][0]
print("size  box |  export | mu (resid) | hdmx (resid) | em (resid)")
tot = {"mu": [], "hdmx": [], "em": []}
for si, size in enumerate(SIZES, start=1):
    path = os.path.join(EXPORT, "slide%d.png" % si)
    for box, font, glyph, adv in ((0, wing, "uniF0E0", 2006), (2, sym, "uniF0DE", 2021)):
        ppt = left_of_last_run(path, box)
        ppem = size * 96 / 72
        lsb = round(lsb_i / 2048 * ppem)
        mu_a, mu_s = rhu(adv / 2048 * size * 8), rhu(space / 2048 * size * 8)
        mu = X0 + rhu((mu_a + mu_s) / 6) + lsb
        em = X0 + rhu((rhu(size * 8) + mu_s) / 6) + lsb
        near = min(font["hdmx"].hdmx, key=lambda k: abs(k - ppem))
        hd = X0 + font["hdmx"].hdmx[near][glyph] + arial["hdmx"].hdmx[near]["space"] + lsb
        for k, v in (("mu", mu), ("hdmx", hd), ("em", em)):
            tot[k].append(v - ppt)
        print("%3d   %s   | %6d | %4d (%+d)  | %4d (%+d)    | %4d (%+d)" % (size, "AC"[box // 2], ppt, mu, mu - ppt, hd, hd - ppt, em, em - ppt))
for k, v in tot.items():
    print("%-4s mean %+.2f  max %+d  min %+d" % (k, sum(v) / len(v), max(v), min(v)))
