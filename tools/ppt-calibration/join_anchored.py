import csv, math, os, subprocess, collections
from concurrent.futures import ThreadPoolExecutor
import numpy as np
from PIL import Image
D = os.path.dirname(os.path.abspath(__file__))
EXE = os.environ.get("XENON_DUMP_EXE", os.path.join(D, "xenon_dump.exe"))
meta = list(csv.DictReader(open(os.path.join(D, "calib3", "meta3.csv"), encoding="utf-8")))
BOXES, SETS, PH, BASE_H = 8, 3, 24, 1000000
def engine(deck, slide):
    env = dict(os.environ, XENON_BASELINE_DUMP="1")
    tmp = os.path.join(D, "rd_tmp", f"c3_{os.path.basename(deck)}_{slide}.png")
    os.makedirs(os.path.dirname(tmp), exist_ok=True)
    p = subprocess.run([EXE, "render", deck, "--slide", str(slide), "--scale", "1.0", "-o", tmp], capture_output=True, env=env, timeout=300)
    return [tuple(float(x) for x in l.split()[3:6]) for l in p.stderr.decode("utf8", "replace").splitlines() if l.startswith("BASELINE")]
def stems_bottom(gt, bgc, y_dev, x0, x1, ppem):
    lo = max(0, int(y_dev) - int(1.1 * ppem)); hi = int(y_dev) + 6
    sub = gt[lo:hi, int(x0):int(x1)]
    d = np.abs(sub - bgc).mean(axis=2)
    if not (d > 30).any(): return None
    full = np.percentile(d[d > 30], 95); cov = np.clip(d / full, 0, 1)
    bots = []; minrun = max(4, int(0.35 * ppem))
    for c in range(cov.shape[1]):
        col = cov[:, c]; on = col >= 0.85; r = None
        for i in range(len(on) + 1):
            v = on[i] if i < len(on) else False
            if v and r is None: r = i
            if (not v) and r is not None:
                if i - r >= minrun:
                    b = lo + i + (col[i] if i < len(col) else 0.0)
                    if y_dev - 2.0 <= b <= y_dev + 2.0: bots.append(b)
                r = None
    if len(bots) < 3: return None
    v = np.round(np.array(bots) * 4) / 4
    u, c = np.unique(v, return_counts=True)
    return float(u[np.argmax(c)])
def one(m):
    key, slide, pt, anchor, lines, st = m["key"], int(m["slide"]), int(m["pt"]), m["anchor"], int(m["lines"]), int(m["set"])
    deck = os.path.join(D, "calib3", f"calib3_{key}.pptx")
    recs = engine(deck, slide)
    gp = os.path.join(D, "pp_calib3", f"calib3_{key}", f"slide{slide}.png")
    if len(recs) != BOXES * lines or not os.path.exists(gp): return []
    gt = np.asarray(Image.open(gp).convert("RGB"), dtype=np.float64); bgc = gt[2, 2]
    ppem = round(pt * 96 / 72); out = []
    for idx, (yl, top, yd) in enumerate(recs):
        box, ln = divmod(idx, lines)
        col = box % 4; x0 = (300000 + col * 2200000) / 9525.0
        g = stems_bottom(gt, bgc, yd, x0, x0 + 105, ppem)
        if g is None: continue
        phase = st * BOXES + box
        cy = (BASE_H + round(phase * 9525 / PH)) / 9525.0
        out.append((key, pt, anchor, lines, st, box, ln, top, cy, yd, g))
    return out
rows = []
with ThreadPoolExecutor(8) as ex:
    for r in ex.map(one, meta): rows.extend(r)
with open(os.path.join(D, "calib3_rows.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f); w.writerow(["key", "pt", "anchor", "lines", "set", "box", "line", "top", "cy", "y_dev", "g_edge"]); w.writerows(rows)
print(len(rows), "line measurements")
