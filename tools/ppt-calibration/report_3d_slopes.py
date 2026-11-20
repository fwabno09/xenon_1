"""Read each bevel preset's SLOPE by distance from the edge off the lit cross-sections of `gen_3d_decks.py`'s `profile3d.pptx` (bevels 100 px wide and
10 px, then 30 px, high: shallow enough that every part of the profile is a readable tilt), by inverting the measured hemisphere of the same rig,
material and base colour: at each pixel of the four edges' cross-sections, the tilt whose shade matches all four best.

This is the photometric half of the profile measurement, good to about a quarter of the slope (a straight chamfer of slope 1 reads 0.96). It is used
only where `report_3d_side.py`'s exact outline cannot see: where a profile comes back DOWN behind its own rim (relaxedInset, softRound, slope, hardEdge).

usage: python -X utf8 -I report_3d_slopes.py EXPORT_DIR profile3d_cases.json MATCAP.npz [--json OUT.json]
       (EXPORT_DIR holds slide1..N.png of profile3d.pptx; MATCAP.npz is `report_3d_matcap.py --npz`, which must hold `mc_threePt_default_808080`)

`--json` stores `{preset: {slope_h10: [100 values], slope_h30: [...]}}`, the slope in profile units (`dz/dt`, `z` in units of the bevel's height and `t`
the distance from the edge in units of its width), for `fit_3d_model.py`.
"""
import json
import math
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES, NPZ = sys.argv[1], json.load(open(sys.argv[2])), sys.argv[3]
OUT = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
mc = np.load(NPZ)["mc_threePt_default_808080"].astype(float)[:, :, 0]
GRID = mc.shape[0]
H = GRID // 2


def shade(nx, ny):
    fx, fy = H + nx * H, H + ny * H
    x0, y0 = min(max(int(math.floor(fx)), 0), GRID - 2), min(max(int(math.floor(fy)), 0), GRID - 2)
    tx, ty = fx - x0, fy - y0
    return (mc[y0, x0] * (1 - tx) + mc[y0, x0 + 1] * tx) * (1 - ty) + (mc[y0 + 1, x0] * (1 - tx) + mc[y0 + 1, x0 + 1] * tx) * ty


ALPHAS = np.radians(np.arange(-66.0, 66.01, 0.25))        # the hemisphere is trustworthy inside 68 degrees
TABLE = {
    "left": np.array([shade(-math.sin(a), 0) for a in ALPHAS]),
    "right": np.array([shade(math.sin(a), 0) for a in ALPHAS]),
    "top": np.array([shade(0, -math.sin(a)) for a in ALPHAS]),
    "bottom": np.array([shade(0, math.sin(a)) for a in ALPHAS]),
}
_slides = {}


def slide(n):
    if n not in _slides:
        _slides[n] = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{n}.png")).convert("RGB")).astype(float)[:, :, 0]
    return _slides[n]


def sections(c, n):
    x, y, w, h = c["box"]
    img = slide(c["slide"])
    xs = slice(x + w // 2 - 20, x + w // 2 + 20)      # the top and bottom bevels meet the side ones 100 px in: stay in the middle
    ys = slice(y + h // 2 - 20, y + h // 2 + 20)
    return {
        "left": np.array([img[ys, x + k].mean() for k in range(n)]),
        "right": np.array([img[ys, x + w - 1 - k].mean() for k in range(n)]),
        "top": np.array([img[y + k, xs].mean() for k in range(n)]),
        "bottom": np.array([img[y + h - 1 - k, xs].mean() for k in range(n)]),
    }


by_preset = {}
for c in CASES:
    preset, w_emu, h_emu = c["bevelT"]
    w_px, h_px = w_emu / 9525.0, h_emu / 9525.0
    n = int(w_px) + 4
    sec = sections(c, n)
    tilt = []
    for k in range(n):
        err = sum((TABLE[e] - sec[e][k]) ** 2 for e in sec)
        tilt.append(ALPHAS[int(np.argmin(err))])
    by_preset.setdefault(preset, []).append((h_px, np.tan(np.array(tilt)) * w_px / h_px))
result = {}
for preset, runs in by_preset.items():
    runs.sort(key=lambda r: r[0])
    print(f"== {preset}")
    for h_px, slope in runs:
        print("   h %2.0f px, slope every 4 px:" % h_px, " ".join("%+5.2f" % v for v in slope[1:100:4]))
    result[preset] = {"slope_h10": runs[0][1][:100].tolist(), "slope_h30": runs[-1][1][:100].tolist() if len(runs) > 1 else None}
if OUT:
    json.dump(result, open(OUT, "w"), indent=1)
    print("wrote", OUT)
