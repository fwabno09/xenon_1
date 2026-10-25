"""Engine render vs PowerPoint export of the title sweep (sweep_chart_title.py): the title's ink box and its line count, engine minus PowerPoint in pixels.
usage (from the lab dir that holds chartsweep/): python -I chart_cmp_title.py ENGINE_EXE CASE...   e.g. W480_s18_t3 W300_s14_t8
"""
import itertools, json, os, sys
import numpy as np
sys.path.insert(0, ".")
import chart_cmp_ink as C
from PIL import Image
S = C.S
exe = os.path.abspath(sys.argv[1])
sel = sys.argv[2:]
res = json.load(open("chartsweep/title1_results.json"))
texts = {"t1": "Sales", "t3": "Quarterly Sales Report", "t8": "x", "t16": "x"}
order = [f"W{W}_s{sz}_{tk}" for W, sz, tk in itertools.product((300, 480, 700), (12, 14, 18, 20, 24, 28), texts)]
os.makedirs("eng_ti", exist_ok=True)
for label in sel:
    i = order.index(label)
    deck, slide = (os.path.abspath("chartsweep/title1_0.pptx"), i + 1) if i < 50 else (os.path.abspath("chartsweep/title1_1.pptx"), i - 50 + 1)
    pp = np.asarray(Image.open(f"chartsweep/png/{'title1_0' if i < 50 else 'title1_1'}/slide{slide}.png").convert("RGB")).astype(np.int32)
    en = C.run_engine(exe, deck, slide, os.path.abspath(f"eng_ti/{label}.png"))
    l, t, w, h = [float(v) for v in res[label]["title"]["rect"].split()]
    box = ((24 + l) * S - 8, (24 + t) * S - 8, (24 + l + w) * S + 8, (24 + t + h) * S + 8)
    bp, be = C.ink_box(pp, box), C.ink_box(en, box)
    ry_p, _, _ = C.rows_runs(pp, box)
    ry_e, _, _ = C.rows_runs(en, box)
    print(f"{label}: title rect {w:.2f}x{h:.2f} | ink PowerPoint {tuple(int(v) for v in bp)} engine {tuple(int(v) for v in be)} | diff {tuple(int(a-b) for a, b in zip(be, bp))} | line rows PowerPoint {len(ry_p)} engine {len(ry_e)}")
