"""How far is a bundled ITALIC face's ink from where the authored face's real italic draws it? For each (real italic face, bundled substitute) pair, both are
rasterised at 1000 px to the em; for every Latin letter and digit and every 1/50 em band of its height the ink's x-centroid is compared, weighted by the
smaller ink width in the band. Prints the weighted mean offset (what `ItalicCorrection::shift_milli_em` carries once the slant difference is taken out) and
the slant difference from the two faces' declared `post.italicAngle` (`shear_milli`), and, as a cross-check, the least-squares line dx(y) = k0 + k1 * y.

The real faces are read from C:\\Windows\\Fonts (analysis only; nothing of them is copied or shipped); the substitutes from `crates/xenon-core/assets/fonts`.
The numbers are the rows of `xenon_core::fonts::typeface_italic_correction` (a .5 rounds up there).

usage: python -I fit_italic_outlines.py
Needs Pillow, numpy and fontTools.
"""
import math
import os

import numpy as np
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
A = "C:/Windows/Fonts/"
B = os.path.join(HERE, "..", "..", "crates", "xenon-core", "assets", "fonts") + os.sep
PAIRS = [
    ("Arial italic", A + "ariali.ttf", B + "liberation-sans/LiberationSans-Italic.ttf"),
    ("Arial bold italic", A + "arialbi.ttf", B + "liberation-sans/LiberationSans-BoldItalic.ttf"),
    ("Times New Roman italic", A + "timesi.ttf", B + "tinos/Tinos-Italic.ttf"),
    ("Times New Roman bold italic", A + "timesbi.ttf", B + "tinos/Tinos-BoldItalic.ttf"),
    ("Calibri italic", A + "calibrii.ttf", B + "carlito/Carlito-Italic.ttf"),
    ("Calibri bold italic", A + "calibriz.ttf", B + "carlito/Carlito-BoldItalic.ttf"),
    ("Cambria italic", A + "cambriai.ttf", B + "caladea/Caladea-Italic.ttf"),
    ("Cambria bold italic", A + "cambriaz.ttf", B + "caladea/Caladea-BoldItalic.ttf"),
    ("Courier New italic", A + "couri.ttf", B + "cousine/Cousine-Italic.ttf"),
    ("Courier New bold italic", A + "courbi.ttf", B + "cousine/Cousine-BoldItalic.ttf"),
    ("Consolas italic", A + "consolai.ttf", B + "cousine/Cousine-Italic.ttf"),
    ("Consolas bold italic", A + "consolaz.ttf", B + "cousine/Cousine-BoldItalic.ttf"),
    ("Verdana italic", A + "verdanai.ttf", B + "dejavu-sans/DejaVuSans-Oblique.ttf"),
    ("Verdana bold italic", A + "verdanaz.ttf", B + "dejavu-sans/DejaVuSans-BoldOblique.ttf"),
    ("Georgia italic", A + "georgiai.ttf", B + "tinos/Tinos-Italic.ttf"),
    ("Georgia bold italic", A + "georgiaz.ttf", B + "tinos/Tinos-BoldItalic.ttf"),
    ("Trebuchet MS italic", A + "trebucit.ttf", B + "carlito/Carlito-Italic.ttf"),
    ("Trebuchet MS bold italic", A + "trebucbi.ttf", B + "carlito/Carlito-BoldItalic.ttf"),
    ("Segoe UI italic", A + "segoeuii.ttf", B + "carlito/Carlito-Italic.ttf"),
    ("Segoe UI bold italic", A + "segoeuiz.ttf", B + "carlito/Carlito-BoldItalic.ttf"),
    ("Palatino Linotype italic", A + "palai.ttf", B + "tinos/Tinos-Italic.ttf"),
    ("Palatino Linotype bold italic", A + "palabi.ttf", B + "tinos/Tinos-BoldItalic.ttf"),
]
SIZE = 1000
TEXT = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"


def band_profile(font, ch):
    """{band (1/50 em, y up from the baseline): (ink x-centroid in em from the origin, ink width in px)} for one glyph."""
    try:
        x0, y0, x1, y1 = font.getbbox(ch, anchor="ls")
    except Exception:
        return {}
    if x1 <= x0 or y1 <= y0:
        return {}
    img = Image.new("L", (x1 - x0 + 4, y1 - y0 + 4), 0)
    ImageDraw.Draw(img).text((2 - x0, 2 - y0), ch, font=font, fill=255, anchor="ls")
    a = np.asarray(img, dtype=float) / 255.0
    out = {}
    for r in range(0, a.shape[0], SIZE // 50):
        band = a[r:r + SIZE // 50]
        w = band.sum()
        if w < 3:
            continue
        cx = (band.sum(axis=0) * np.arange(a.shape[1])).sum() / w
        y_em = -((r + SIZE // 100 - 2) + y0) / SIZE
        out[round(y_em * 50)] = ((cx - 2 + x0) / SIZE, w)
    return out


def angle(path):
    return TTFont(path, fontNumber=0)["post"].italicAngle


print(f"{'face':32} {'real/substitute angle':>22} {'shear_milli':>12} {'shift_milli_em':>15} {'mean dx':>9}   cross-check line (all in milli-em; y in em)")
for name, real, sub in PAIRS:
    try:
        fr, fs = ImageFont.truetype(real, SIZE), ImageFont.truetype(sub, SIZE)
    except Exception as e:  # a face not installed on this machine
        print(f"{name:32} skipped: {e}")
        continue
    ys, ds, ws = [], [], []
    for ch in TEXT:
        pr, ps = band_profile(fr, ch), band_profile(fs, ch)
        for k in set(pr) & set(ps):
            ys.append(k / 50)
            ds.append(pr[k][0] - ps[k][0])
            ws.append(min(pr[k][1], ps[k][1]))
    ys, ds, ws = map(np.array, (ys, ds, ws))
    keep = (ys > -0.05) & (ys < 1.0)
    ys, ds, ws = ys[keep], ds[keep], ws[keep]
    ar, as_ = angle(real), angle(sub)
    k1 = math.tan(math.radians(-ar)) - math.tan(math.radians(-as_))
    mean_y, mean_dx = float((ys * ws).sum() / ws.sum()), float((ds * ws).sum() / ws.sum())
    k0 = mean_dx - k1 * mean_y
    w = np.sqrt(ws)
    c0, c1 = np.linalg.lstsq(np.vstack([np.ones_like(ys), ys]).T * w[:, None], ds * w, rcond=None)[0]
    print(f"{name:32} {ar:9.2f} / {as_:7.2f}   {1000 * k1:+11.0f} {1000 * k0:+15.0f} {1000 * mean_dx:+9.1f}   {1000 * c0:+6.1f} + {1000 * c1:+6.1f} * y")
