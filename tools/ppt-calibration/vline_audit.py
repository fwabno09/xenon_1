"""Vertical line audit: the pitch between consecutive lines in PowerPoint's own layout (pp_lines_batch.ps1: BoundTop, points) against the pitch of the baselines
this engine's painter used (the BL| lines of render_dump.py), for consecutive lines of one size.

usage: python -I vline_audit.py PP_LINES_DIR DUMP_DIR OUT.csv
A line's top and its baseline differ by an amount that depends on the line height (line spacing), so the PITCH (next minus this) is what is compared:
PowerPoint's top difference in px (x 4/3) against the engine's baseline difference in px. They agree to the rounding of the painter (a whole pixel for a hinted line).
"""
import collections
import csv
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import corpus_points  # noqa: E402

pp_dir, dump_dir, out_csv = sys.argv[1:4]
EMU_PX = 9525.0
SUBPX = 256.0


def load_pp(stem, cache={}):
    if stem not in cache:
        path = os.path.join(pp_dir, stem + ".csv")
        by_slide = collections.defaultdict(list)
        if os.path.exists(path):
            for r in csv.DictReader(open(path, encoding="utf-8-sig")):
                by_slide[int(r["slide"])].append(r)
        cache[stem] = by_slide
    return cache[stem]


def parse_dump(name):
    path = os.path.join(dump_dir, name + ".txt")
    if not os.path.exists(path):
        return None, None
    lines = collections.OrderedDict()      # box -> {line_index: advance sum}
    bl = collections.defaultdict(dict)     # (x_subpx, y_subpx) -> {line_index: (baseline_px, sz)}
    for ln in open(path, encoding="ascii"):
        p = ln.rstrip("\n").split("|")
        if p[0] == "LD" and len(p) >= 11:
            box = tuple(int(v) for v in p[1:5])
            if int(p[9]) != -1:
                continue
            li = int(p[5])
            adv = sum(int(t.split(":")[1]) for t in p[10].split(",") if t)
            d = lines.setdefault(box, {})
            d[li] = d.get(li, 0) + adv
        elif p[0] == "BL" and len(p) >= 6:
            bl[(int(p[1]), int(p[2]))][int(p[3])] = (float(p[5]), int(p[4]))
    return lines, bl


rows = []
stats = collections.Counter()
for name, src, n in corpus_points.points():
    stem = os.path.splitext(os.path.basename(src))[0]
    pp_slide = load_pp(stem).get(n)
    if pp_slide is None:
        continue
    lines, bl = parse_dump(name)
    if lines is None:
        continue
    shapes = collections.OrderedDict()
    for r in pp_slide:
        shapes.setdefault(r["shape_id"], []).append(r)
    used = set()
    for sid, ls in shapes.items():
        if abs(float(ls[0]["rot"])) > 0.01:
            continue
        sl, st, sw, sh = (float(ls[0][k]) for k in ("sl", "st", "sw", "sh"))
        match = None
        for box in lines:
            if box in used:
                continue
            x0, y0, x1, y1 = (v / 12700.0 for v in box)
            if abs(x0 - sl) < 0.6 and abs(y0 - st) < 0.6 and abs((x1 - x0) - sw) < 1.5 and abs((y1 - y0) - sh) < 1.5:
                match = box
                break
        if match is None:
            continue
        used.add(match)
        key = None
        for k in bl:
            if abs(k[0] - match[0] / EMU_PX * SUBPX) <= 2 and abs(k[1] - match[1] / EMU_PX * SUBPX) <= 2:
                key = k
                break
        if key is None:
            stats["no_bl"] += 1
            continue
        eng_idx = [li for li, adv in sorted(lines[match].items()) if adv > 0 and li in bl[key]]
        pp_lines = [r for r in ls if r["text"].strip()]
        if len(pp_lines) != len(eng_idx):
            stats["count_differ"] += 1
            continue
        stats["shapes"] += 1
        for k in range(len(pp_lines) - 1):
            a, b = pp_lines[k], pp_lines[k + 1]
            ba, sza = bl[key][eng_idx[k]]
            bb, szb = bl[key][eng_idx[k + 1]]
            if sza != szb:
                stats["size_change"] += 1
                continue
            d_pp = ((float(b["top"]) + float(b["height"])) - (float(a["top"]) + float(a["height"]))) * 4.0 / 3.0
            d_pp_top = (float(b["top"]) - float(a["top"])) * 4.0 / 3.0
            d_eng = bb - ba
            rows.append(dict(name=name, shape=sid, line=a["line"], para_a=a["para"], para_b=b["para"], same_para=int(a["para"] == b["para"]),
                             sz=sza / 100.0, h_pp=round(float(a["height"]), 3), d_pp=round(d_pp, 3), d_pp_top=round(d_pp_top, 3), d_eng=round(d_eng, 3), diff=round(d_eng - d_pp, 3), diff_top=round(d_eng - d_pp_top, 3),
                             text=a["text"][:30]))
print(dict(stats))
if not rows:
    sys.exit("no pairs")
with open(out_csv, "w", newline="", encoding="utf-8") as fh:
    w = csv.DictWriter(fh, fieldnames=list(rows[0].keys()))
    w.writeheader()
    w.writerows(rows)
print(dict(stats), len(rows), "consecutive line pairs ->", out_csv)
