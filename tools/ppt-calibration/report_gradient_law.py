"""Read the curve PowerPoint blends each gradient along off the exports of `gen_gradient_law_decks.py`.

usage: python -X utf8 -I report_gradient_law.py EXPORT_DIR grad_cases.json [--only SUBSTR] [--profile]
       (EXPORT_DIR holds slide1..N.png of grad.pptx, or an engine's renders of it under the same names)

For every LINEAR case (a bar 900 px long, or a box turned 90 degrees): the profile along the gradient, and per segment between two adjacent stops the mean absolute
distance (grey levels, the widest-range channel) from two models of the segment --

* `srgb`:  the straight blend of the two stops' sRGB values;
* `sigma`: the eased blend, `(a^2.2 + (b^2.2 - a^2.2) s(u))^(1/2.2)` with `s` the erf bell over two standard deviations (GDI+'s sigma bell at focus 1, scale 1) --

with the stops' own colours read off the export at the stops themselves, so a colour transform this script does not know (tint, shade, satMod) costs nothing.
Before the first stop and after the last one the profile should hold the end colours.
"""
import json
import math
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
ONLY = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
PROFILE = "--profile" in sys.argv
R = math.sqrt(2.0)


def bell(u):
    return (math.erf(2 * R * u - R) - math.erf(-R)) / (-2 * math.erf(-R))


def models(a, b, u):
    srgb = a + (b - a) * u
    sigma = 255.0 * ((a / 255.0) ** 2.2 + ((b / 255.0) ** 2.2 - (a / 255.0) ** 2.2) * bell(u)) ** (1 / 2.2)
    return srgb, sigma


images = {}
for case in CASES:
    if ONLY and ONLY not in case["name"]:
        continue
    if case["kind"] != "lin" or case["angle"] not in (0, 90):
        continue
    n = case["slide"]
    if n not in images:
        images[n] = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{n}.png")).convert("RGB")).astype(float)
    x, y, w, h = case["box"]
    if case["angle"] == 0:
        prof = images[n][y + h // 2 - 15:y + h // 2 + 15, x:x + w].mean(axis=0)
    else:
        prof = images[n][y:y + h, x + w // 2 - 15:x + w // 2 + 15].mean(axis=1)
    length = len(prof)
    stops = sorted(case["stops"], key=lambda s: s[0])
    at = lambda pos: min(length - 1, max(0, int(round(pos / 100000.0 * length - 0.5))))
    # the stop's own colour: just inside the segment that ends or begins there
    print(f'== {case["name"]}: stops at {[s[0] / 1000 for s in stops]}%')
    first, last = at(stops[0][0]), at(stops[-1][0])
    if first > 4:
        print(f"   before the first stop: {np.round(prof[2], 1)} .. {np.round(prof[first - 2], 1)}")
    if last < length - 5:
        print(f"   after the last stop:   {np.round(prof[last + 2], 1)} .. {np.round(prof[length - 3], 1)}")
    for (p0, _), (p1, _) in zip(stops, stops[1:]):
        i0, i1 = at(p0), at(p1)
        if i1 - i0 < 12:
            continue
        a, b = prof[i0 + 1], prof[i1 - 1]
        ch = int(np.argmax(np.abs(b - a)))
        if abs(b[ch] - a[ch]) < 8:
            print(f"   {p0 / 1000:g}% .. {p1 / 1000:g}%: flat ({np.round(a, 1)})")
            continue
        err = {"srgb": [], "sigma": []}
        for i in range(i0 + 1, i1):
            u = (i - (i0 + 1)) / max(1, (i1 - 1) - (i0 + 1))
            s_, g_ = models(a[ch], b[ch], u)
            err["srgb"].append(abs(prof[i][ch] - s_))
            err["sigma"].append(abs(prof[i][ch] - g_))
        mid = prof[(i0 + i1) // 2][ch]
        verdict = "SIGMA" if np.mean(err["sigma"]) < np.mean(err["srgb"]) else "srgb"
        print(f"   {p0 / 1000:g}% .. {p1 / 1000:g}%: {np.round(a, 0)} -> {np.round(b, 0)}   mid {mid:6.1f}   srgb {np.mean(err['srgb']):6.2f}   sigma {np.mean(err['sigma']):6.2f}   => {verdict}")
    if PROFILE:
        print("   profile:", " ".join("%d" % v for v in prof[::45, int(np.argmax(prof.max(axis=0) - prof.min(axis=0)))]))
