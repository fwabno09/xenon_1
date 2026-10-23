"""PowerPoint's pair kerning against this engine's shaper, pair by pair, weighted by how often the corpus uses each pair.

PowerPoint's side is measure_pair_kerning.ps1's CSV: the left of character 2 minus the left of character 1 is character 1's advance plus
the pair's kerning, and character 1's advance is the REAL face's hmtx advance rounded to a whole master unit (1/8 pt) -- the font is read
for analysis only, nothing of it is copied. The engine's side is pair_kern.rs's CSV (the kern its shaper applies, in the substitute's own
font units; set OURS_SCALE to real_upem / substitute_upem when the two differ, Caladea's is 1000 against 2048).

usage: python -I report_pair_kerning.py PP.csv OURS.csv corpus_pairs.csv REAL_FONT[#N] [SIZE_PT=100]
(REAL_FONT is a path, `#N` picks a face of a collection: cambria.ttc#0.) Prints a class table (L letter, D digit, S space, P other) and the
pairs that disagree most, as |engine - PowerPoint| x corpus occurrences. A kern within 1.5 font units counts as agreeing.
"""
import collections
import csv
import os
import sys

from fontTools.ttLib import TTFont

pp_csv, ours_csv, corpus_csv, font_path = sys.argv[1:5]
size = float(sys.argv[5]) if len(sys.argv) > 5 else 100.0
ours_scale = float(os.environ.get("OURS_SCALE", "1"))
path, _, number = font_path.partition("#")
font = TTFont(path, fontNumber=int(number or 0))
cmap, hmtx, upem = font.getBestCmap(), font["hmtx"], float(font["head"].unitsPerEm)


def advance_pt(cp):
    """PowerPoint lays a glyph out in whole 1/8-point master units."""
    glyph = cmap.get(cp)
    return None if glyph is None else round(hmtx[glyph][0] * size / upem * 8 + 1e-9) / 8.0


def is_rtl_script(cp):
    return 0x0590 <= cp < 0x0800


pairs = {}
for row in csv.DictReader(open(pp_csv)):
    if "+" in row["cps"]:
        a, b = (int(x, 16) for x in row["cps"].split("+"))
        pairs[(a, b)] = (float(row["l1"]), float(row["l2"]))
ours = {}
for row in csv.DictReader(open(ours_csv)):
    if row["kern_units"] != "NA":
        a, b = (int(x, 16) for x in row["cps"].split("+"))
        ours[(a, b)] = int(row["kern_units"]) * ours_scale
count = {(int(r["a_cp"]), int(r["b_cp"])): int(r["count"]) for r in csv.DictReader(open(corpus_csv, encoding="utf-8"))}


def cls(cp):
    ch = chr(cp)
    if ch.isalpha():
        return "L"
    if ch.isdigit():
        return "D"
    return "S" if ch == " " else "P"


rows = []
for (a, b), (l1, l2) in pairs.items():
    adv = advance_pt(a)
    if (a, b) not in ours or adv is None or is_rtl_script(a) or is_rtl_script(b):
        continue
    rows.append((a, b, ((l2 - l1) - adv) / size * upem, ours[(a, b)], count.get((a, b), 0)))
print(len(rows), "pairs compared")
whole = sum(1 for r in rows if abs(r[2] - round(r[2])) < 0.35)
print(f"PowerPoint kerns within 0.35 of a whole font unit: {whole}/{len(rows)}")
classes = collections.defaultdict(lambda: dict(pairs=0, uses=0, powerpoint=0, engine=0, agree=0, bad_uses=0, weighted=0.0))
for a, b, kp, ko, uses in rows:
    g = classes[cls(a) + cls(b)]
    g["pairs"] += 1
    g["uses"] += uses
    g["powerpoint"] += abs(kp) > 1.5
    g["engine"] += abs(ko) > 0.5
    if abs(kp - ko) <= 1.5:
        g["agree"] += 1
    else:
        g["bad_uses"] += uses
        g["weighted"] += abs(kp - ko) * uses
print("class: pairs, corpus uses | PowerPoint kerns | engine kerns | agree | uses that disagree | sum |diff| x uses (font units)")
for k, g in sorted(classes.items(), key=lambda kv: -kv[1]["weighted"]):
    print(f"  {k}: {g['pairs']:5d} {g['uses']:7d} | {g['powerpoint']:4d} | {g['engine']:4d} | {g['agree']:5d} | {g['bad_uses']:7d} | {g['weighted']:10.0f}")
print("pairs that disagree most:")
for a, b, kp, ko, uses in sorted(rows, key=lambda r: -abs(r[2] - r[3]) * r[4])[:40]:
    if abs(kp - ko) > 1.5:
        print(f"  {ascii(chr(a)):8}{ascii(chr(b)):8} U+{a:04X} U+{b:04X}  PowerPoint {kp:+7.1f}  engine {ko:+6.1f}  diff {ko - kp:+7.1f}  x{uses}")
