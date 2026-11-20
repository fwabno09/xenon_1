"""Read the FACE colour of every case of `gen_3d_decks.py`'s `face3d.pptx` off its exports: the mean colour of the middle of each rectangle, i.e. of a surface
looking straight at the camera, per light rig, material and base colour.

usage: python -X utf8 -I report_3d_face.py EXPORT_DIR face3d_cases.json [--csv OUT.csv] [--base RRGGBB] [--controls]
       (EXPORT_DIR holds slide1..N.png of face3d.pptx, or an engine's renders of it under the same names)

Prints one table per base colour (materials down, rigs across, the face colour as three two-digit hex bytes; a `.` marks a face equal to the plain fill),
and with `--controls` the control slide (which markup switches the 3-D renderer on). `--csv` writes every case as `name,base,rig,material,r,g,b`.
"""
import csv
import json
import os
import sys

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
ONLY_BASE = sys.argv[sys.argv.index("--base") + 1] if "--base" in sys.argv else None
OUT_CSV = sys.argv[sys.argv.index("--csv") + 1] if "--csv" in sys.argv else None
CONTROLS = "--controls" in sys.argv

_slides = {}


def slide(n):
    if n not in _slides:
        _slides[n] = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{n}.png")).convert("RGB")).astype(float)
    return _slides[n]


def face(case):
    x, y, w, h = case["box"]
    img = slide(case["slide"])
    # the middle third each way: clear of any bevel, contour or anti-aliased edge
    part = img[y + h // 3:y + h - h // 3, x + w // 3:x + w - w // 3]
    return part.reshape(-1, 3).mean(axis=0), part.reshape(-1, 3).std(axis=0).max()


rows = []
for case in CASES:
    mean, spread = face(case)
    rows.append((case, mean, spread))

if OUT_CSV:
    with open(OUT_CSV, "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["name", "base", "rig", "material", "r", "g", "b", "spread"])
        for case, mean, spread in rows:
            w.writerow([case["name"], case["fill"], case.get("rig", ""), case.get("material", ""), *("%.2f" % v for v in mean), "%.2f" % spread])
    print("wrote", OUT_CSV, len(rows), "cases")

faces = [(c, m, s) for c, m, s in rows if c["name"].startswith("face_")]
bases = []
for c, _, _ in faces:
    if c["fill"] not in bases:
        bases.append(c["fill"])
for base in bases:
    if ONLY_BASE and base != ONLY_BASE:
        continue
    sel = [(c, m, s) for c, m, s in faces if c["fill"] == base]
    rigs, mats = [], []
    for c, _, _ in sel:
        if c["rig"] not in rigs:
            rigs.append(c["rig"])
        if c["material"] not in mats:
            mats.append(c["material"])
    table = {(c["material"], c["rig"]): (m, s) for c, m, s in sel}
    plain = np.array([int(base[i:i + 2], 16) for i in (0, 2, 4)], dtype=float)
    print(f"== base {base}: face colour by material (down) and rig (across); worst spread inside a face {max(s for _, _, s in sel):.2f}")
    print(" " * 18 + " ".join(f"{r[:6]:>6s}" for r in rigs))
    for mat in mats:
        cells = []
        for rig in rigs:
            m, _ = table[(mat, rig)]
            cells.append("  .   " if np.abs(m - plain).max() < 0.5 else "%02X%02X%02X" % tuple(int(round(v)) for v in m))
        print(f"{mat:18s}" + " ".join(cells))

if CONTROLS:
    print("== controls (rig chilly, base 4F81BD): face colour by markup variant (down) and material (across)")
    sel = [(c, m, s) for c, m, s in rows if c["name"].startswith("control_")]
    mats, variants = [], []
    for c, _, _ in sel:
        _, variant, material = c["name"].split("_", 1)[0], "_".join(c["name"].split("_")[1:-1]), c["name"].split("_")[-1]
        if material not in mats:
            mats.append(material)
        if variant not in variants:
            variants.append(variant)
    table = {("_".join(c["name"].split("_")[1:-1]), c["name"].split("_")[-1]): m for c, m, _ in sel}
    print(" " * 16 + " ".join(f"{m[:17]:>17s}" for m in mats))
    for v in variants:
        print(f"{v:16s}" + " ".join("%5.1f %5.1f %5.1f" % tuple(table[(v, m)]) for m in mats))
