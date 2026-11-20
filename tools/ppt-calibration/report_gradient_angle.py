"""Read which way PowerPoint runs a turned linear gradient, and where its two ends lie, off the exports of `gen_gradient_law_decks.py`'s `gradang.pptx`.

usage: python -X utf8 -I report_gradient_angle.py EXPORT_DIR gradang_cases.json [--only SUBSTR]
       (EXPORT_DIR holds slide1..N.png of gradang.pptx, or an engine's renders of it under the same names)

Every box holds one straight ramp, black to white through mid grey, so its picture is a plane: `v = 255 t`, `t` the place along the gradient's axis. A least-squares
plane through the box's interior gives the axis's direction (degrees, clockwise from 3 o'clock, as `a:lin@ang` counts) and the `t` of the box's four corners, i.e.
where along the ramp each corner sits. Printed beside three candidate laws for the axis:

* `as is`:      the authored angle, whatever the box (what `scaled="0"` should mean);
* `ecma`:       the direction `(w cos a, h sin a)` (ECMA-376's wording for `scaled="1"`: the angle is that of a square stretched to the box);
* `diag`:       perpendicular to the direction `(w cos a, -h sin a)` mirrored, i.e. iso-lines parallel to the stretched square's iso-lines `(-w sin a, h cos a)`.

and the ramp's ends as fractions of the box's projection on the axis (0 and 1 when the ramp runs exactly corner to corner).
"""
import json
import math
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
ONLY = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
images = {}


def norm(deg):
    return (deg + 180.0) % 360.0 - 180.0


for case in CASES:
    if ONLY and ONLY not in case["name"]:
        continue
    n = case["slide"]
    if n not in images:
        images[n] = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{n}.png")).convert("L")).astype(float)
    x, y, w, h = case["box"]
    sub = images[n][y + 3:y + h - 3, x + 3:x + w - 3]
    yy, xx = np.mgrid[0:sub.shape[0], 0:sub.shape[1]]
    # the plane only where the ramp is neither clipped to black nor to white
    ok = (sub > 6) & (sub < 249)
    a = np.stack([xx[ok] + 3.5, yy[ok] + 3.5, np.ones(ok.sum())], axis=1)
    (gx, gy, c0), *_ = np.linalg.lstsq(a, sub[ok] / 255.0, rcond=None)
    res = float(np.abs(a @ np.array([gx, gy, c0]) - sub[ok] / 255.0).mean() * 255)
    measured = math.degrees(math.atan2(gy, gx))
    ang = math.radians(case["angle"])
    ecma = math.degrees(math.atan2(h * math.sin(ang), w * math.cos(ang)))
    diag = math.degrees(math.atan2(w * math.sin(ang), h * math.cos(ang)))
    # t at the four corners
    t = [gx * px + gy * py + c0 for px, py in ((0, 0), (w, 0), (0, h), (w, h))]
    print(f'{case["name"]:22s} box {w}x{h}  measured axis {measured:7.2f}  (as is {norm(case["angle"]):7.2f}  ecma {norm(ecma):7.2f}  diag {norm(diag):7.2f})   '
          f"ramp t at the corners: min {min(t):6.3f} max {max(t):6.3f}   plane fits to {res:.2f}")
