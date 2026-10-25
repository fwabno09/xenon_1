"""Engine render vs PowerPoint export of the text-position sweep (sweep_chart_textpos.py): axis-label ink rows and columns, engine minus PowerPoint in pixels.
usage (from the lab dir that holds chartsweep/): python -I chart_cmp_textpos.py ENGINE_EXE [CASE...]   e.g. col_s10_b0 bar_s14_b0
"""
import json, os, sys
import numpy as np
sys.path.insert(0, ".")
import chart_cmp_ink as C
import chart_ink_labels as L
S = C.S
exe = os.path.abspath(sys.argv[1])
deck = os.path.abspath("chartsweep/textpos1_0.pptx")
os.makedirs("eng_tp", exist_ok=True)
sel = sys.argv[2:] or ["col_s10_b0", "col_s20_b0", "bar_s14_b0", "line_s14_b0"]
for label in sel:
    n = L.order.index(label) + 1
    sz = int(label.split("_s")[1].split("_")[0])
    kind = label.split("_")[0]
    en = C.run_engine(exe, deck, n, os.path.abspath(f"eng_tp/{label}_new.png"))
    pp = L.png(label)
    l, t, w, h = L.inside(label)
    X0, Y0, X1, Y1 = (24 + l) * S, (24 + t) * S, (24 + l + w) * S, (24 + t + h) * S
    pad = 1.3 * sz * S
    # left strip: labels left of the plot
    left = (20 * S + 1, Y0 - pad, X0 - 1, Y1 + pad)
    below = (X0 - 4 * S, Y1 + 2, X1 + 4 * S, Y1 + 3.2 * sz * S)
    print(f"== {label}: plot (px) x {X0:.1f}..{X1:.1f} y {Y0:.1f}..{Y1:.1f}")
    for name, box in (("left strip", left), ("row below", below)):
        res = {}
        for tag, img in (("PowerPoint", pp), ("engine", en)):
            ry, m, (ox, oy) = C.rows_runs(img, box)
            cx = C.runs(m.any(axis=0))
            ib = C.ink_box(img, box)
            res[tag] = (ry, [(a + ox, b + ox) for a, b in cx], ib)
        (ryp, cxp, ibp), (rye, cxe, ibe) = res["PowerPoint"], res["engine"]
        print(f"  {name}: ink bbox PowerPoint {ibp} engine {ibe}")
        if len(ryp) == len(rye):
            print("    row runs (y0,y1) engine-PowerPoint:", [(a[0] - b[0], a[1] - b[1]) for a, b in zip(rye, ryp)])
        else:
            print("    row runs differ in count:", ryp, rye)
        if len(cxp) == len(cxe):
            print("    col runs (x0,x1) engine-PowerPoint:", [(a[0] - b[0], a[1] - b[1]) for a, b in zip(cxe, cxp)])
        else:
            print("    col runs differ in count:", len(cxp), len(cxe))
