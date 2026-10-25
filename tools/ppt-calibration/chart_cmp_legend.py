"""Engine render vs PowerPoint export of the legend sweeps: the ink components of each legend, matched in order, engine minus PowerPoint in pixels.
usage (from the lab dir that holds chartsweep/): python -I chart_cmp_legend.py ENGINE_EXE legend1|legend2 CASE...   e.g. legend1 r_n3_A_s14 b_n3_A_s14 | legend2 line_nm0_s14_r
"""
import itertools, json, os, sys
import numpy as np
sys.path.insert(0, ".")
import chart_cmp_ink as C
import chart_ink_legend as L
from scipy import ndimage
from PIL import Image
S = C.S
exe = os.path.abspath(sys.argv[1])
which = sys.argv[2]
sel = sys.argv[3:]
os.makedirs("eng_lg", exist_ok=True)
if which == "legend1":
    res = L.res
    order = L.order
    def deck_slide(label):
        i = order.index(label)
        return (os.path.abspath("chartsweep/legend1_0.pptx"), i + 1) if i < 50 else (os.path.abspath("chartsweep/legend1_1.pptx"), i - 50 + 1)
    pp_png = L.png
else:
    res = json.load(open("chartsweep/legend2_results.json"))
    order = [f"{kind}_nm{int(nm)}_s{sz}_{pos}" for kind, nm, sz, pos in itertools.product(("col", "line", "scatter"), (False, True), (10, 14, 18), ("r", "b"))]
    def deck_slide(label):
        return os.path.abspath("chartsweep/legend2_0.pptx"), order.index(label) + 1
    def pp_png(label):
        return np.asarray(Image.open(f"chartsweep/png/legend2_0/slide{order.index(label)+1}.png").convert("RGB")).astype(np.int32)
for label in sel:
    deck, slide = deck_slide(label)
    en = C.run_engine(exe, deck, slide, os.path.abspath(f"eng_lg/{label}.png"))
    pp = pp_png(label)
    l, t, w, h = [float(v) for v in res[label]["legend"]["rect"].split()]
    x0, y0, x1, y1 = (24 + l) * S - 3, (24 + t) * S - 3, (24 + l + w) * S + 3, (24 + t + h) * S + 3
    cp = sorted(L.comps(pp, x0, y0, x1, y1), key=lambda c: (c[0], c[1]))
    ce = sorted(L.comps(en, x0, y0, x1, y1), key=lambda c: (c[0], c[1]))
    print(f"== {label}: legend rect {w:.2f}x{h:.2f}; comps PowerPoint {len(cp)} engine {len(ce)}")
    if len(cp) == len(ce):
        d = [(a[0]-b[0], a[1]-b[1], a[2]-b[2], a[3]-b[3]) for a, b in zip(ce, cp)]
        print("   engine-PowerPoint per comp (x0,y0,x1,y1) px:", d)
    else:
        print("   PowerPoint:", [c[:4] for c in cp])
        print("   engine    :", [c[:4] for c in ce])
