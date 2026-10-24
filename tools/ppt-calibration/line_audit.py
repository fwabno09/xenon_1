"""Line-layout audit: PowerPoint's own per-line bounds (pp_lines_batch.ps1) against what this engine's build_glyph_runs hands the painter (render_dump.py).

usage: python -I line_audit.py PP_LINES_DIR DUMP_DIR OUT.csv
Shapes are matched by their device box; PowerPoint's non-blank lines and the engine's lines are then compared in order. Reports line-count
disagreements (a different wrap), and for equal counts the left edge, the width (the engine's with and without a trailing space glyph) and the
line-to-line pitch.
"""
import collections
import csv
import os
import re
import statistics
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import corpus_points  # noqa: E402

pp_dir, dump_dir, out_csv = sys.argv[1:4]
EMU_PT = 12700.0
def is_space_glyph(gid, adv, sz_centipt):
    """The space glyph is gid 2 in Carlito and gid 3 in the others, and never wider than 0.4 em."""
    return gid in (2, 3) and adv <= 0.4 * sz_centipt / 100.0 * EMU_PT


def load_pp(stem, cache={}):
    if stem not in cache:
        path = os.path.join(pp_dir, stem + ".csv")
        rows = []
        if os.path.exists(path):
            rows = list(csv.DictReader(open(path, encoding="utf-8-sig")))
        by_slide = collections.defaultdict(list)
        for r in rows:
            by_slide[int(r["slide"])].append(r)
        cache[stem] = by_slide
    return cache[stem]


def parse_dump(name):
    path = os.path.join(dump_dir, name + ".txt")
    if not os.path.exists(path):
        return None
    shapes = collections.OrderedDict()
    for ln in open(path, encoding="ascii"):
        p = ln.rstrip("\n").split("|")
        if len(p) < 11 or p[0] != "LD":
            continue
        x0, y0, x1, y1, li, so, to, sz, bfl = (int(v) for v in p[1:10])
        glyphs = [tuple(int(t) for t in g.split(":")) for g in p[10].split(",") if g]
        shapes.setdefault((x0, y0, x1, y1), []).append((li, so, to, sz, bfl, glyphs))
    out = {}
    for box, entries in shapes.items():
        lines = collections.OrderedDict()
        for li, so, to, sz, bfl, glyphs in entries:
            if bfl != -1:        # a bullet mark rides another line's baseline
                continue
            d = lines.setdefault(li, dict(start=so, top=to, sz=sz, glyphs=[]))
            d["glyphs"].extend(glyphs)
        # a line of nothing but spaces is blank to PowerPoint's non-blank filter too
        out[box] = [lines[k] for k in sorted(lines) if sum(a for _g, a in lines[k]["glyphs"]) > 0
                    and not all(is_space_glyph(g, a, lines[k]["sz"]) for g, a in lines[k]["glyphs"])]
    return out


rows_out = []
stats = dict(points=0, no_pp=0, no_dump=0, shapes_pp=0, shapes_matched=0, shapes_unmatched=0, count_equal=0, count_differ=0)
mismatch_examples = []
for name, src, n in corpus_points.points():
    stem = os.path.splitext(os.path.basename(src))[0]
    pp_slide = load_pp(stem).get(n)
    stats["points"] += 1
    if pp_slide is None:
        stats["no_pp"] += 1
        continue
    eng = parse_dump(name)
    if eng is None:
        stats["no_dump"] += 1
        continue
    # PowerPoint shapes of this slide, with their non-blank lines
    shapes = collections.OrderedDict()
    for r in pp_slide:
        shapes.setdefault(r["shape_id"], []).append(r)
    used = set()
    for sid, lines in shapes.items():
        stats["shapes_pp"] += 1
        if abs(float(lines[0]["rot"])) > 0.01:
            continue
        sl, st, sw, sh = (float(lines[0][k]) for k in ("sl", "st", "sw", "sh"))
        match = None
        for box in eng:
            if box in used:
                continue
            x0, y0, x1, y1 = (v / EMU_PT for v in box)
            if abs(x0 - sl) < 0.6 and abs(y0 - st) < 0.6 and abs((x1 - x0) - sw) < 1.5 and abs((y1 - y0) - sh) < 1.5:
                match = box
                break
        if match is None:
            stats["shapes_unmatched"] += 1
            continue
        used.add(match)
        stats["shapes_matched"] += 1
        pp_lines = [r for r in lines if r["text"].strip()]
        el = eng[match]
        if len(pp_lines) != len(el):
            stats["count_differ"] += 1
            if len(mismatch_examples) < 400:
                mismatch_examples.append((name, sid, len(pp_lines), len(el), pp_lines[0]["text"][:30] if pp_lines else ""))
            continue
        stats["count_equal"] += 1
        # last PowerPoint line of each paragraph (its width carries the paragraph-end mark)
        last_of_para = {}
        for r in lines:
            last_of_para[r["para"]] = r["line"]
        prev_pp_top = prev_eng_top = None
        for r, e in zip(pp_lines, el):
            adv_incl = sum(a for _g, a in e["glyphs"])
            trailing = bool(e["glyphs"]) and is_space_glyph(e["glyphs"][-1][0], e["glyphs"][-1][1], e["sz"])
            adv_excl = adv_incl - (e["glyphs"][-1][1] if trailing else 0)
            eng_left = (match[0] + e["start"]) / EMU_PT
            pp_left, pp_w, pp_top = float(r["left"]), float(r["width"]), float(r["top"])
            eng_top = (match[1] + e["top"]) / EMU_PT
            rows_out.append(dict(
                name=name, shape=sid, para=r["para"], line=r["line"], last_in_para=int(last_of_para[r["para"]] == r["line"]),
                trailing_space=int(trailing), sz=e["sz"] / 100.0,
                pp_left=pp_left, eng_left=round(eng_left, 3), dleft=round(eng_left - pp_left, 3),
                pp_w=pp_w, eng_incl=round(adv_incl / EMU_PT, 3), eng_excl=round(adv_excl / EMU_PT, 3),
                pp_top=pp_top, text=r["text"][:40]))
print(stats)
if not rows_out:
    sys.exit("no line pairs")
with open(out_csv, "w", newline="", encoding="utf-8") as fh:
    w = csv.DictWriter(fh, fieldnames=list(rows_out[0].keys()))
    w.writeheader()
    w.writerows(rows_out)
print(stats)
print(len(rows_out), "line pairs written to", out_csv)
print("first line-count disagreements:")
for ex in mismatch_examples[:25]:
    print("  ", ex)
