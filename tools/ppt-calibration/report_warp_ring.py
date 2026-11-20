"""Read PowerPoint's RING WordArt warps (`textRingInside`, `textRingOutside`) off the exports of `gen_warp_decks.py OUT warp_cases_ring.json`.

usage: python -X utf8 -I report_warp_ring.py EXPORT_DIR CASES.json      (EXPORT_DIR holds slide1..N.png of the deck built from CASES.json; the frame sits at (130, 200) px)

Each case is a frame with a row of bold `I` bars (and `.` dots) wrapped round the ring. For every case this prints the band height at the centre (the ring's two guide paths are
the same ellipse, half-height `r = adj h / 200000`, one against the frame's top and one against its bottom: band = `h - 2 r`) and, for every bar away from the two side vertices,
where its top and bottom ends land on the two ellipses as fractions of the perimeter BY ARC LENGTH (`u_top`, `u_bottom`). What it found (rule 56 of docs/PROGRESS.md):

* the bars are evenly spaced along the arc, the first half of the line on the far arc and the second half coming back mirrored along the near one (`textRingOutside` the other way
  round);
* the line is its letters' ink from the first letter's left edge to the last letter's right edge, a leading or trailing space counting for its whole advance;
* PowerPoint spreads the line over the whole perimeter or over 48/49 of it, EACH PATH ON ITS OWN, with no rule in the frame's size or `adj` (`u_bottom / u_top` is one of 0.9799,
  1.0000, 1.0207: the letters lean by up to 2% of the perimeter).
"""
import json
import os
import sys
from collections import deque

import numpy as np
from PIL import Image

EXPORTS, CASES = sys.argv[1], json.load(open(sys.argv[2]))
FRAME_X, FRAME_Y = 130, 200


def components(mask):
    h, w = mask.shape
    seen = np.zeros_like(mask, bool)
    for y in range(h):
        for x in range(w):
            if mask[y, x] and not seen[y, x]:
                queue, points = deque([(y, x)]), []
                seen[y, x] = True
                while queue:
                    cy, cx = queue.popleft()
                    points.append((cy, cx))
                    for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        ny, nx = cy + dy, cx + dx
                        if 0 <= ny < h and 0 <= nx < w and mask[ny, nx] and not seen[ny, nx]:
                            seen[ny, nx] = True
                            queue.append((ny, nx))
                yield np.array(points)


def report(index, case):
    w, h = case["w"], case["h"]
    adj = min(max(case.get("adj", 60000), 50000), 99000) / 100000.0
    a, r = w / 2.0, adj * h / 2.0
    band = h - 2 * r
    theta = np.linspace(0, 2 * np.pi, 200001)
    arc = np.concatenate([[0], np.cumsum(np.hypot(np.diff(a - a * np.cos(theta)), np.diff(-r * np.sin(theta))))])

    def fraction(point, far):
        angle = np.arccos(np.clip((a - point[0]) / a, -1, 1))
        return np.interp(angle if far else 2 * np.pi - angle, theta, arc) / arc[-1]

    def on_ellipse(top, bottom, centre_y, far):
        dx, dy = bottom[0] - top[0], bottom[1] - top[1]
        px, py, qx, qy = (top[0] - a) / a, (top[1] - centre_y) / r, dx / a, dy / r
        qa, qb, qc = qx * qx + qy * qy, 2 * (px * qx + py * qy), px * px + py * py - 1
        disc = qb * qb - 4 * qa * qc
        if disc < 0:
            return None
        hits = [(top[0] + t * dx, top[1] + t * dy) for t in ((-qb - disc ** 0.5) / (2 * qa), (-qb + disc ** 0.5) / (2 * qa))]
        hits = [p for p in hits if (p[1] <= centre_y) == far]
        return hits[0] if hits else None

    image = np.asarray(Image.open(os.path.join(EXPORTS, f"slide{index}.png")).convert("L")).astype(int)
    pairs, centre_band = [], None
    for points in components(image < 128):
        ys, xs = points[:, 0] - FRAME_Y + 0.5, points[:, 1] - FRAME_X + 0.5
        height = ys.max() - ys.min()
        if band < 12 or not 0.7 * band < height < 1.6 * band:
            continue
        if abs(xs.mean() - a) < 0.08 * w and ys.mean() < h / 2:
            centre_band = height + 1
        upper = (ys < ys.min() + 0.35 * height) & (ys > ys.min() + 0.15 * height)
        lower = (ys > ys.max() - 0.35 * height) & (ys < ys.max() - 0.15 * height)
        if upper.sum() < 3 or lower.sum() < 3:
            continue
        top, bottom = (xs[upper].mean(), ys[upper].mean()), (xs[lower].mean(), ys[lower].mean())
        far = ys.mean() < h / 2
        top_end, bottom_end = on_ellipse(top, bottom, r, far), on_ellipse(top, bottom, h - r, far)
        if top_end is None or bottom_end is None:
            continue
        u_top, u_bottom = fraction(top_end, far), fraction(bottom_end, far)
        if 0.08 < u_top < 0.42 or 0.58 < u_top < 0.92:
            pairs.append((u_top, u_bottom))
    pairs.sort()
    ratios = [ub / ut for ut, ub in pairs]
    print("%-24s %4d x %-4d adj %5.0f  band at the centre %s (h - 2r = %.1f)  bars %2d  u_bottom/u_top %s  first u_top %s" % (
        case["name"], w, h, adj * 100000, "%.0f" % centre_band if centre_band else "  -", band, len(pairs),
        "%.4f" % np.mean(ratios) if ratios else "   -  ", " ".join("%.4f" % ut for ut, _ in pairs[:3])))


for i, case in enumerate(CASES, start=1):
    if case["prst"] in ("textRingInside", "textRingOutside") and os.path.exists(os.path.join(EXPORTS, f"slide{i}.png")):
        report(i, case)
