"""Does PowerPoint's underline / strikethrough equal the real face's table rounded at the integer em? Reads the output of report_underline.py
(the export's lines; "ours" lines are skipped) and tests, for every (typeface, weight, em):

    underline top  = round_half_up(post.underlinePosition  * em / upem)  rows below the baseline row
    underline rows = max(1, round_half_up(post.underlineThickness * em / upem))
    strike top     = round_half_up(OS/2.yStrikeoutPosition * em / upem)  rows above it
    strike rows    = max(1, round_half_up(OS/2.yStrikeoutSize * em / upem))

hung on the FLOOR of the measured baseline edge (an unhinted baseline sits on a quarter pixel). The tables are read from C:\\Windows\\Fonts
(analysis only; the engine carries the numbers in `xenon_core::glyph_zones`' `decoration` field and reads no font at run time).

usage: python -I fit_underline_model.py REPORT.txt [GDI.txt]
  REPORT.txt   python -I report_underline.py DECK_DIR EXPORT_DIR > REPORT.txt   (decks from XENON_UL_PPEMS="8-80")
  GDI.txt      optional, the output of gdi_underline_metrics.ps1: also prints where the model and GDI's own integers differ
Prints per (typeface, weight, kind) how many points differ from the model, and the first few ems that do. Needs fontTools.
"""
import collections
import math
import re
import sys

from fontTools.ttLib import TTFont

FONTS = "C:/Windows/Fonts/"
FILES = {("Arial", 0): "arial.ttf", ("Arial", 1): "arialbd.ttf", ("Calibri", 0): "calibri.ttf", ("Calibri", 1): "calibrib.ttf",
         ("Times New Roman", 0): "times.ttf", ("Times New Roman", 1): "timesbd.ttf", ("Courier New", 0): "cour.ttf",
         ("Courier New", 1): "courbd.ttf", ("Cambria", 0): "cambria.ttc", ("Cambria", 1): "cambriab.ttf"}


def rd(x):
    return math.floor(x + 0.5)


tables = {}
for key, name in FILES.items():
    t = TTFont(FONTS + name, fontNumber=0)
    tables[key] = (t["head"].unitsPerEm, -t["post"].underlinePosition, t["post"].underlineThickness, t["OS/2"].yStrikeoutPosition,
                   t["OS/2"].yStrikeoutSize)


def model(face, bold, em):
    upem, up, ut, sp, ss = tables[(face, bold)]
    return {"sng": (rd(up * em / upem), max(1, rd(ut * em / upem))), "strike": (-rd(sp * em / upem), max(1, rd(ss * em / upem)))}


count, bad = collections.Counter(), collections.defaultdict(list)
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    m = re.match(r"(\S.*?)\s+([\d.]+)pt b(\d) ph([\d.]+) base\s+([\d.]+) cap\s+([\d.]+) \| export (.*)", line)
    if not m:
        continue
    face, em, bold, phase, base = m.group(1).strip(), round(float(m.group(2)) / 0.75), int(m.group(3)), float(m.group(4)), float(m.group(5))
    if (face, bold) not in tables:
        continue
    for kind in ("sng", "strike"):
        mm = re.search(kind + r":\s*(-?[\d.]+)/(\d+\.\d+)", m.group(7))
        if not mm:
            continue
        top, rows = float(mm.group(1)), float(mm.group(2))
        want_top, want_rows = model(face, bold, em)[kind]
        key = (face, bold, kind)
        count[key] += 1
        if abs(top + base - (math.floor(base) + want_top)) > 0.01 or abs(rows - want_rows) > 0.01:
            bad[key].append((em, phase, top + base - math.floor(base), rows, want_top, want_rows))
for key in sorted(count):
    print(f"{key}: {len(bad[key])} of {count[key]} points differ from the model")
    for em, phase, top, rows, want_top, want_rows in bad[key][:6]:
        print(f"    em {em:3} phase {phase}: export top {top:+.0f} rows {rows:.0f}, model top {want_top:+d} rows {want_rows}")

if len(sys.argv) > 2:
    gdi = {}
    for line in open(sys.argv[2], encoding="utf-8-sig", errors="replace"):
        m = re.match(r"([^;]+);(\d+);(\d+);em (\d+) asc (-?\d+) desc (-?\d+) ul pos (-?\d+) size (\d+) \| strike pos (-?\d+) size (\d+)", line.strip())
        if m:
            gdi[(m.group(1), 1 if int(m.group(2)) == 700 else 0, int(m.group(3)))] = (-int(m.group(7)), int(m.group(8)), int(m.group(9)), int(m.group(10)))
    differ = 0
    for (face, bold, em), g in sorted(gdi.items()):
        if (face, bold) not in tables:
            continue
        w = model(face, bold, em)
        # GDI reports a stroke that rounds to nothing as size 0; the drawer paints one row
        want = (w["sng"][0], w["sng"][1] if g[1] else 0, -w["strike"][0], w["strike"][1] if g[3] else 0)
        if want != g:
            differ += 1
            print(f"model vs GDI differ: {face} bold={bold} em {em}: model {want} gdi {g}")
    print(f"{differ} of {len(gdi)} (face, weight, em) points differ between the model and GDI")
