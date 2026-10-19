"""Join the calibration decks' exact engine baselines (xenon_dump2.exe) with PowerPoint's own export of the same slides.

For every text box: ppem, the engine's exact baseline y, PowerPoint's baseline row G (bottom of flat stems), PowerPoint's
cap top (top of the same stems), -> calib_rows.csv. Then prints, per (style, size), the fractional baseline at which
PowerPoint's row steps up (theta) and the measured cap height against the hinted-table value.
"""
import csv
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

import numpy as np
from PIL import Image

D = os.path.dirname(os.path.abspath(__file__))
EXE = os.environ.get("XENON_DUMP_EXE", os.path.join(D, "xenon_dump.exe"))
CAL = os.path.join(D, "calib")
PP = os.path.join(D, "pp_calib")
SIZES_PT = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 44]
SETS = 3
BOXES = 8
meta = [l.strip().split(",") for l in open(os.path.join(CAL, "meta.csv"), encoding="utf-8")][1:]


def engine_baselines(deck, slide):
    env = dict(os.environ, XENON_BASELINE_DUMP="1")
    tmp = os.path.join(D, "rd_tmp", f"{os.path.basename(deck)}_{slide}.png")
    os.makedirs(os.path.dirname(tmp), exist_ok=True)
    p = subprocess.run([EXE, "render", deck, "--slide", str(slide), "--scale", "1.0", "-o", tmp], capture_output=True, env=env, timeout=300)
    recs = []
    for line in p.stderr.decode("utf8", "replace").splitlines():
        if line.startswith("BASELINE"):
            t = line.split()
            recs.append((int(t[1]), int(t[2]), float(t[3]), float(t[4]), float(t[5])))
    return recs


def stems(gt_rgb, bgc, y_lo, y_hi, ppem, minrun):
    """All long vertical runs of near-full ink in rows y_lo..y_hi: list of (top, bottom) sub-pixel edges."""
    lo = max(0, int(y_lo))
    hi = min(gt_rgb.shape[0], int(y_hi))
    sub = gt_rgb[lo:hi]
    d = np.abs(sub - bgc).mean(axis=2)
    if not (d > 30).any():
        return []
    full = np.percentile(d[d > 30], 95)
    cov = np.clip(d / full, 0, 1)
    out = []
    for c in range(cov.shape[1]):
        col = cov[:, c]
        on = col >= 0.85
        r = None
        for i in range(len(on) + 1):
            v = on[i] if i < len(on) else False
            if v and r is None:
                r = i
            if (not v) and r is not None:
                if i - r >= minrun:
                    top = lo + r - (col[r - 1] if r > 0 else 0.0)
                    bot = lo + i + (col[i] if i < len(col) else 0.0)
                    out.append((top, bot))
                r = None
    return out


def mode(vals):
    v = np.round(np.array(vals) * 4) / 4
    u, c = np.unique(v, return_counts=True)
    return float(u[np.argmax(c)]), int(c.max())


def one(job):
    key, face, bold, italic, deck, slide = job
    size_idx, _k = divmod(slide - 1, SETS)
    pt = SIZES_PT[size_idx]
    recs = engine_baselines(deck, slide)
    gp = os.path.join(PP, f"calib_{key}", f"slide{slide}.png")
    if len(recs) != BOXES or not os.path.exists(gp):
        return []
    gt = np.asarray(Image.open(gp).convert("RGB"), dtype=np.float64)
    bgc = gt[2, 2]
    rows = []
    ppem = round(pt * 96 / 72)
    for j, (li, sz, yl, top, yd) in enumerate(recs):
        minrun = max(4, int(0.35 * ppem))
        st = stems(gt, bgc, yd - 1.1 * ppem, yd + 3, ppem, minrun)
        bots = [b for (t, b) in st if yd - 2.0 <= b <= yd + 2.0]
        if len(bots) < 3:
            continue
        g_edge, nb = mode(bots)
        tops = [t for (t, b) in st if abs(b - g_edge) < 0.6 and t < g_edge - 0.3 * ppem]
        cap_top = mode(tops)[0] if tops else float("nan")
        rows.append((key, face, bold, italic, pt, ppem, slide, j, yd, g_edge, nb, cap_top))
    return rows


jobs = []
for key, face, bold, italic, n in meta:
    deck = os.path.join(CAL, f"calib_{key}.pptx")
    for slide in range(1, int(n) + 1):
        jobs.append((key, face, int(bold), int(italic), deck, slide))
out = []
with ThreadPoolExecutor(8) as ex:
    for r in ex.map(one, jobs):
        out.extend(r)
with open(os.path.join(D, "calib_rows.csv"), "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f)
    w.writerow(["key", "face", "bold", "italic", "pt", "ppem", "slide", "box", "y_dev", "g_edge", "nstems", "cap_top"])
    w.writerows(out)
print(len(out), "boxes")
