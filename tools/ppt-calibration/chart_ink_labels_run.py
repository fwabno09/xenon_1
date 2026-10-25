"""Where PowerPoint draws the axis labels against the plot's inside rectangle, over the whole text-position sweep (the numbers behind chart_layout::left_label_gap and baseline_below_plot)."""
import sys
sys.path.insert(0, ".")
import chart_ink_labels as L
import numpy as np
S = L.S
out = {}
for kind in ("col", "line", "bar"):
    for sz in (8, 10, 14, 20):
        for bold in (False, True):
            label = f"{kind}_s{sz}_b{int(bold)}"
            l, t, w, h = L.inside(label)
            img = L.png(label)
            if kind in ("col", "line"):
                x0, x1 = 21 * S, (24 + l) * S - 1
                y0, y1 = (24 + t) * S - 12, (24 + t + h) * S + 12
                cs = [c for c in L.comps(img, x0, y0, x1, y1) if (c[2]-c[0]) < 3*sz]
                right = max(c[2] for c in cs)
                diffs = []
                for k in range(6):
                    yk = t + h - k * h / 5
                    band = [c for c in cs if abs(L.pt((c[1]+c[3])/2) - yk) < 0.9 * sz]
                    if band:
                        cy = (min(c[1] for c in band) + max(c[3] for c in band)) / 2
                        diffs.append(L.pt(cy) - yk)
                vr = L.pt(right) - l
                y0, y1 = (24 + t + h) * S + 1, (24 + t + h) * S + 4 * sz * S
                x0, x1 = (24 + l) * S, (24 + l + w) * S
                cs2 = L.comps(img, x0, y0, x1, y1)
                top = min(c[1] for c in cs2); bot = max(c[3] for c in cs2)
                print(f"{label:12s} value labels: ink right - inside.left {vr:+6.2f} pt ({vr/sz:+.3f} em), digit centre - gridline {np.mean(diffs):+5.2f} pt ({np.mean(diffs)/sz:+.3f} em) | category labels: ink top {L.pt(top)-(t+h):+6.2f} ({(L.pt(top)-(t+h))/sz:+.3f} em), baseline {L.pt(bot)-(t+h):+6.2f} pt ({(L.pt(bot)-(t+h))/sz:+.3f} em)")
            else:
                x0, x1 = 21 * S, (24 + l) * S - 1
                y0, y1 = (24 + t) * S, (24 + t + h) * S
                cs = [c for c in L.comps(img, x0, y0, x1, y1) if (c[2]-c[0]) < 3*sz]
                right = max(c[2] for c in cs)
                cr = L.pt(right) - l
                y0, y1 = (24 + t + h) * S + 1, (24 + t + h) * S + 4 * sz * S
                x0, x1 = (24 + l) * S - 20, (24 + l + w) * S + 20
                cs2 = L.comps(img, x0, y0, x1, y1)
                top = min(c[1] for c in cs2); bot = max(c[3] for c in cs2)
                print(f"{label:12s} category labels: ink right - inside.left {cr:+6.2f} pt ({cr/sz:+.3f} em) | value labels: ink top {L.pt(top)-(t+h):+6.2f} ({(L.pt(top)-(t+h))/sz:+.3f} em), baseline {L.pt(bot)-(t+h):+6.2f} pt ({(L.pt(bot)-(t+h))/sz:+.3f} em)")
