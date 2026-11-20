"""Read each bevel preset's PROFILE off the edge-on views of `gen_3d_decks.py`'s `side3d.pptx`: a rectangle with a bevel 150 px wide and 150 px high on a
60 px extrusion, seen through a camera turned 90 degrees about the vertical axis, shows as a strip whose front outline near its top end is the bevel's own
cross-section. Because the side bevels stand in the line of sight, the outline is the RUNNING MAXIMUM of the profile: exact wherever the profile rises, a
plateau where it comes back down (`report_3d_slopes.py` reads those parts off the lit cross-sections instead).

usage: python -X utf8 -I report_3d_side.py EXPORT_DIR side3d_cases.json [--json OUT.json]
       (EXPORT_DIR holds slide1..N.png of side3d.pptx)

Prints, per case, the outline's height by distance from the edge, both in units of the bevel's own height and width; `--json` stores them
(`{name: {preset, w_px, h_px, t, envelope}}`) for `fit_3d_model.py`.
"""
import json
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
OUT = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
# The strip stands from the box's centre line to the right: the extrusion's own 60 px, then the bevel. Calibrated on `angle`, a straight chamfer, whose
# height k + 0.5 px in row k is exact: the strip's extent there is 61.4 + k + 0.5.
BACK = 61.4
_slides = {}


def slide(n):
    if n not in _slides:
        _slides[n] = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{n}.png")).convert("RGB")).astype(float)[:, :, 0]
    return _slides[n]


result = {}
for c in CASES:
    x, y, w, h = c["box"]
    preset, bw, bh = c["bevelT"]
    wpx, hpx = bw / 9525.0, bh / 9525.0
    img = slide(c["slide"])
    grey = float(np.median(img[y + h // 2 - 5:y + h // 2 + 5, x + w // 2 + 20:x + w // 2 + 40]))
    ink = np.clip((255.0 - img) / (255.0 - grey), 0, 1)
    cx = x + w // 2
    n = int(wpx) + 10
    extent = np.array([ink[y + k, cx - 3:cx + int(hpx) + 75].sum() for k in range(n)])
    height = (extent - BACK) / hpx
    t = (np.arange(n) + 0.5) / wpx
    print("== %-22s outline by distance from the edge:" % c["name"])
    print("   t      :", " ".join("%5.2f" % v for v in t[::8]))
    print("   height :", " ".join("%5.3f" % v for v in height[::8]))
    result[c["name"]] = {"preset": preset, "w_px": wpx, "h_px": hpx, "t": t.tolist(), "envelope": height.tolist()}
if OUT:
    json.dump(result, open(OUT, "w"), indent=1)
    print("wrote", OUT)
