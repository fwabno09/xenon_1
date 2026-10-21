"""The size law of a run's text shadow, from report_text_shadow.py's output of a gen_text_shadow_decks.py size sweep.

The sweep's settings are the law deck's: box 1 distance 8 px right, box 2 distance 8 px down, box 3 / 4 blur 8 / 16 px with no offset, box 5 blur 4 + distance 4 px at 45
degrees, box 6 / 7 distance 2 / 16 px right. Prints each size's fitted offsets and sigmas, then fits `factor = A * (size / 72)^p` to every measured offset and sigma over 14-96 pt
(`xenon_core::render::text_effect_scale_ppm` is A = 0.9847, p = 2/3).

usage: XENON_TSHADOW_SIZES=1000,1200,... XENON_TSHADOW_SETTINGS="none;0:76200:0:100;0:76200:5400000:100;76200:0:0:100;152400:0:0:100;38100:38100:2700000:100;0:19050:0:100;0:152400:0:100" \\
         python -I report_text_shadow.py EXPORT_DIR > sweep.txt;  python -I fit_text_shadow_law.py sweep.txt
"""
import re
import sys

import numpy as np
from scipy.optimize import least_squares

rows = {}
size = None
for line in open(sys.argv[1], encoding="utf-8"):
    m = re.match(r"--- export slide \d+ \((\d+) pt\)", line)
    if m:
        size = int(m.group(1))
        rows[size] = {}
        continue
    m = re.match(r"box (\d): .*\| x: dx\s+(-?[\d.]+) sigma\s+([\d.]+) alpha\s+([\d.]+) err ([\d.]+) \| y: dy\s+(-?[\d.]+) sigma\s+([\d.]+) alpha\s+([\d.]+) err ([\d.]+)", line)
    if m and size:
        v = [float(x) for x in m.groups()[1:]]
        rows[size][int(m.group(1))] = dict(dx=v[0], sx=v[1], dy=v[4], sy=v[5])

print("size  em    | dist8: dx   dy   | dist2 dx | dist16 dx | blur8 sx  sy  | blur16 sx  sy | std(4,4,45): dx  dy  sx  sy")
for s, r in rows.items():
    def g(b, k):
        return r.get(b, {}).get(k, float("nan"))
    print(f"{s:3d} {s * 4 / 3:6.1f} | {g(1, 'dx'):5.2f} {g(2, 'dy'):5.2f} | {g(6, 'dx'):5.2f} | {g(7, 'dx'):5.2f} | {g(3, 'sx'):4.2f} {g(3, 'sy'):4.2f} | "
          f"{g(4, 'sx'):4.2f} {g(4, 'sy'):4.2f} | {g(5, 'dx'):5.2f} {g(5, 'dy'):5.2f} {g(5, 'sx'):4.2f} {g(5, 'sy'):4.2f}")

obs = []  # (size, nominal px, measured px)
for s, r in rows.items():
    if 14 <= s <= 96:
        for b, key, nom in ((1, "dx", 8.0), (2, "dy", 8.0), (7, "dx", 16.0), (3, "sx", 8 / 3), (3, "sy", 8 / 3), (4, "sx", 16 / 3), (4, "sy", 16 / 3)):
            if b in r:
                obs.append((s, nom, r[b][key]))
a = np.array(obs)
fit = least_squares(lambda p: (p[0] * (a[:, 0] / 72.0) ** p[1] * a[:, 1] - a[:, 2]) / np.sqrt(a[:, 1]), [1.0, 0.67])
rms = np.sqrt(np.mean((fit.x[0] * (a[:, 0] / 72.0) ** fit.x[1] * a[:, 1] - a[:, 2]) ** 2))
print(f"\nfactor = A (size / 72)^p over 14-96 pt: A = {fit.x[0]:.4f}  p = {fit.x[1]:.4f}  rms {rms:.3f} px")
for p in (2 / 3, 0.5):
    r1 = least_squares(lambda q: (q[0] * (a[:, 0] / 72.0) ** p * a[:, 1] - a[:, 2]) / np.sqrt(a[:, 1]), [1.0])
    print(f"p = {p:.4f} fixed: A = {r1.x[0]:.4f}  rms {np.sqrt(np.mean((r1.x[0] * (a[:, 0] / 72.0) ** p * a[:, 1] - a[:, 2]) ** 2)):.3f} px")
