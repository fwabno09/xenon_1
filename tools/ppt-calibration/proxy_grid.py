"""PROXY for the 2-D grid stage of the outline fit: how much of a glyph's blurred distance from the real face is left after the engine's 1-D warps, and after a
2-D displacement grid of a given size on top of them (no corpus run needed).

usage: python -I proxy_grid.py FACE CHARS NXxNY[,NXxNY...] [lambda]        e.g.  python -I proxy_grid.py CALIBRI eaonst 4x6,6x8 0.2

FACE is a `gen_outline_fit.py` face name (FACES, ITALICS or UNWIRED). Each row is one character: the share of the unmoved glyph's distance (the substitute with
the face-level vertical fit alone, summed over the fit's six blur scales) that is left under the engine's x/height warps FITTED FRESH here (not read from the
table), then under each grid. The grid fit is `gen_outline_grid.fit_grid` itself. What the proxy cannot see is hinting; see the README's outline-warp paragraph.
"""
import os
import sys
import time

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_outline_fit as G  # noqa: E402
import gen_outline_grid as GG  # noqa: E402


def prep(face, ch):
    """(real image, the substitute after fresh 1-D warps, the real glyph's blurred targets, the unmoved distance, the distance now) or None."""
    if face in G.FACES:
        real_path, index, sub_path = G.FACES[face]
        correction = (0, 0)
    elif face in G.ITALICS:
        real_path, index, sub_path, correction = G.ITALICS[face]
    else:
        real_path, index, sub_path = G.UNWIRED[face]
        correction = (0, 0)
    real, sub, (m_nodes, m_shifts) = G._fonts(real_path, index, sub_path)
    r_img, s_img = G.uncorrect(G.render(real, ch), correction), G.render(sub, ch)
    if r_img.sum() < 1.0 or s_img.sum() < 1.0:
        return None
    rt, st = np.ascontiguousarray(r_img.T), np.ascontiguousarray(s_img.T)
    zc = G.pull_back(G.centres(st.shape[1]), m_nodes, m_shifts)
    real_t = G.blurred_targets(rt)
    base = G.warp_columns(st, m_nodes, m_shifts)[0]
    c_base = sum(float(((G.blur(G.area_down(base, r), s / r) - rb) ** 2).sum()) * r * r for s, r, rb in real_t)
    if c_base <= 0.0:
        return None
    y_nodes, y_shifts = G.fit_axis(real_t, st, c_base, xc=zc, pins=m_nodes)
    s_y = np.ascontiguousarray(G.warp_columns(st, y_nodes, y_shifts, zc)[0].T)
    real_b = G.blurred_targets(r_img)
    c_y = G.objective(s_y, real_b, np.array([0.0, 1.0]), np.zeros(2))[0]
    x_nodes, x_shifts = G.fit_axis(real_b, s_y, c_y)
    s_x = G.warp_columns(s_y, x_nodes, x_shifts)[0]
    c_now = G.objective(s_y, real_b, x_nodes, x_shifts)[0]
    s0 = np.ascontiguousarray(G.warp_columns(st, m_nodes, m_shifts, zc)[0].T)
    c0 = G.objective(s0, real_b, np.array([0.0, 1.0]), np.zeros(2))[0]
    return r_img, s_x, real_b, c0, c_now


def main():
    face, chars = sys.argv[1], sys.argv[2]
    grids = [tuple(int(v) for v in g.split("x")) for g in sys.argv[3].split(",")]
    GG.GRID_LAMBDA = float(sys.argv[4]) if len(sys.argv) > 4 else GG.GRID_LAMBDA
    print(f"{face}: share of the unmoved glyph's blurred distance left; the 1-D warps, then a 2-D grid (nodes across x rows) at lambda {GG.GRID_LAMBDA}")
    print("char  1-D     " + "  ".join(f"{a}x{b}" for a, b in grids))
    tot, n = np.zeros(1 + len(grids)), 0
    for ch in chars:
        t0 = time.time()
        got = prep(face, ch)
        if got is None:
            continue
        _, s_x, real_b, c0, c_now = got
        row = [c_now / c0]
        for nx, ny in grids:
            GG.GRID_NX, GG.GRID_NY = nx, ny
            row.append(GG.fit_grid(s_x, real_b, c0)[0] / c0)
        tot += np.array(row)
        n += 1
        print(f"{ch!r:5} {row[0]:6.3f}  " + "  ".join(f"{v:6.3f}" for v in row[1:]) + f"   ({time.time() - t0:.0f}s)", flush=True)
    print("mean  " + f"{tot[0] / max(n, 1):6.3f}  " + "  ".join(f"{v / max(n, 1):6.3f}" for v in tot[1:]))


if __name__ == "__main__":
    main()
