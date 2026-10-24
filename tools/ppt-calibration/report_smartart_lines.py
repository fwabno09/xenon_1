"""SmartArt text: PowerPoint's per-line node bounds (pp_smartart_lines.ps1, one CSV per deck, frame space, points) against the engine's runs (the `DSP|`
lines of the measuring eprintln! in the README, one file per point, frame EMU).

usage: python -I report_smartart_lines.py PP_DIR ENGINE_DIR POINTS.txt [POINT_NAME ...]
  PP_DIR/<deck>.csv   from pp_smartart_lines.ps1 (slide,frame,node,shL,shT,shW,shH,line,left,top,width,height,text)
  ENGINE_DIR/<point>.txt   the DSP| lines the engine printed for that point; POINTS.txt: one corpus point name per line (the SmartArt slides)
Matches each PowerPoint node to the engine's shape by extent (and one frame offset per diagram), then compares line counts, left edges, the step between
consecutive same-size lines (PowerPoint's top step against the engine's baseline step) and the baseline against the line's centre, by size. Nodes whose
text is turned (a line box narrower than 20 pt) are skipped: their frame is rotated."""
import collections, csv, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import corpus_points  # noqa: E402
EMU = 12700.0
jobs = {n: (src, k) for n, src, k in corpus_points.points()}
PP_DIR, ENG_DIR, POINTS = sys.argv[1:4]
names = sys.argv[4:] or [l.strip() for l in open(POINTS) if l.strip()]
def load_pp(stem, slide):
    p = os.path.join(PP_DIR, stem + ".csv")
    rows = [r for r in csv.DictReader(open(p, encoding="utf-8-sig")) if r["slide"] == str(slide)]
    nodes = collections.OrderedDict()
    for r in rows:
        key = (r["frame"], r["node"])
        n = nodes.setdefault(key, dict(sh=tuple(float(r[k]) for k in ("shL", "shT", "shW", "shH")), lines=[]))
        n["lines"].append(dict(i=int(r["line"]), left=float(r["left"]), top=float(r["top"]), width=float(r["width"]), height=float(r["height"]), text=r["text"]))
    return nodes
def load_eng(name):
    shapes = collections.OrderedDict()
    for ln in open(os.path.join(ENG_DIR, name + ".txt"), encoding="ascii"):
        p = ln.strip().split("|")
        if len(p) < 11 or p[0] != "DSP": continue
        ox, oy, ex, ey, li, sz, left, base, adv, ng = (int(v) for v in p[1:11])
        sh = shapes.setdefault((ox, oy, ex, ey), collections.OrderedDict())
        l = sh.setdefault(li, dict(sz=sz, left=left, base=base, adv=0))
        l["adv"] += adv
    return shapes
tot = collections.Counter()
vert = {}
pitch = []
for name in names:
    src, k = jobs[name]
    stem = os.path.splitext(os.path.basename(src))[0]
    try:
        pp = load_pp(stem, k); eng = load_eng(name)
    except FileNotFoundError:
        continue
    # frame offset: most common (shL - off_x, shT - off_y) over equal-extent pairs
    votes = collections.Counter()
    for (fr, nd), n in pp.items():
        for (ox, oy, ex, ey) in eng:
            if abs(ex / EMU - n["sh"][2]) < 0.6 and abs(ey / EMU - n["sh"][3]) < 0.6:
                votes[(fr, round(n["sh"][0] - ox / EMU, 0), round(n["sh"][1] - oy / EMU, 0))] += 1
    best = {}
    for (fr, dx, dy), c in votes.most_common():
        best.setdefault(fr, (dx, dy, c))
    for (fr, nd), n in pp.items():
        if fr not in best: tot["no frame"] += 1; continue
        dx, dy, _ = best[fr]
        cand = [(abs(ox / EMU + dx - n["sh"][0]) + abs(oy / EMU + dy - n["sh"][1]) + abs(ex / EMU - n["sh"][2]) + abs(ey / EMU - n["sh"][3]), key)
                for key in eng for (ox, oy, ex, ey) in [key]]
        if not cand: continue
        dist, key = min(cand)
        if dist > 2.0: tot["unmatched"] += 1; continue
        e = eng[key]
        plines = n["lines"]; elines = list(e.values())
        if all(l["width"] < 20 and l["height"] > 30 for l in plines) or all(l["width"] < 20 for l in plines):
            tot["rotated (skipped)"] += 1; continue
        tot["nodes"] += 1
        if len(plines) != len(elines):
            tot["line count differs"] += 1
            print(f"{name}  {fr} node {nd}: PP {len(plines)} lines {[l['text'].strip()[:18] for l in plines]}  engine {len(elines)}")
            continue
        for a in range(len(plines) - 1):
            if elines[a]["sz"] == elines[a + 1]["sz"]:
                dp = (elines[a + 1]["base"] - elines[a]["base"]) / EMU - (plines[a + 1]["top"] - plines[a]["top"])
                pitch.append((dp, name, fr, nd, a + 1, elines[a]["sz"] / 100, plines[a]["height"]))
        for pl, el in zip(plines, elines):
            tot["lines"] += 1
            dl = el["left"] / EMU - pl["left"]
            dw = el["adv"] / EMU - pl["width"]
            tot["left_ok(0.3pt)"] += abs(dl) <= 0.3
            tot["width_ok(0.3pt)"] += abs(dw) <= 0.3
            vert.setdefault(el["sz"], []).append(el["base"] / EMU - (pl["top"] + pl["height"] / 2))
            if abs(dl) > 1.0:
                print(f"{name}  {fr} node {nd} line {pl['i']} left PP {pl['left']:.2f} eng {el['left'] / EMU:.2f} ({dl:+.2f})  width PP {pl['width']:.2f} eng {el['adv'] / EMU:.2f} ({dw:+.2f})  '{pl['text'].strip()[:24]}'")
print(dict(tot))

import statistics
print("baseline minus the PowerPoint line's centre, by size (a constant means the vertical placement agrees):")
for sz, v in sorted(vert.items()):
    print(f"  {sz / 100:5.1f} pt  n {len(v):3d}  mean {statistics.mean(v):7.2f}  sd {statistics.pstdev(v):5.2f}  min {min(v):7.2f}  max {max(v):7.2f}")

import collections as _c
print("pitch (engine baseline step minus PowerPoint top step), same-size consecutive lines:")
bins = _c.Counter(round(p[0] * 2) / 2 for p in pitch)
print(sorted(bins.items()))
for p in sorted(pitch, key=lambda x: -abs(x[0]))[:14]:
    print(f"  {p[0]:+6.2f}  {p[1]}  {p[2]} node {p[3]} line {p[4]}->{p[4] + 1}  size {p[5]}  PP line height {p[6]}")
