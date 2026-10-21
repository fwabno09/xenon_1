"""Fit a Gaussian-blurred step edge to the shadow profile of every rectangle of gen_shadow_decks.py's first slide: beyond the shape's right
and bottom edge the export's darkness is `alpha * (1 - Phi((x + 0.5 - e) / sigma))`; prints the fitted alpha, the edge's offset from the
shape's own edge and sigma next to the blur radius the deck wrote. PowerPoint's sigma is blurRad / 3 (fits to 0.002 at 4, 8, 16, 24 px and at the
fractional radii of the XENON_SHADOW_RADII deck); a shape with an OUTLINE casts the shadow of fill plus line.

usage: python -I report_shadow_edges.py EXPORT_PNG [radii-mode]
  EXPORT_PNG  slide1.png of the exported gen_shadow_decks.py deck; give any second argument when the deck was made with XENON_SHADOW_RADII
"""
import os
import sys

import numpy as np
from PIL import Image
from scipy.optimize import least_squares
from scipy.special import erf

png = sys.argv[1]
radii_mode = len(sys.argv) > 2
if radii_mode:
    RADII = [int(v) for v in os.environ.get("XENON_SHADOW_RADII", "40000,45720,50800,57150,61925,69850,82550,95250").split(",")][:8]
    SETTINGS = [(r, 0, 5400000, 100) for r in RADII]
else:
    SETTINGS = [(0, 38100, 2700000, 100), (38100, 38100, 2700000, 100), (76200, 38100, 2700000, 100), (152400, 38100, 2700000, 100),
                (76200, 76200, 5400000, 100), (76200, 76200, 0, 100), (76200, 38100, 2700000, 50), (228600, 114300, 2700000, 60)]
EMU = 9525
g = np.asarray(Image.open(png).convert("RGB"), dtype=float)


def phi(z):
    return 0.5 * (1 + erf(z / np.sqrt(2)))


for j, (blur, dist, direction, alpha) in enumerate(SETTINGS):
    col, row = j % 4, j // 4
    x = (300000 + col * 2200000) / EMU
    y = (500000 + row * 1900000) / EMU
    w, h = 1400000 / EMU, 900000 / EMU
    xr, yb = x + w, y + h
    ang = np.deg2rad(direction / 60000.0)
    dx, dy = dist / EMU * np.cos(ang), dist / EMU * np.sin(ang)
    xs = np.arange(int(round(xr)), int(round(xr)) + 45)
    ys = np.arange(int(round(yb)), int(round(yb)) + 45)
    prof_x = g[int(round(y + h / 2)), xs, 1] / 255.0
    prof_y = g[ys, int(round(x + w / 2)), 1] / 255.0

    def fit(coords, prof, edge0):
        f = lambda p: (1 - p[0] * (1 - phi((coords + 0.5 - p[1]) / max(p[2], 0.05)))) - prof
        r = least_squares(f, [alpha / 100, edge0, max(blur / EMU / 3, 0.5)])
        return r.x, float(np.abs(r.fun).max())

    px, ex = fit(xs.astype(float), prof_x, xr + dx)
    py, ey = fit(ys.astype(float), prof_y, yb + dy)
    print(f"box {j}: blurRad {blur / EMU:6.3f}px dist {dist / EMU:5.2f}px dir {direction / 60000:3.0f} alpha {alpha:3d}% | "
          f"right: alpha {px[0]:.3f} edge+{px[1] - xr:6.2f} sigma {px[2]:5.2f} (x3 = {3 * px[2]:6.2f}) err {ex:.3f} | "
          f"bottom: alpha {py[0]:.3f} edge+{py[1] - yb:6.2f} sigma {py[2]:5.2f} err {ey:.3f}")
