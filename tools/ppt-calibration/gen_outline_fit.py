"""Per-glyph warp of a bundled substitute face onto the real face PowerPoint draws: crates/xenon-core/src/outline_fit.rs.

usage: python -I gen_outline_fit.py OUT.rs [FACE ...]      (default: the wired faces, `FACES` and `ITALICS`; the `UNWIRED` ones only by name; needs the real faces in C:\\Windows\\Fonts: analysis only, nothing of them is copied)

The substitutes are metric-compatible (every glyph has the real face's advance) and not outline-identical: Calibri's 'f' reaches 35 font units
further right than Carlito's, Carlito's '@' is 14% narrower (1429 against 1656 units), and inside a glyph a stem, a bowl or a crossbar sits a few
hundredths of an em off. A glyph's ink is moved along each axis separately: x' = x + D(x) and, on the height above the baseline, h' = h + E(h);
D and E are piecewise linear through NODES nodes placed at the SUBSTITUTE's own ink-mass quantiles (2% to 98%) of its column and its row profile
and constant beyond the outer two. The engine applies E first and then its face-level vertical fit (the five landmark heights, `VerticalFit`),
so E is fitted AFTER that fit's unhinted form: the substitute's cap, x, ascender and descender heights are first mapped onto the real face's, the
way the engine does it at a size PowerPoint does not hint, and E is what is left of the vertical difference between the two faces' glyphs.
Both faces are drawn at EM px to the em (rendered at 4x and averaged down), and the shifts are the ones that minimise the squared distance between
the Gaussian-blurred renders of the real glyph and of the warped substitute, summed over the blur radii of 14, 20, 28, 44, 64 and 90 ppem slides
(sigma = 2 slide px, which is what the corpus metric sees; the large sizes keep a title's glyphs honest where the blur no longer hides a wiggle):
L-BFGS-B with the analytic gradient. E is fitted first, D on the result; E can be held at zero shift at the five landmark heights (a penalty of PIN times the starting distance per px squared) so that a glyph's flat
top stays on the row the vertical fit snaps its landmark to below 29.5 ppem; that measured WORSE over the corpus (PIN 10: -43.29 against -51.98 for
Calibri's two tables, and the 60810 deck's small text regressed all the same), so PIN is 0. The slope of each warp is kept between SLOPE[0] and SLOPE[1], and RHO times
the starting distance penalises its mean squared departure from 1 (RHO 0.5 keeps the median glyph's slopes within 0.70..1.32 for a distance 4%
above the unpenalised fit's). A glyph that the two warps improve by less than MIN_GAIN is left out. The table is keyed by the SUBSTITUTE's glyph id;
its units are 2048ths of an em.

A third stage, `gen_outline_grid.py`, adds a small 2-D residual grid per glyph on top of these two (it reads the table back out of the generated file).

History: an affine fit x_real = a * x_substitute + b per glyph by the ink-mass quantiles took -58.04 over the corpus for Calibri alone; the 13-node
x-warp took 35.91 more; the height warp E, and the x-warp refitted on its result, 51.98 more (Calibri -40.57, Times New Roman -9.52, Courier New
-0.54). The proxy that pointed at it (the share of the unmoved glyph's blurred L1 distance that is left, Calibri's 24 most frequent characters):
x-warp alone 0.53..0.64, a face-level height map and the x-warp 0.39..0.41, a per-glyph height warp added another 0.15..0.22.
"""
import hashlib
import json
import os
import subprocess
import sys
import tempfile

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
PIN = 0.0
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
    "ARIAL": (os.path.join(WIN, "arial.ttf"), 0, os.path.join(ASSETS, "liberation-sans", "LiberationSans-Regular.ttf")),
    "ARIAL_BOLD": (os.path.join(WIN, "arialbd.ttf"), 0, os.path.join(ASSETS, "liberation-sans", "LiberationSans-Bold.ttf")),
    # its only weight; the glyph ids are DejaVu Sans Regular's, which the Lucida stand-in (DejaVu at Lucida's advances) shares
    "LUCIDA_SANS_UNICODE": (os.path.join(WIN, "l_10646.ttf"), 0, os.path.join(ASSETS, "dejavu-sans", "DejaVuSans.ttf")),
}
# the italics: an italic run draws from the substitute's italic file, which has its own glyph ids, and the engine moves it by an `ItalicCorrection`
# (shift and shear in thousandths of an em, `xenon_core::fonts::typeface_italic_correction`) AFTER the warp, so the real glyph is fitted with that
# correction taken back out of it: the last element of each entry
ITALICS = {
    "CALIBRI_ITALIC": (os.path.join(WIN, "calibrii.ttf"), 0, os.path.join(ASSETS, "carlito", "Carlito-Italic.ttf"), (-17, 72)),
    "CALIBRI_BOLD_ITALIC": (os.path.join(WIN, "calibriz.ttf"), 0, os.path.join(ASSETS, "carlito", "Carlito-BoldItalic.ttf"), (-18, 72)),
    "TIMES_NEW_ROMAN_ITALIC": (os.path.join(WIN, "timesi.ttf"), 0, os.path.join(ASSETS, "tinos", "Tinos-Italic.ttf"), (5, 0)),
    "TIMES_NEW_ROMAN_BOLD_ITALIC": (os.path.join(WIN, "timesbi.ttf"), 0, os.path.join(ASSETS, "tinos", "Tinos-BoldItalic.ttf"), (11, 0)),
    "COURIER_NEW_ITALIC": (os.path.join(WIN, "couri.ttf"), 0, os.path.join(ASSETS, "cousine", "Cousine-Italic.ttf"), (66, 0)),
    "COURIER_NEW_BOLD_ITALIC": (os.path.join(WIN, "courbi.ttf"), 0, os.path.join(ASSETS, "cousine", "Cousine-BoldItalic.ttf"), (62, 0)),
    "ARIAL_ITALIC": (os.path.join(WIN, "ariali.ttf"), 0, os.path.join(ASSETS, "liberation-sans", "LiberationSans-Italic.ttf"), (24, 0)),
    "ARIAL_BOLD_ITALIC": (os.path.join(WIN, "arialbi.ttf"), 0, os.path.join(ASSETS, "liberation-sans", "LiberationSans-BoldItalic.ttf"), (29, 0)),
}
# Cambria: +0.45 over 9 slides as an AFFINE fit, +0.03 as a warp (eight slides -0.39, the WordArt slide `tdf114848` 2 +0.42): not wired
UNWIRED = {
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
    """Continuous coordinate (pixel edges) of the ink-mass quantiles `qs` of the column profile of `img`."""
    col = img.sum(0)
    cum = np.concatenate([[0.0], np.cumsum(col)])
    return np.interp(qs * cum[-1], cum, np.arange(len(col) + 1, dtype=np.float64))


def centres(n):
    return np.arange(n, dtype=np.float64) + 0.5


def pull_back(xc, nodes, disp):
    """For each output coordinate in `xc`, the source coordinate of the warp that moves nodes[k] to nodes[k] + disp[k] (constant shift beyond them)."""
    tgt = nodes + disp
    src = np.interp(xc, tgt, nodes)
    lo = xc < tgt[0]
    hi = xc > tgt[-1]
    src[lo] = xc[lo] - disp[0]
    src[hi] = xc[hi] - disp[-1]
    return src


def warp_columns(img, nodes, disp, xc=None):
    """`img` resampled along its columns: the output column centred at coordinate xc[j] (default: its own centre) takes its ink from pull_back(xc[j]).
    Also the left source index of every column."""
    n_cols = img.shape[1]
    if xc is None:
        xc = centres(n_cols)
    idx = pull_back(xc, nodes, disp) - 0.5
    i0 = np.clip(np.floor(idx).astype(int), 0, n_cols - 2)
    f = np.clip(idx - i0, 0.0, 1.0).astype(np.float32)
    out = img[:, i0] * (1.0 - f) + img[:, i0 + 1] * f
    out[:, (idx < -1.0) | (idx > n_cols)] = 0.0
    return out, i0


def objective(img_sub, real_blur, nodes, disp, xc=None):
    """Squared distance of the blurred renders (in full-resolution pixels) and its gradient with respect to the node shifts."""
    n_cols = img_sub.shape[1]
    if xc is None:
        xc = centres(n_cols)
    w, i0 = warp_columns(img_sub, nodes, disp, xc)
    cost = 0.0
    g_w = np.zeros_like(w)
    for sigma, r, rb in real_blur:
        res = blur(area_down(w, r), sigma / r) - rb
        cost += float((res * res).sum()) * r * r
        g_w += area_up(2.0 * blur(res, sigma / r), r, w.shape) * (r * r)    # the blur is symmetric: its adjoint is itself
    col_grad = (g_w * (img_sub[:, i0 + 1] - img_sub[:, i0])).sum(0).astype(np.float64)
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


def blurred_targets(img):
    return [(s, work_scale(s), blur(area_down(img, work_scale(s)), s / work_scale(s))) for s in SIGMAS]


def fit_axis(real_blur, sub_img, c_ref, xc=None, pins=()):
    """Node positions and shifts (px) of the warp along the columns of `sub_img` that best matches the real glyph's blurred renders. The warp is held
    near zero shift at the coordinates in `pins` (PIN times the starting distance per px squared)."""
    nodes = ink_nodes(sub_img, np.linspace(0.02, 0.98, NODES))
    for k in range(1, NODES):                       # a flat stretch of the quantile function (a gap in the ink) still needs a distinct node
        nodes[k] = max(nodes[k], nodes[k - 1] + 0.6)
    gaps = np.diff(nodes)
    lo = np.concatenate([[-40.0], gaps * SLOPE[0]])
    hi = np.concatenate([[40.0], gaps * SLOPE[1]])
    x0 = np.concatenate([[0.0], gaps])              # the variables: the first shift and the gaps between the shifted nodes

    def shifts_of(x):
        return nodes[0] + x[0] + np.concatenate([[0.0], np.cumsum(x[1:])]) - nodes

    def pinned(shifts):
        cost, g = 0.0, np.zeros(NODES)
        for r in pins:
            if r <= nodes[0]:
                k, t = 0, 0.0
            elif r >= nodes[-1]:
                k, t = NODES - 2, 1.0
            else:
                k = int(np.searchsorted(nodes, r, side="right") - 1)
                t = (r - nodes[k]) / (nodes[k + 1] - nodes[k])
            at = shifts[k] * (1.0 - t) + shifts[k + 1] * t
            cost += PIN * c_ref * at * at
            g[k] += 2.0 * PIN * c_ref * at * (1.0 - t)
            g[k + 1] += 2.0 * PIN * c_ref * at * t
        return cost, g

    def fun(x):
        shifts = shifts_of(x)
        cost, g = objective(sub_img, real_blur, nodes, shifts, xc)
        pc, pg = pinned(shifts)
        cost, g = cost + pc, g + pg
        gx = np.zeros_like(x)
        gx[0] = g.sum()
        gx[1:] = np.cumsum(g[::-1])[::-1][1:]
        sl = x[1:] / gaps                           # the warp's slope in each segment
        cost += RHO * c_ref * float(np.mean((sl - 1.0) ** 2))
        gx[1:] += RHO * c_ref * 2.0 * (sl - 1.0) / gaps / len(gaps)
        return cost, gx

    res = minimize(fun, x0, jac=True, method="L-BFGS-B", bounds=list(zip(lo, hi)), options=dict(maxiter=150, ftol=1e-9, gtol=1e-7))
    return nodes, shifts_of(res.x)


def uncorrect(img, correction):
    """The real glyph with the engine's italic correction undone: every row moved left by shift + shear * (its height above the baseline), px."""
    shift_milli, shear_milli = correction
    if shift_milli == 0 and shear_milli == 0:
        return img
    out = np.empty_like(img)
    cols = np.arange(img.shape[1], dtype=np.float64)
    for r in range(img.shape[0]):
        dx = shift_milli / 1000.0 * EM + shear_milli / 1000.0 * (OY - (r + 0.5))
        out[r] = np.interp(cols + dx, cols, img[r], left=0.0, right=0.0)
    return out


def landmarks(path, index):
    """Heights, in em, of the five knots of the engine's vertical fit: the descender, the baseline, the x-height, the cap height and the ascender
    (the bottom of 'p', the tops of 'x', 'H' and 'l'; `xenon_raster::glyph::face_zones` measures the substitute's the same way)."""
    tt = TTFont(path, fontNumber=index)
    cmap, glyf, upem = tt.getBestCmap(), tt["glyf"], tt["head"].unitsPerEm
    top = lambda ch: glyf[cmap[ord(ch)]].yMax / upem
    return [glyf[cmap[ord("p")]].yMin / upem, 0.0, top("x"), top("H"), top("l")]


def face_map(real, index, sub):
    """The engine's unhinted vertical fit as a warp along the ROWS of a glyph image: (nodes, shifts) in px, rows ascending downward."""
    src, dst = landmarks(sub, 0), landmarks(real, index)
    assert all(b > a for a, b in zip(src, src[1:])), f"{sub}: landmark heights not ascending {src}"
    nodes = np.array([OY - h * EM for h in src[::-1]])
    shifts = np.array([(s - d) * EM for s, d in zip(src[::-1], dst[::-1])])
    return nodes, shifts


_FONTS = {}


def _fonts(real_path, index, sub_path):
    key = (real_path, index, sub_path)
    if key not in _FONTS:
        _FONTS[key] = (ImageFont.truetype(real_path, HI, index=index), ImageFont.truetype(sub_path, HI), face_map(real_path, index, sub_path))
    return _FONTS[key]


def fit_one(job):
    """One glyph: (gid, x nodes, x shifts, y nodes, y shifts in 2048ths of an em, fitted / base distance) or None."""
    real_path, index, sub_path, cp, gid, correction = job
    real, sub, (m_nodes, m_shifts) = _fonts(real_path, index, sub_path)
    ch = chr(cp)
    r_img, s_img = uncorrect(render(real, ch), correction), render(sub, ch)
    if r_img.sum() < 1.0 or s_img.sum() < 1.0:
        return None
    # rows play the columns' part in the vertical fit: work on the transposed images
    rt, st = np.ascontiguousarray(r_img.T), np.ascontiguousarray(s_img.T)
    zc = pull_back(centres(st.shape[1]), m_nodes, m_shifts)        # where the engine's vertical fit looks for each output row
    real_t = blurred_targets(rt)
    base = warp_columns(st, m_nodes, m_shifts)[0]                  # the substitute after the face-level fit alone: what the engine draws without a table
    c_base = sum(float(((blur(area_down(base, r), s / r) - rb) ** 2).sum()) * r * r for s, r, rb in real_t)
    if c_base <= 0.0:
        return None
    y_nodes, y_shifts = fit_axis(real_t, st, c_base, xc=zc, pins=m_nodes)   # the landmark heights stay where the vertical fit (hinted or not) puts them
    s_y = warp_columns(st, y_nodes, y_shifts, zc)[0]               # E first, then the face-level fit
    s_y = np.ascontiguousarray(s_y.T)
    real_b = blurred_targets(r_img)
    c_y = objective(s_y, real_b, np.array([0.0, 1.0]), np.zeros(2))[0]
    x_nodes, x_shifts = fit_axis(real_b, s_y, c_y)
    c_end = objective(s_y, real_b, x_nodes, x_shifts)[0]
    if c_end / c_base > 1.0 - MIN_GAIN:
        return None
    to_fu = 2048.0 / EM
    # the height of a row r is (OY - r) / EM and a shift of d rows down is -d / EM in height; ascending heights run the other way down the rows
    yn = [int(round((OY - n) * to_fu)) for n in y_nodes[::-1]]
    ys = [int(round(-s * to_fu)) for s in y_shifts[::-1]]
    xn = [int(round((n - OX) * to_fu)) for n in x_nodes]
    xs = [int(round(s * to_fu)) for s in x_shifts]
    return gid, xn, xs, yn, ys, c_end / c_base


def jobs_for(real_path, index, sub_path, correction=(0, 0)):
    sub_tt = TTFont(sub_path)
    real_tt = TTFont(real_path, fontNumber=index)
    sub_cmap, real_cmap = sub_tt.getBestCmap(), real_tt.getBestCmap()
    order = sub_tt.getGlyphOrder()
    return [(real_path, index, sub_path, cp, order.index(sub_cmap[cp]), correction) for cp in CODEPOINTS if cp in sub_cmap and cp in real_cmap]


def cache_dir(face):
    """Results are kept per glyph as they come (jsonl), under a tag of the fit's own constants: a run that is interrupted, or loses a worker, is
    resumed by running it again, and a changed constant starts afresh."""
    tag = hashlib.sha1(repr((NODES, SLOPE, RHO, PIN, MIN_GAIN, EM, HI, PPEMS, W, H, OX, OY)).encode()).hexdigest()[:10]
    path = os.path.join(os.environ.get("XENON_FIT_CACHE", tempfile.gettempdir()), "xenon_outline_fit", tag, face)
    os.makedirs(path, exist_ok=True)
    return path


def read_cache(path):
    done = {}
    for name in sorted(os.listdir(path)):
        if name.endswith(".jsonl"):
            with open(os.path.join(path, name), encoding="ascii") as fh:
                for line in fh:
                    try:
                        i, r = json.loads(line)
                    except ValueError:                      # the line a killed worker was writing
                        continue
                    done[i] = r
    return done


def worker(face, k, n):
    """One worker process: the glyphs k, k + n, k + 2n, ... of `face` not yet in the cache, appended to its own file as each is fitted."""
    real, index, sub, *corr = {**FACES, **UNWIRED, **ITALICS}[face]
    jobs = jobs_for(real, index, sub, corr[0] if corr else (0, 0))
    path = cache_dir(face)
    done = read_cache(path)
    with open(os.path.join(path, f"w{k}_{os.getpid()}.jsonl"), "a", encoding="ascii") as fh:
        for i in range(k, len(jobs), n):
            if i not in done:
                fh.write(json.dumps([i, fit_one(jobs[i])]) + chr(10))
                fh.flush()


def run_jobs(face, jobs, workers):
    """fit_one over `jobs` on `workers` separate processes (plain subprocesses: a pool of the multiprocessing kind loses its workers on a busy Windows
    machine with `The handle is invalid`); a worker that dies costs a retry of what it had not written, not the run."""
    path = cache_dir(face)
    for attempt in range(6):
        if len(read_cache(path)) >= len(jobs):
            break
        procs = [subprocess.Popen([sys.executable, "-I", os.path.abspath(__file__), "--worker", face, str(k), str(workers)], stdin=subprocess.DEVNULL)
                 for k in range(workers)]
        for p in procs:
            p.wait()
        left = len(jobs) - len(read_cache(path))
        if left:
            print(f"  {left} jobs left after attempt {attempt + 1}, retrying", flush=True)
    done = read_cache(path)
    rows, seen = [], set()
    for i in sorted(done):                          # two codepoints can share a glyph (a hyphen and a soft hyphen): the first one's row is the glyph's
        r = done[i]
        if r is not None and r[0] not in seen:
            seen.add(r[0])
            rows.append(r)
    return rows


def rust_rows(rows):
    return "\n".join("        [" + ", ".join(str(v) for v in row) + "]," for row in rows)


def main():
    out = sys.argv[1]
    wanted = sys.argv[2:] or [*FACES, *ITALICS]
    parts = [
        "//! GENERATED by `tools/ppt-calibration/gen_outline_fit.py` -- do not edit by hand.",
        "//!",
        "//! Per-glyph warp of a bundled substitute face onto the real face PowerPoint draws (see the generator for the method).",
        "//! Each table is keyed by the SUBSTITUTE's glyph id; a glyph's `nodes` are x positions in 2048ths of an em from its origin, ascending,",
        "//! and `shifts` how far the ink at each node moves; `y_nodes` are heights above the baseline, ascending, and `y_shifts` how far the ink",
        "//! at each moves up, in the same unit. `grid_box`, `grid_dx` and `grid_dy` are the 2-D residual grid `gen_outline_grid.py` adds on top",
        "//! (empty here: run that script over this file).",
        "",
        "use xenon_raster::backend::OutlineFit;",
        "",
    ]
    for name in wanted:
        real, index, sub, *corr = {**FACES, **UNWIRED, **ITALICS}[name]
        results = run_jobs(name, jobs_for(real, index, sub, corr[0] if corr else (0, 0)), min(8, os.cpu_count() or 1))
        results.sort(key=lambda r: r[0])
        mean_ratio = sum(r[5] for r in results) / max(len(results), 1)
        parts.append("#[rustfmt::skip]")
        parts.append(f"pub static {name}: OutlineFit = OutlineFit {{")
        parts.append("    gids: &[" + ", ".join(str(r[0]) for r in results) + "],")
        for field, k in (("nodes", 1), ("shifts", 2), ("y_nodes", 3), ("y_shifts", 4)):
            parts.append(f"    {field}: &[")
            parts.append(rust_rows([r[k] for r in results]))
            parts.append("    ],")
        parts.extend(["    grid_box: &[],", "    grid_dx: &[],", "    grid_dy: &[],"])
        parts.append("};")
        parts.append("")
        print(name, len(results), "glyphs, mean fitted/base distance %.3f" % mean_ratio, flush=True)
    with open(out, "w", encoding="ascii", newline="\n") as fh:
        fh.write("\n".join(parts))
    # the repository's own formatting, so the checked-in file is what `rustfmt` leaves
    subprocess.run(["rustfmt", "--edition", "2021", out], check=True)


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "--worker":
        worker(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]))
    else:
        main()
