"""For each string of gen_wrap_threshold_decks.py: which boxes (widths A+lo..A+hi master units around the string's advance width A) keep it on one
line, in the export and in this engine's render, and the smallest width that does, as an offset from A in master units (positive: the box must be
WIDER than the advance sum before the last word stays). A string split over several slides is joined.

usage: python -I report_wrap_threshold.py DECK_DIR EXPORT_DIR [OURS_DIR]
  EXPORT_DIR / OURS_DIR hold <key>/slide<N>.png (ours: xenon render DECK.pptx --slide N --scale 1.0 -o OURS_DIR/<key>/slide<N>.png)
A box is "one line" when no ink lies below the first line; the widths are monotone, so the threshold is the first box that fits.
Prints, per (style, string): the threshold, then the 1 / 2 pattern (1 = one line, 2 = wrapped), then ours.
"""
import csv
import os
import sys

import numpy as np
from PIL import Image

deck_dir, export_dir = sys.argv[1:3]
ours_dir = sys.argv[3] if len(sys.argv) > 3 else None
meta = list(csv.DictReader(open(os.path.join(deck_dir, "meta.csv"), encoding="utf-8")))
EMU = 9525
X0, Y0 = 285750, 285750


def pattern(img, m):
    """One char per box of this slide: '1' when the text stayed on one line, '2' when it wrapped, '.' when unreadable."""
    size_pt, a_mu, count, cols = float(m["sz_pt"]), int(m["advance_mu"]), int(m["count"]), int(m["cols"])
    line_px = size_pt * 96 / 72 * 1.2
    cell_w = round((a_mu / 6 + 12) * 9525)
    cell_h = round(2.35 * size_pt * 96 / 72 * 9525)
    out = []
    for j in range(count):
        col, row = j % cols, j // cols
        x0, y0 = int((X0 + col * cell_w) / EMU), int((Y0 + row * cell_h) / EMU)
        w = int(cell_w / EMU) - 3
        first = (255.0 - img[y0:y0 + int(line_px * 0.95), x0:x0 + w]) / 255.0
        second = (255.0 - img[y0 + int(line_px * 1.05):y0 + int(line_px * 2.0), x0:x0 + w]) / 255.0
        if first.max() < 0.3:
            out.append(".")
        else:
            out.append("2" if second.max() > 0.3 else "1")
    return "".join(out)


def threshold(pat, first_offset):
    """Offset (master units from A) of the first box that stays on one line; None if none does, 'ragged' if the pattern is not 2..21..1."""
    if "12" in pat:
        return "ragged"
    if "1" not in pat:
        return None
    return pat.index("1") + first_offset


groups = {}
for m in meta:
    groups.setdefault((m["key"], m["text"]), []).append(m)
for (key, text), ms in groups.items():
    pats = {"export": "", "ours": ""}
    ok = True
    for m in ms:
        gp = os.path.join(export_dir, key, f"slide{m['slide']}.png")
        if not os.path.exists(gp):
            ok = False
            break
        pats["export"] += pattern(np.asarray(Image.open(gp).convert("L"), dtype=float), m)
        if ours_dir:
            op = os.path.join(ours_dir, key, f"slide{m['slide']}.png")
            if os.path.exists(op):
                pats["ours"] += pattern(np.asarray(Image.open(op).convert("L"), dtype=float), m)
    if not ok:
        continue
    m0, first = ms[0], int(ms[0]["first_offset"])
    line = f"{m0['face'][:5]:5} b{m0['bold']}i{m0['italic']} {float(m0['sz_pt']):g}pt {text[:46]:46} A={m0['advance_mu']:5} export {threshold(pats['export'], first)!s:>6}"
    if ours_dir and pats["ours"]:
        line += f" ours {threshold(pats['ours'], first)!s:>6}"
    print(line + "   " + pats["export"])
