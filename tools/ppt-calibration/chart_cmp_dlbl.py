"""Engine render vs PowerPoint export of the data-label sweep (sweep_dlbl.py): per label, the dark-text ink box inside the label's own rectangle, engine minus PowerPoint (px).
usage: python -I cmp_dlbl.py ENGINE_EXE CASE...   (e.g. pos_col_s14 neg_col_s10 pos_bar_s10 pos_line_s14 multi3_col)"""
import itertools, json, os, sys
import numpy as np
from PIL import Image
sys.path.insert(0, ".")
import chart_cmp_ink as C
S = C.S
exe = os.path.abspath(sys.argv[1])
res = json.load(open("chartsweep/dlbl1_results.json"))
order = []
for kind, sz in itertools.product(("col", "bar", "line"), (8, 10, 14, 20)):
    order += [f"pos_{kind}_s{sz}", f"neg_{kind}_s{sz}"]
for kind in ("col", "bar"):
    for n in (2, 3):
        order.append(f"multi{n}_{kind}")
deck = os.path.abspath("chartsweep/dlbl1_0.pptx")
os.makedirs("eng_dl", exist_ok=True)

def rects(label):
    out = {}
    for part in res[label]["dlbl"]["rects"].split("; "):
        k, v = part.split(": ")
        out[k] = [float(x) for x in v.split()]
    return out

def ink(img, l, t, w, h):
    x0, y0, x1, y1 = (24 + l) * S - 2, (24 + t) * S - 2, (24 + l + w) * S + 2, (24 + t + h) * S + 2
    reg = img[int(y0):int(y1), int(x0):int(x1)]
    m = reg.max(axis=2) < 120
    ys, xs = np.where(m)
    if len(xs) < 3:
        return None
    return (xs.min() + int(x0), ys.min() + int(y0), xs.max() + 1 + int(x0), ys.max() + 1 + int(y0))

for label in sys.argv[2:]:
    n = order.index(label) + 1
    en = C.run_engine(exe, deck, n, os.path.abspath(f"eng_dl/{label}.png"))
    pp = np.asarray(Image.open(f"chartsweep/png/dlbl1_0/slide{n}.png").convert("RGB")).astype(np.int32)
    diffs = []
    for k, (l, t, w, h) in rects(label).items():
        a, b = ink(en, l, t, w, h), ink(pp, l, t, w, h)
        if a is None or b is None:
            diffs.append((k, "none", a is None, b is None)); continue
        diffs.append((k, tuple(int(x - y) for x, y in zip(a, b))))
    print(label, diffs)
