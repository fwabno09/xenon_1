"""Read PowerPoint's export of `gen_alpha_colour_decks.py` (black page = slide 1, white page = slide 2) and recover each ramp's ALPHA and COLOUR separately.

Per pixel and channel: `out_white - out_black = 255 * (1 - alpha)` (the colour cancels) and `out_black = alpha * c`.

usage: python -I report_alpha_colour.py EXPORT_DIR      (the directory holding slide1.png and slide2.png)
"""
import os
import sys

import numpy as np
from PIL import Image

D = sys.argv[1]
black = np.asarray(Image.open(os.path.join(D, "slide1.png")).convert("RGB"), float)
white = np.asarray(Image.open(os.path.join(D, "slide2.png")).convert("RGB"), float)


def hexrgb(h):
    return np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)], float)


RED, GREEN, BLUE, WHITE, BLACK = (hexrgb(h) for h in ("FF0000", "00FF00", "0000FF", "FFFFFF", "000000"))
# name, x, y, w, h, direction, [(pos, colour, alpha)]
ROWS = [
    ("red100->blue0", 100, 10, 256, 40, "right", [(0, RED, 1.0), (1, BLUE, 0.0)]),
    ("red50->blue50", 100, 70, 256, 40, "right", [(0, RED, 0.5), (1, BLUE, 0.5)]),
    ("red100->blue50", 100, 130, 256, 40, "right", [(0, RED, 1.0), (1, BLUE, 0.5)]),
    ("red50->blue100", 100, 190, 256, 40, "right", [(0, RED, 0.5), (1, BLUE, 1.0)]),
    ("white0->red100", 100, 250, 256, 40, "right", [(0, WHITE, 0.0), (1, RED, 1.0)]),
    ("black0->red100", 100, 310, 256, 40, "right", [(0, BLACK, 0.0), (1, RED, 1.0)]),
    ("red0->blue100", 100, 370, 256, 40, "right", [(0, RED, 0.0), (1, BLUE, 1.0)]),
    ("red100|green50|blue0", 100, 430, 256, 40, "right", [(0, RED, 1.0), (0.5, GREEN, 0.5), (1, BLUE, 0.0)]),
    ("red100->blue0 512", 100, 490, 512, 40, "right", [(0, RED, 1.0), (1, BLUE, 0.0)]),
    ("red100->blue0 left", 100, 550, 256, 40, "left", [(0, RED, 1.0), (1, BLUE, 0.0)]),
]


def recover(row_y, x0, w):
    xs = np.arange(x0, x0 + w)
    ob = black[row_y, xs]
    ow = white[row_y, xs]
    diff = ow - ob  # 255 (1 - alpha), per channel
    alpha = 1.0 - diff.mean(axis=1) / 255.0
    alpha8 = np.round(alpha * 255.0)
    with np.errstate(divide="ignore", invalid="ignore"):
        colour = np.where(alpha[:, None] > 0.04, ob / np.maximum(alpha[:, None], 1e-9), np.nan)
    return alpha8, colour, diff


for name, x0, y0, w, h, direction, stops in ROWS:
    y = y0 + h // 2
    alpha8, colour, diff = recover(y, x0, w)
    print("\n%s (%s, W=%d)" % (name, direction, w))
    spread = np.abs(diff - diff.mean(axis=1, keepdims=True)).max()
    print("  channels agree on alpha to within %.1f levels" % spread)
    ps = np.array([s[0] for s in stops], float)
    a_stops = np.array([s[2] for s in stops], float)
    p = np.arange(w)
    for sample in (0, w // 8, w // 4, w // 2, 3 * w // 4, 7 * w // 8, w - 1):
        tt = ((sample + 0.5) / w) if direction == "right" else (1 - (sample + 0.5) / w)
        a_model = 255.0 * np.interp(tt, ps, a_stops)
        # the colour weight of a two-stop ramp from the channel with the largest delta
        c = colour[sample]
        text = "  x+%3d: alpha8 obs %5.1f (straight %.1f)  colour obs %s" % (sample, alpha8[sample], a_model, "-" if np.isnan(c).any() else str(np.round(c, 1)))
        if len(stops) == 2 and not np.isnan(c).any():
            c0, c1 = stops[0][1], stops[1][1]
            if direction == "left":
                c0, c1 = c1, c0
            d = c1 - c0
            k = int(np.argmax(np.abs(d)))
            wgt = (c[k] - c0[k]) / d[k]
            text += "  weight %.3f (t centre %.3f)" % (wgt, ((sample + 0.5) / w))
        print(text)
