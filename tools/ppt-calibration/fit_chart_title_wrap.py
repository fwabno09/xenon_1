import os
import json, re, subprocess, sys
import numpy as np
res = json.load(open("chartsweep/title1_results.json"))
FONT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "xenon-core", "assets", "fonts", "carlito", "Carlito-Bold.ttf").replace(chr(92), "/")
TEXTS = {
    "t1": "Sales",
    "t3": "Quarterly Sales Report",
    "t8": "Quarterly Sales Report for the Northern Region and Western Division 2012",
    "t16": "Quarterly Sales Report for the Northern Region and Western Division of the Company in the Fiscal Year 2012 with Projections for the Following Period",
}
# units width of every contiguous word range, once
cache = {}
def widths_for(text):
    if text in cache: return cache[text]
    words = text.split()
    ranges = [(i, j) for i in range(len(words)) for j in range(i + 1, len(words) + 1)]
    inp = "\n".join(FONT + "\t" + " ".join(words[i:j]) for i, j in ranges) + "\n"
    out = subprocess.run(["./text_width.exe"], input=inp, capture_output=True, text=True).stdout.split()
    cache[text] = {r: int(v) for r, v in zip(ranges, out)}
    return cache[text]
def wrap(text, sz, L):
    words = text.split(); W = widths_for(text)
    lines, i = [], 0
    while i < len(words):
        j = i + 1
        while j < len(words) and W[(i, j + 1)] * sz / 2048 <= L:
            j += 1
        lines.append((i, j)); i = j
    return lines, [W[r] * sz / 2048 for r in lines]
rows = []
for lab, d in res.items():
    m = re.match(r"W(\d+)_s(\d+)_(t\d+)", lab)
    W, sz, tk = int(m.group(1)), int(m.group(2)), m.group(3)
    l, t, w, h = [float(x) for x in d["title"]["rect"].split()]
    rows.append((W, sz, tk, w, round((h - 3.0) / (1.2207 * sz))))
for Wc in (300, 480, 700):
    lo, hi = 0.0, 1e9
    bad = 0
    for (W, sz, tk, w, n) in rows:
        if W != Wc: continue
        ok = []
        for L in np.arange(100, Wc, 0.25):
            ls, ws = wrap(TEXTS[tk], sz, L)
            if len(ls) == n and abs(max(ws) + 6.0 - w) < 0.2:
                ok.append(L)
        if not ok:
            bad += 1
            print(f"  W{Wc} s{sz} {tk}: NO L reproduces ({n} lines, width {w})")
            continue
        if min(ok) > 101 or max(ok) < Wc - 1:   # informative
            lo = max(lo, min(ok)); hi = min(hi, max(ok))
    print(f"=== W{Wc}: feasible text-width limit L in [{lo:.2f}, {hi:.2f}]   rect-width limit = L + 6 in [{lo + 6:.2f}, {hi + 6:.2f}]   ratio of W: {lo / Wc:.4f}..{hi / Wc:.4f}   bad {bad}")
