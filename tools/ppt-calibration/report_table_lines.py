"""Table-cell text: PowerPoint's per-line bounds (pp_table_lines.ps1, one CSV per deck; BoundLeft/BoundTop are relative to the CELL) against the engine's runs (the
`TBL|` lines of the measuring eprintln! in the README, one file per point, absolute slide EMU): line counts (blank PowerPoint lines left out), left edges, the step
between consecutive same-size lines, and the baseline against the line's centre, by size (a constant means the vertical placement agrees).

usage: python -I report_table_lines.py PP_DIR ENGINE_DIR POINTS.txt [POINT_NAME ...]"""
import collections, csv, os, statistics, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import corpus_points  # noqa: E402
EMU = 12700.0
jobs = {n: (src, k) for n, src, k in corpus_points.points()}
PP_DIR, ENG_DIR, POINTS = sys.argv[1:4]
names = sys.argv[4:] or [l.strip() for l in open(POINTS) if l.strip()]
tot = collections.Counter(); vert = collections.defaultdict(list); pitch = []
for name in names:
    src, k = jobs[name]
    stem = os.path.splitext(os.path.basename(src))[0]
    try:
        rows = [r for r in csv.DictReader(open(os.path.join(PP_DIR, stem + ".csv"), encoding="utf-8-sig")) if r["slide"] == str(k)]
        eng_lines = [l.strip().split("|") for l in open(os.path.join(ENG_DIR, name + ".txt"), encoding="ascii") if l.startswith("TBL|")]
    except FileNotFoundError:
        continue
    pp = collections.OrderedDict()
    for r in rows:
        pp.setdefault((r["frame"], r["row"], r["col"]), dict(cell=(float(r["cellL"]), float(r["cellT"])), lines=[]))["lines"].append(
            dict(i=int(r["line"]), left=float(r["left"]), top=float(r["top"]), width=float(r["width"]), height=float(r["height"]), text=r["text"]))
    eng = collections.defaultdict(lambda: collections.OrderedDict())
    for p in eng_lines:
        row, col, li, sz, left, base, adv, x0, y0, x1, y1 = (int(v) for v in p[1:12])
        d = eng[(row, col)].setdefault(li, dict(sz=sz, left=left, base=base, adv=0, cell=(x0 / EMU, y0 / EMU)))
        d["adv"] += adv
    for (fr, r_, c_), cell in pp.items():
        e = eng.get((int(r_), int(c_)))
        if not e: tot["no engine cell"] += 1; continue
        el = list(e.values()); pl = [l for l in cell["lines"] if l["text"].strip()]
        if abs(el[0]["cell"][0] - cell["cell"][0]) > 3 or abs(el[0]["cell"][1] - cell["cell"][1]) > 3:
            tot["cell box differs"] += 1; continue   # a different table, or row heights differ
        tot["cells"] += 1
        if len(el) != len(pl):
            tot["line count differs"] += 1
            print(f"{name} r{r_} c{c_}: PP {len(pl)} lines {[l['text'].strip()[:14] for l in pl]} engine {len(el)}")
            continue
        for a in range(len(pl) - 1):
            if el[a]["sz"] == el[a + 1]["sz"]:
                pitch.append(((el[a + 1]["base"] - el[a]["base"]) / EMU - (pl[a + 1]["top"] - pl[a]["top"]), name, r_, c_, el[a]["sz"] / 100))
        for p_, e_ in zip(pl, el):
            tot["lines"] += 1
            dl = (e_["left"] / EMU - e_["cell"][0]) - p_["left"]
            tot["left_ok(0.3pt)"] += abs(dl) <= 0.3
            vert[e_["sz"]].append((e_["base"] / EMU - e_["cell"][1]) - (p_["top"] + p_["height"] / 2))
            if abs(dl) > 1.0 and tot["shown"] < 25:
                tot["shown"] += 1
                print(f"{name} r{r_} c{c_} line {p_['i']} left PP {p_['left']:.2f} eng {e_['left'] / EMU - e_['cell'][0]:.2f} ({dl:+.2f})  '{p_['text'].strip()[:22]}'")
print(dict(tot))
print("baseline minus PowerPoint's line centre by size (constant = agreeing vertical placement):")
for sz, v in sorted(vert.items()):
    print(f"  {sz / 100:5.1f} pt  n {len(v):4d}  mean {statistics.mean(v):7.2f}  sd {statistics.pstdev(v):5.2f}  min {min(v):7.2f}  max {max(v):7.2f}")
bins = collections.Counter(round(p[0] * 2) / 2 for p in pitch)
print("pitch error (engine baseline step - PowerPoint top step), same-size consecutive lines:", sorted(bins.items()))
