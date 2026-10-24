"""Per-glyph horizontal warp of a bundled substitute face onto the real face PowerPoint draws: crates/xenon-core/src/outline_fit.rs.

usage: python -I gen_outline_fit.py OUT.rs [FACE ...]      (default: the wired faces, `FACES`; the `UNWIRED` ones only by name; needs the real faces in C:\\Windows\\Fonts: analysis only, nothing of them is copied)

The substitutes are metric-compatible (every glyph has the real face's advance) and not outline-identical: Calibri's 'f' reaches 35 font units
further right than Carlito's, Carlito's '@' is 14% narrower (1429 against 1656 units), and inside a glyph a stem or a bowl sits a few hundredths
of an em off. A glyph's ink is moved along x only: x' = x + D(x), D piecewise linear through NODES nodes placed at the SUBSTITUTE's own ink-mass
quantiles (2% to 98%) and constant beyond the outer two. Both faces are drawn at EM px to the em (rendered at 4x and averaged down), and the shifts
are the ones that minimise the squared distance between the Gaussian-blurred renders of the real glyph and of the warped substitute, summed over the
blur radii of 14, 20, 28, 44, 64 and 90 ppem slides (sigma = 2 slide px, which is what the corpus metric sees; the large sizes keep a title's glyphs
honest where the blur no longer hides a wiggle): L-BFGS-B with the analytic gradient. The slope of the warp is kept between SLOPE[0] and SLOPE[1],
and RHO times the identity distance penalises its mean squared departure from 1 (RHO 0.5 keeps the median glyph's slopes within 0.70..1.32 for a
distance 4% above the unpenalised fit's). A glyph that the warp improves by less than MIN_GAIN is left out. The table is keyed by the SUBSTITUTE's
glyph id; its units are 2048ths of an em.

An earlier version fitted x_real = a * x_substitute + b per glyph by the ink-mass quantiles (-58.04 over the corpus for Calibri alone); a direct
search of the same two parameters on this objective removes 4 points more of the blurred distance (of the identity's) than that fit did, 9 nodes 21
more, 13 nodes 23 (Calibri, its 30 most frequent characters).
"""
import concurrent.futures
import os
import subprocess
import sys

import numpy as np
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import gaussian_filter
from scipy.optimize import minimize

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "..", "..", "crates", "xenon-core", "assets", "fonts")
WIN = r"C:\Windows\Fonts"

NODES = 13
SLOPE = (0.3, 3.0)
RHO = 0.5
MIN_GAIN = 0.03
EM = 100          # the fit's scale, px to the em
HI = 400          # drawn at 4x and averaged down: no hinting and no pixel phase at the scale that matters
W, H, OX, OY = 260, 230, 60, 150
PPEMS = (14.0, 20.0, 28.0, 44.0, 64.0, 90.0)
SIGMAS = [2.0 * EM / p for p in PPEMS]
# the glyphs worth a row: ASCII, Latin-1 and the punctuation of running text
CODEPOINTS = list(range(0x21, 0x7F)) + list(range(0xA1, 0x100)) + [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC]

# name (the glyph_zones static it rides on), real face, substitute face
FACES = {
    "CALIBRI": (os.path.join(WIN, "calibri.ttf"), 0, os.path.join(ASSETS, "carlito", "Carlito-Regular.ttf")),
    "CALIBRI_BOLD": (os.path.join(WIN, "calibrib.ttf"), 0, os.path.join(ASSETS, "carlito", "Carlito-Bold.ttf")),
    "TIMES_NEW_ROMAN": (os.path.join(WIN, "times.ttf"), 0, os.path.join(ASSETS, "tinos", "Tinos-Regular.ttf")),
    "TIMES_NEW_ROMAN_BOLD": (os.path.join(WIN, "timesbd.ttf"), 0, os.path.join(ASSETS, "tinos", "Tinos-Bold.ttf")),
    "COURIER_NEW": (os.path.join(WIN, "cour.ttf"), 0, os.path.join(ASSETS, "cousine", "Cousine-Regular.ttf")),
    "COURIER_NEW_BOLD": (os.path.join(WIN, "courbd.ttf"), 0, os.path.join(ASSETS, "cousine", "Cousine-Bold.ttf")),
}
# fitted the same way and MEASURED WORSE over the corpus (Arial +0.42 over 92 slides, Cambria +0.45 over 9) as an affine fit: not wired
UNWIRED = {
    "ARIAL": (os.path.join(WIN, "arial.ttf"), 0, os.path.join(ASSETS, "liberation-sans", "LiberationSans-Regular.ttf")),
    "ARIAL_BOLD": (os.path.join(WIN, "arialbd.ttf"), 0, os.path.join(ASSETS, "liberation-sans", "LiberationSans-Bold.ttf")),
    "CAMBRIA": (os.path.join(WIN, "cambria.ttc"), 0, os.path.join(ASSETS, "caladea", "Caladea-Regular.ttf")),
    "CAMBRIA_BOLD": (os.path.join(WIN, "cambriab.ttf"), 0, os.path.join(ASSETS, "caladea", "Caladea-Bold.ttf")),
}


def render(font_hi, ch):
    """The glyph at EM px to the em, anchored at (OX, OY): drawn at HI px and averaged down."""
    k = HI // EM
    im = Image.new("L", (W * k, H * k), 0)
    ImageDraw.Draw(im).text((OX * k, OY * k), ch, font=font_hi, fill=255, anchor="ls")
    a = np.asarray(im, np.float32) / 255.0
    return a.reshape(H, k, W, k).mean((1, 3))


def blur(img, sigma):
    return gaussian_filter(img, sigma, mode="constant", truncate=3.0)


def work_scale(sigma):
    """A wide blur is worked at a lower resolution (the image averaged r x r down, sigma / r): the same blur for a quarter of the pixels."""
    return 1 if sigma < 6.5 else (2 if sigma < 12.0 else 4)


def area_down(img, r):
    if r == 1:
        return img
    h, w = img.shape
    return img[: h - h % r, : w - w % r].reshape(h // r, r, w // r, r).mean((1, 3))


def area_up(g, r, shape):
    """The adjoint of area_down."""
    if r == 1:
        return g
    up = np.repeat(np.repeat(g, r, 0), r, 1) / (r * r)
    out = np.zeros(shape, np.float32)
    out[: up.shape[0], : up.shape[1]] = up
    return out


def ink_nodes(img, qs):
    """Continuous x (pixel edges) of the ink-mass quantiles `qs` of the column profile."""
    col = img.sum(0)
    cum = np.concatenate([[0.0], np.cumsum(col)])
    return np.interp(qs * cum[-1], cum, np.arange(len(col) + 1, dtype=np.float64))


def warp_columns(img, nodes, disp):
    """`img` resampled so the ink at continuous x = nodes[k] lands at nodes[k] + disp[k]; also the source index of every column."""
    n_cols = img.shape[1]
    xc = np.arange(n_cols, dtype=np.float64) + 0.5
    tgt = nodes + disp
    src = np.interp(xc, tgt, nodes)
    lo = xc < tgt[0]
    hi = xc > tgt[-1]
    src[lo] = xc[lo] - disp[0]
    src[hi] = xc[hi] - disp[-1]
    idx = src - 0.5
    i0 = np.clip(np.floor(idx).astype(int), 0, n_cols - 2)
    f = np.clip(idx - i0, 0.0, 1.0).astype(np.float32)
    out = img[:, i0] * (1.0 - f) + img[:, i0 + 1] * f
    out[:, (idx < -1.0) | (idx > n_cols)] = 0.0
    return out, i0


def objective(img_sub, real_blur, nodes, disp):
    """Squared distance of the blurred renders (in full-resolution pixels) and its gradient with respect to the node shifts."""
    w, i0 = warp_columns(img_sub, nodes, disp)
    cost = 0.0
    g_w = np.zeros_like(w)
    for sigma, r, rb in real_blur:
        res = blur(area_down(w, r), sigma / r) - rb
        cost += float((res * res).sum()) * r * r
        g_w += area_up(2.0 * blur(res, sigma / r), r, w.shape) * (r * r)    # the blur is symmetric: its adjoint is itself
    col_grad = (g_w * (img_sub[:, i0 + 1] - img_sub[:, i0])).sum(0).astype(np.float64)
    n_cols = img_sub.shape[1]
    xc = np.arange(n_cols, dtype=np.float64) + 0.5
    tgt = nodes + disp
    k_n = len(nodes)
    dsrc = np.zeros((k_n, n_cols))
    lo = xc < tgt[0]
    hi = xc > tgt[-1]
    dsrc[0, lo] = -1.0
    dsrc[k_n - 1, hi] = -1.0
    seg = np.clip(np.searchsorted(tgt, xc, side="right") - 1, 0, k_n - 2)
    dt = np.maximum(tgt[seg + 1] - tgt[seg], 1e-9)
    slope = (nodes[seg + 1] - nodes[seg]) / dt
    frac = (xc - tgt[seg]) / dt
    cols = np.arange(n_cols)
    m = ~(lo | hi)
    np.add.at(dsrc, (seg[m], cols[m]), (-slope * (1.0 - frac))[m])
    np.add.at(dsrc, (seg[m] + 1, cols[m]), (-slope * frac)[m])
    return cost, dsrc @ col_grad


def fit_glyph(real_img, sub_img):
    """(nodes, shifts) in px and the fitted / identity squared distance, or None for an empty render."""
    if real_img.sum() < 1.0 or sub_img.sum() < 1.0:
        return None
    nodes = ink_nodes(sub_img, np.linspace(0.02, 0.98, NODES))
    for k in range(1, NODES):                       # a flat stretch of the quantile function (a gap in the ink) still needs a distinct node
        nodes[k] = max(nodes[k], nodes[k - 1] + 0.6)
    real_blur = [(s, work_scale(s), blur(area_down(real_img, work_scale(s)), s / work_scale(s))) for s in SIGMAS]
    c0 = objective(sub_img, real_blur, nodes, np.zeros(NODES))[0]
    gaps = np.diff(nodes)
    lo = np.concatenate([[-40.0], gaps * SLOPE[0]])
    hi = np.concatenate([[40.0], gaps * SLOPE[1]])
    x0 = np.concatenate([[0.0], gaps])              # the variables: the first shift and the gaps between the shifted nodes

    def shifts_of(x):
        return nodes[0] + x[0] + np.concatenate([[0.0], np.cumsum(x[1:])]) - nodes

    def fun(x):
        cost, g = objective(sub_img, real_blur, nodes, shifts_of(x))
        gx = np.zeros_like(x)
        gx[0] = g.sum()
        gx[1:] = np.cumsum(g[::-1])[::-1][1:]
        sl = x[1:] / gaps                           # the warp's slope in each segment
        cost += RHO * c0 * float(np.mean((sl - 1.0) ** 2))
        gx[1:] += RHO * c0 * 2.0 * (sl - 1.0) / gaps / len(gaps)
        return cost, gx

    res = minimize(fun, x0, jac=True, method="L-BFGS-B", bounds=list(zip(lo, hi)), options=dict(maxiter=150, ftol=1e-9, gtol=1e-7))
    return nodes, shifts_of(res.x), c0, float(res.fun)


_FONTS = {}


def _fonts(real_path, index, sub_path):
    key = (real_path, index, sub_path)
    if key not in _FONTS:
        _FONTS[key] = (ImageFont.truetype(real_path, HI, index=index), ImageFont.truetype(sub_path, HI))
    return _FONTS[key]


def fit_one(job):
    """One glyph: (gid, node_fu list, shift_fu list, fitted / identity distance) or None."""
    real_path, index, sub_path, cp, gid = job
    real, sub = _fonts(real_path, index, sub_path)
    ch = chr(cp)
    got = fit_glyph(render(real, ch), render(sub, ch))
    if got is None:
        return None
    nodes, shifts, c0, c1 = got
    if c0 <= 0.0 or c1 / c0 > 1.0 - MIN_GAIN:
        return None
    to_fu = 2048.0 / EM
    return gid, [int(round((n - OX) * to_fu)) for n in nodes], [int(round(s * to_fu)) for s in shifts], c1 / c0


def jobs_for(real_path, index, sub_path):
    sub_tt = TTFont(sub_path)
    real_tt = TTFont(real_path, fontNumber=index)
    sub_cmap, real_cmap = sub_tt.getBestCmap(), real_tt.getBestCmap()
    order = sub_tt.getGlyphOrder()
    return [(real_path, index, sub_path, cp, order.index(sub_cmap[cp])) for cp in CODEPOINTS if cp in sub_cmap and cp in real_cmap]


def rust_rows(rows):
    return "\n".join("        [" + ", ".join(str(v) for v in row) + "]," for row in rows)


def main():
    out = sys.argv[1]
    wanted = sys.argv[2:] or list(FACES)
    parts = [
        "//! GENERATED by `tools/ppt-calibration/gen_outline_fit.py` -- do not edit by hand.",
        "//!",
        "//! Per-glyph horizontal warp of a bundled substitute face onto the real face PowerPoint draws (see the generator for the method).",
        "//! Each table is keyed by the SUBSTITUTE's glyph id; a glyph's `nodes` are positions in 2048ths of an em from its origin, ascending,",
        "//! and `shifts` how far the ink at each node moves, in the same unit.",
        "",
        "use xenon_raster::backend::OutlineFit;",
        "",
    ]
    with concurrent.futures.ProcessPoolExecutor(max_workers=min(10, os.cpu_count() or 1)) as pool:
        for name in wanted:
            real, index, sub = {**FACES, **UNWIRED}[name]
            results = [r for r in pool.map(fit_one, jobs_for(real, index, sub), chunksize=4) if r is not None]
            results.sort(key=lambda r: r[0])
            mean_ratio = sum(r[3] for r in results) / max(len(results), 1)
            parts.append(f"pub static {name}: OutlineFit = OutlineFit {{")
            parts.append("    gids: &[" + ", ".join(str(r[0]) for r in results) + "],")
            parts.append("    nodes: &[")
            parts.append(rust_rows([r[1] for r in results]))
            parts.append("    ],")
            parts.append("    shifts: &[")
            parts.append(rust_rows([r[2] for r in results]))
            parts.append("    ],")
            parts.append("};")
            parts.append("")
            print(name, len(results), "glyphs, mean fitted/identity distance %.3f" % mean_ratio, flush=True)
    with open(out, "w", encoding="ascii", newline="\n") as fh:
        fh.write("\n".join(parts))
    # the repository's own formatting, so the checked-in file is what `rustfmt` leaves
    subprocess.run(["rustfmt", "--edition", "2021", out], check=True)


if __name__ == "__main__":
    main()
