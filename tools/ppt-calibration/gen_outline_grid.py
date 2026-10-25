"""The 2-D residual grid of a bundled substitute's glyphs: the `grid_box`, `grid_dx`, `grid_dy` rows of crates/xenon-core/src/outline_fit.rs.

usage: python -I gen_outline_grid.py OUTLINE_FIT.rs [FACE ...]      (default: CALIBRI CALIBRI_BOLD; rewrites the file in place; needs the real faces in C:\\Windows\\Fonts: analysis only)

`gen_outline_fit.py` moves each glyph along x and along the height separately (13-node piecewise-linear warps), which a blurred-render proxy says removes
about nine tenths of the substitute's distance from the real glyph; what is left is mostly what separable warps cannot do (a crossbar that sits higher on
the left than on the right, a bowl that leans). This second stage reads each glyph's two warps back out of the table the engine actually applies, redraws
the substitute through them, and fits a small 2-D displacement grid (GRID_NX x GRID_NY nodes spread evenly over the warped glyph's ink box, bilinear
between them, the nearest border node's outside) that takes the remaining blurred distance down further: L-BFGS-B with the analytic gradient on the same
six blur scales as the 1-D stage, a second-difference penalty on the grid (GRID_LAMBDA) and a bound on each node's shift (GRID_BOUND px at EM 100). The
fit is a PULL-BACK (output pixel p takes its ink from p + d(p)); the engine moves points forward, so each node's shift is converted to the forward
displacement u with u = -d(q + u) at the node q (a few fixed-point steps; the fields are smooth and small). A glyph that the grid improves by less than
GRID_MIN_GAIN is left without one. The grid is applied LAST in the engine, to a point already moved by the x warp and the vertical fit.

Units of the rows: 2048ths of an em; `grid_box` = [x0, x1, h0, h1] (x from the origin, h above the baseline); `grid_dx` / `grid_dy` = the x and the height
shift (up positive) of each node, row-major from the LOWEST row up. Results are cached per glyph under %TEMP%/xenon_outline_fit/grid (resumable).
"""
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile

import numpy as np
import scipy.sparse as sp
from scipy.ndimage import map_coordinates
from scipy.optimize import minimize

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_outline_fit as G  # noqa: E402

GRID_NX, GRID_NY = int(os.environ.get("XENON_GRID_NX", 8)), int(os.environ.get("XENON_GRID_NY", 10))   # must match xenon_raster::backend::OUTLINE_GRID_NX / _NY
GRID_LAMBDA = float(os.environ.get("XENON_GRID_LAMBDA", 0.1))
GRID_BOUND = 4.0         # px at EM 100
GRID_MIN_GAIN = 0.05
GRID_ITERS = 80
TO_FU = 2048.0 / G.EM
FIELDS = ("nodes", "shifts", "y_nodes", "y_shifts")


# ---- reading the table the engine applies ------------------------------------------------------------------------------------------------------
def parse_tables(text):
    """{name: {"gids": [...], "nodes": [[...]], ...}} for every `pub static NAME: OutlineFit` of the generated file."""
    tables = {}
    for m in re.finditer(r"#\[rustfmt::skip\]\s*pub static (\w+): OutlineFit = OutlineFit \{(.*?)\n\};", text, re.S):
        name, body = m.group(1), m.group(2)
        gids = [int(v) for v in re.search(r"gids: &\[(.*?)\],", body, re.S).group(1).replace("\n", " ").split(",") if v.strip()]
        t = {"gids": gids}
        for f in (*FIELDS, "grid_box", "grid_dx", "grid_dy"):
            mm = re.search(rf"\n    {f}: &\[(.*?)\n    \],", body, re.S)
            rows = []
            if mm:
                rows = [[int(v) for v in re.findall(r"-?\d+", r)] for r in re.findall(r"\[([^\[\]]*)\]", mm.group(1))]
            t[f] = rows
        tables[name] = t
    return tables


# ---- the fit -------------------------------------------------------------------------------------------------------------------------------------
def ink_box(img, thresh=0.02, pad=3):
    ys, xs = np.where(img > thresh)
    if len(xs) == 0:
        return 0, img.shape[1] - 1, 0, img.shape[0] - 1
    return max(0, xs.min() - pad), min(img.shape[1] - 1, xs.max() + pad), max(0, ys.min() - pad), min(img.shape[0] - 1, ys.max() + pad)


def hat_weights(shape, box, nx, ny):
    """Per-axis bilinear node indices and fractions for the image's columns and rows."""
    h, w = shape
    x0, x1, y0, y1 = box
    xs = np.clip((np.arange(w) - x0) / max(1.0, x1 - x0), 0.0, 1.0) * (nx - 1)
    ys = np.clip((np.arange(h) - y0) / max(1.0, y1 - y0), 0.0, 1.0) * (ny - 1)
    xi = np.minimum(np.floor(xs).astype(int), nx - 2)
    yi = np.minimum(np.floor(ys).astype(int), ny - 2)
    return xi, xs - xi, yi, ys - yi


def hat_matrix(shape, box, nx, ny):
    h, w = shape
    xi, fx, yi, fy = hat_weights(shape, box, nx, ny)
    jj, ii = np.meshgrid(np.arange(h), np.arange(w), indexing="ij")
    fxx, fyy = fx[ii], fy[jj]
    base = yi[jj] * nx + xi[ii]
    pix = (jj * w + ii).ravel()
    rows, cols, vals = [], [], []
    for dy, dx, wgt in ((0, 0, (1 - fxx) * (1 - fyy)), (0, 1, fxx * (1 - fyy)), (1, 0, (1 - fxx) * fyy), (1, 1, fxx * fyy)):
        rows.append(pix)
        cols.append((base + dy * nx + dx).ravel())
        vals.append(wgt.ravel())
    return sp.csr_matrix((np.concatenate(vals), (np.concatenate(rows), np.concatenate(cols))), shape=(h * w, nx * ny))


def second_diff(nx, ny):
    idx = np.arange(nx * ny).reshape(ny, nx)
    r, c, v, k = [], [], [], 0
    for j in range(ny):
        for i in range(1, nx - 1):
            for col, val in ((idx[j, i - 1], 1.0), (idx[j, i], -2.0), (idx[j, i + 1], 1.0)):
                r.append(k), c.append(col), v.append(val)
            k += 1
    for j in range(1, ny - 1):
        for i in range(nx):
            for col, val in ((idx[j - 1, i], 1.0), (idx[j, i], -2.0), (idx[j + 1, i], 1.0)):
                r.append(k), c.append(col), v.append(val)
            k += 1
    return sp.csr_matrix((v, (r, c)), shape=(k, nx * ny))


def warp_cost(src, real_b, dx, dy):
    """Blurred distance of `src` pulled back through the displacement (dx, dy), and its gradient with respect to the two dense fields."""
    h, w = src.shape
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float64)
    coords = np.array([yy + dy, xx + dx])
    warped = map_coordinates(src, coords, order=1, mode="constant", cval=0.0).astype(np.float32)
    cost, g_w = 0.0, np.zeros_like(warped)
    for sigma, r, rb in real_b:
        res = G.blur(G.area_down(warped, r), sigma / r) - rb
        cost += float((res * res).sum()) * r * r
        g_w += G.area_up(2.0 * G.blur(res, sigma / r), r, warped.shape) * (r * r)
    gy_img, gx_img = np.gradient(src.astype(np.float64))
    sgy = map_coordinates(gy_img, coords, order=1, mode="constant", cval=0.0)
    sgx = map_coordinates(gx_img, coords, order=1, mode="constant", cval=0.0)
    return cost, g_w * sgx, g_w * sgy


def fit_grid(src, real_b, c_ref):
    h, w = src.shape
    box = ink_box(src)
    B = hat_matrix(src.shape, box, GRID_NX, GRID_NY)
    D = second_diff(GRID_NX, GRID_NY)
    n = GRID_NX * GRID_NY
    pen_w = GRID_LAMBDA * c_ref / 25.0

    def fun(v):
        px, py = v[:n], v[n:]
        cost, gdx, gdy = warp_cost(src, real_b, (B @ px).reshape(h, w), (B @ py).reshape(h, w))
        rx, ry = D @ px, D @ py
        cost += pen_w * (float(rx @ rx) + float(ry @ ry))
        return cost, np.concatenate([B.T @ gdx.ravel() + pen_w * 2.0 * (D.T @ rx), B.T @ gdy.ravel() + pen_w * 2.0 * (D.T @ ry)])

    res = minimize(fun, np.zeros(2 * n), jac=True, method="L-BFGS-B", bounds=[(-GRID_BOUND, GRID_BOUND)] * (2 * n), options=dict(maxiter=GRID_ITERS, ftol=1e-10, gtol=1e-9))
    px, py = res.x[:n], res.x[n:]
    cost = warp_cost(src, real_b, (B @ px).reshape(h, w), (B @ py).reshape(h, w))[0]
    return cost, px.reshape(GRID_NY, GRID_NX), py.reshape(GRID_NY, GRID_NX), box


def pull_back_at(px, py, box, qx, qy):
    """The pull-back displacement of the node grids (px, py) at the points (qx, qy) (arrays of the same shape)."""
    x0, x1, y0, y1 = box
    u = np.clip((qx - x0) / max(1.0, x1 - x0), 0.0, 1.0) * (GRID_NX - 1)
    v = np.clip((qy - y0) / max(1.0, y1 - y0), 0.0, 1.0) * (GRID_NY - 1)
    i = np.minimum(np.floor(u).astype(int), GRID_NX - 2)
    j = np.minimum(np.floor(v).astype(int), GRID_NY - 2)
    fx, fy = u - i, v - j

    def blend(g):
        return g[j, i] * (1 - fx) * (1 - fy) + g[j, i + 1] * fx * (1 - fy) + g[j + 1, i] * (1 - fx) * fy + g[j + 1, i + 1] * fx * fy

    return blend(px), blend(py)


def to_forward(px, py, box):
    """The forward displacement (u, v) at the node lattice itself: the move a point AT each node makes (u = -d(q + u), a few fixed-point steps)."""
    x0, x1, y0, y1 = box
    gx = x0 + (x1 - x0) * np.arange(GRID_NX) / (GRID_NX - 1)
    gy = y0 + (y1 - y0) * np.arange(GRID_NY) / (GRID_NY - 1)
    qx, qy = np.meshgrid(gx, gy)
    ux, uy = np.zeros_like(qx), np.zeros_like(qy)
    for _ in range(6):
        dx, dy = pull_back_at(px, py, box, qx + ux, qy + uy)
        ux, uy = -dx, -dy
    return ux, uy


def rebuild(job, gid_row):
    """(real image, the substitute after the table's own warps, its blurred real targets, the base distance) for one glyph, the way the engine draws it."""
    real_path, index, sub_path, cp, gid, correction = job
    real, sub, (m_nodes, m_shifts) = G._fonts(real_path, index, sub_path)
    ch = chr(cp)
    r_img, s_img = G.uncorrect(G.render(real, ch), correction), G.render(sub, ch)
    xn, xs, yn, ys = gid_row
    st = np.ascontiguousarray(s_img.T)
    zc = G.pull_back(G.centres(st.shape[1]), m_nodes, m_shifts)
    y_nodes = (G.OY - np.array(yn, np.float64) / TO_FU)[::-1]
    y_shifts = (-np.array(ys, np.float64) / TO_FU)[::-1]
    s_y = np.ascontiguousarray(G.warp_columns(st, y_nodes, y_shifts, zc)[0].T)
    s_x = G.warp_columns(s_y, G.OX + np.array(xn, np.float64) / TO_FU, np.array(xs, np.float64) / TO_FU)[0]
    real_b = G.blurred_targets(r_img)
    s0 = np.ascontiguousarray(G.warp_columns(st, m_nodes, m_shifts, zc)[0].T)
    c0 = G.objective(s0, real_b, np.array([0.0, 1.0]), np.zeros(2))[0]
    return s_x, real_b, c0


def grid_one(job, gid_row):
    """[box (4), dx (nodes), dy (nodes), fitted / base distance] in 2048ths of an em, or None."""
    s_x, real_b, c0 = rebuild(job, gid_row)
    if c0 <= 0.0:
        return None
    c_now = warp_cost(s_x, real_b, np.zeros(s_x.shape), np.zeros(s_x.shape))[0]
    c_grid, px, py, box = fit_grid(s_x, real_b, c0)
    if c_now <= 0.0 or c_grid > (1.0 - GRID_MIN_GAIN) * c_now:
        return None
    ux, uy = to_forward(px, py, box)
    x0, x1, y0, y1 = box
    # pixel index i is the pixel whose centre is at i + 0.5 (image edge coordinates, which is what OX and OY are)
    box_fu = [round((x0 + 0.5 - G.OX) * TO_FU), round((x1 + 0.5 - G.OX) * TO_FU), round((G.OY - (y1 + 0.5)) * TO_FU), round((G.OY - (y0 + 0.5)) * TO_FU)]
    # rows are stored from the LOWEST up: the image's last row first; a shift down the image is a negative height shift
    dx_fu = np.clip(np.rint(ux[::-1] * TO_FU), -127, 127).astype(int).ravel().tolist()
    dy_fu = np.clip(np.rint(-uy[::-1] * TO_FU), -127, 127).astype(int).ravel().tolist()
    if box_fu[1] <= box_fu[0] or box_fu[3] <= box_fu[2]:
        return None
    return [box_fu, dx_fu, dy_fu, c_grid / c0]


# ---- running it over a face's glyphs, resumable and parallel -------------------------------------------------------------------------------------
def cache_path(face, table_hash):
    tag = hashlib.sha1(repr((GRID_NX, GRID_NY, GRID_LAMBDA, GRID_BOUND, GRID_MIN_GAIN, GRID_ITERS, G.NODES, G.EM, G.HI, G.PPEMS, G.W, G.H, G.OX, G.OY, table_hash)).encode()).hexdigest()[:10]
    path = os.path.join(os.environ.get("XENON_FIT_CACHE", tempfile.gettempdir()), "xenon_outline_fit", "grid", tag, face)
    os.makedirs(path, exist_ok=True)
    return path


def face_jobs(face, table):
    """[(glyph row index k in the table, job)] for every glyph of the face's table that has a codepoint to draw it from."""
    real, index, sub, *corr = {**G.FACES, **G.UNWIRED, **G.ITALICS}[face]
    by_gid = {}
    for job in G.jobs_for(real, index, sub, corr[0] if corr else (0, 0)):
        by_gid.setdefault(job[4], job)
    return [(k, by_gid[g]) for k, g in enumerate(table["gids"]) if g in by_gid]


def table_hash(table):
    return hashlib.sha1(json.dumps([table["gids"]] + [table[f] for f in FIELDS]).encode()).hexdigest()[:12]


def worker(path_in, face, k, n):
    tables = parse_tables(open(path_in, encoding="ascii").read())
    table = tables[face]
    jobs = face_jobs(face, table)
    path = cache_path(face, table_hash(table))
    done = G.read_cache(path)
    with open(os.path.join(path, f"w{k}_{os.getpid()}.jsonl"), "a", encoding="ascii") as fh:
        for i in range(k, len(jobs), n):
            if i in done:
                continue
            row_k, job = jobs[i]
            row = (table["nodes"][row_k], table["shifts"][row_k], table["y_nodes"][row_k], table["y_shifts"][row_k])
            fh.write(json.dumps([i, grid_one(job, row)]) + chr(10))
            fh.flush()


def run_face(path_in, face, table, workers):
    jobs = face_jobs(face, table)
    path = cache_path(face, table_hash(table))
    for attempt in range(6):
        if len(G.read_cache(path)) >= len(jobs):
            break
        procs = [subprocess.Popen([sys.executable, "-I", os.path.abspath(__file__), "--worker", path_in, face, str(k), str(workers)], stdin=subprocess.DEVNULL) for k in range(workers)]
        for p in procs:
            p.wait()
        left = len(jobs) - len(G.read_cache(path))
        if left:
            print(f"  {left} jobs left after attempt {attempt + 1}, retrying", flush=True)
    done = G.read_cache(path)
    return {jobs[i][0]: r for i, r in done.items() if r is not None}


# ---- writing --------------------------------------------------------------------------------------------------------------------------------------
def rust_rows(rows):
    return "\n".join("        [" + ", ".join(str(v) for v in row) + "]," for row in rows)


def emit(name, t, grids):
    n = GRID_NX * GRID_NY
    parts = ["#[rustfmt::skip]", f"pub static {name}: OutlineFit = OutlineFit {{", "    gids: &[" + ", ".join(str(g) for g in t["gids"]) + "],"]
    for f in FIELDS:
        parts += [f"    {f}: &[", rust_rows(t[f]), "    ],"]
    if grids is None:
        parts += ["    grid_box: &[],", "    grid_dx: &[],", "    grid_dy: &[],"]
    else:
        boxes = [grids[k][0] if k in grids else [0, 0, 0, 0] for k in range(len(t["gids"]))]
        dxs = [grids[k][1] if k in grids else [0] * n for k in range(len(t["gids"]))]
        dys = [grids[k][2] if k in grids else [0] * n for k in range(len(t["gids"]))]
        parts += ["    grid_box: &[", rust_rows(boxes), "    ],", "    grid_dx: &[", rust_rows(dxs), "    ],", "    grid_dy: &[", rust_rows(dys), "    ],"]
    parts += ["};", ""]
    return "\n".join(parts)


def main():
    path_in = os.path.abspath(sys.argv[1])
    wanted = sys.argv[2:] or ["CALIBRI", "CALIBRI_BOLD"]
    text = open(path_in, encoding="ascii").read()
    tables = parse_tables(text)
    head = text[: text.index("#[rustfmt::skip]")]
    if "grid_box" not in head:
        head = head.replace(
            "//! at each moves up, in the same unit.\n",
            "//! at each moves up, in the same unit. `grid_box`, `grid_dx` and `grid_dy` are the 2-D residual grid `gen_outline_grid.py` adds on top: a box\n"
            "//! `[x0, x1, h0, h1]` and the x and the height shift at each node of the lattice over it, row-major from the lowest row up (see\n"
            "//! `xenon_raster::backend::OutlineFit`); a glyph with an empty box has none.\n",
        )
    out = [head.rstrip("\n"), ""]
    for name, t in tables.items():
        grids = None
        if name in wanted:
            rows = run_face(path_in, name, t, int(os.environ.get("XENON_GRID_WORKERS", min(8, os.cpu_count() or 1))))
            grids = {k: (r[0], r[1], r[2]) for k, r in rows.items()}
            ratios = [r[3] for r in rows.values()]
            print(name, len(t["gids"]), "glyphs,", len(rows), "with a grid, mean fitted/base distance of those %.3f" % (sum(ratios) / max(1, len(ratios))), flush=True)
        elif t["grid_box"]:
            grids = {k: (t["grid_box"][k], t["grid_dx"][k], t["grid_dy"][k]) for k in range(len(t["grid_box"])) if t["grid_box"][k][1] > t["grid_box"][k][0]}
        out.append(emit(name, t, grids))
    with open(path_in, "w", encoding="ascii", newline="\n") as fh:
        fh.write("\n".join(out))
    subprocess.run(["rustfmt", "--edition", "2021", path_in], check=True)


if __name__ == "__main__":
    if len(sys.argv) == 6 and sys.argv[1] == "--worker":
        worker(sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5]))
    else:
        main()
