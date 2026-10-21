"""At the exact pitch pi = 1.2*s, the interval of first-baseline offsets alpha (em) every cell of a (face, spacing) allows,
and which candidate formulas fall inside it.

usage: python -I fit_alpha_intervals.py ROWS.csv [ROWS2.csv ...]
"""
import csv
import math
import os
import struct
import sys

FONT_FILES = {"arial_r": "arial.ttf", "calibri_r": "calibri.ttf", "times_r": "times.ttf", "courier_r": "cour.ttf",
              "cambria_r": "cambria.ttc", "verdana_r": "verdana.ttf", "georgia_r": "georgia.ttf",
              "tahoma_r": "tahoma.ttf", "segoeui_r": "segoeui.ttf"}


def win_metrics(path):
    data = open(path, "rb").read()
    base = struct.unpack(">I", data[12:16])[0] if data[:4] == b"ttcf" else 0
    num = struct.unpack(">H", data[base + 4:base + 6])[0]
    tabs = {}
    for i in range(num):
        tag, _cs, off, _ln = struct.unpack(">4sIII", data[base + 12 + 16 * i:base + 28 + 16 * i])
        tabs[tag.decode("latin1")] = off
    o = tabs["OS/2"]
    return struct.unpack(">HH", data[o + 74:o + 78])


R = {}
for k, f in FONT_FILES.items():
    wa, wd = win_metrics(os.path.join(r"C:\Windows\Fonts", f))
    R[k] = 1.2 * wa / (wa + wd)

cells = {}
for path in sys.argv[1:]:
    for r in csv.DictReader(open(path, encoding="utf-8")):
        key, sp = r["key"], int(r["spacing"])
        em = int(r["pt"]) * 96 / 72
        r0 = math.floor(float(r["y0"]) + 0.5)
        cells.setdefault((key, sp), []).append((em, int(r["line"]), round(float(r["g_edge"])) - r0))

print(f"{'face':10} {'spc':>4} {'r':>7} {'alpha interval (em)':>24} {'width':>7} | in? 0.9s  min(r,.9)s  r+.9(s-1)  r+1.2(s-1)")
for (key, sp), cs in sorted(cells.items(), key=lambda kv: (kv[0][0], kv[0][1])):
    s = sp / 100000
    pi = 1.2 * s
    lo = max((k - 0.5) / em - n * pi for em, n, k in cs)
    hi = min((k + 0.5) / em - n * pi for em, n, k in cs)
    r = R[key]
    cand = {"0.9s": 0.9 * s, "min(r,.9)s": min(r, 0.9) * s, "r+.9(s-1)": r + 0.9 * (s - 1), "r+1.2(s-1)": r + 1.2 * (s - 1)}
    flags = "  ".join(("Y" if lo <= v < hi else ".") + f"{v:6.4f}" for v in cand.values())
    status = "" if lo < hi else "  INFEASIBLE"
    print(f"{key:10} {sp / 1000:4.0f} {r:7.4f}   [{lo:8.4f}, {hi:8.4f}) {hi - lo:7.4f} | {flags}{status}")
