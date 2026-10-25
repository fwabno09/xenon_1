"""Write the strings PowerPoint should lay out: every distinct corpus pair, and every distinct single character.

usage: python -I gen_pair_list.py corpus_pairs.csv OUT.csv [min_count]
Characters outside the face's cmap (XENON_PAIR_FONT, default Calibri's), controls and U+00AD are left out: a fallback font would blur the measurement.
"""
import csv
import sys

from fontTools.ttLib import TTFont

src, out = sys.argv[1], sys.argv[2]
min_count = int(sys.argv[3]) if len(sys.argv) > 3 else 1
import os
cmap = set(TTFont(os.environ.get("XENON_PAIR_FONT", r"C:\Windows\Fonts\calibri.ttf"), fontNumber=0).getBestCmap().keys())   # analysis only, nothing copied


def ok(cp):
    return cp >= 0x20 and cp != 0x7F and cp != 0xAD and not (0x80 <= cp < 0xA0) and cp in cmap


rows = [(int(r["a_cp"]), int(r["b_cp"]), int(r["count"])) for r in csv.DictReader(open(src, encoding="utf-8"))]
rows = [r for r in rows if ok(r[0]) and ok(r[1]) and r[2] >= min_count]
chars = sorted({c for a, b, _ in rows for c in (a, b)})
with open(out, "w", newline="", encoding="ascii") as fh:
    w = csv.writer(fh)
    w.writerow(["cps"])
    for c in chars:
        w.writerow([f"{c:04X}"])
    for a, b, _ in rows:
        w.writerow([f"{a:04X}+{b:04X}"])
print(len(chars), "single characters;", len(rows), "pairs ->", out)
