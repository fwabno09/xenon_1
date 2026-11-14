"""Xenon against LibreOffice, slide by slide, on the corpus metric (sigma-2 blur mean abs diff against PowerPoint's own export; lower is better).

usage: python -I lo_compare.py XENON.csv LO.csv [top_n]
XENON.csv has columns name,blur ; LO.csv has name,blur_abs (lo_run.py).
"""
import csv
import sys
from collections import defaultdict

xen = {}
for r in csv.DictReader(open(sys.argv[1], encoding="utf-8-sig")):
    xen[r["name"]] = float(r.get("blur") or r["blur_abs"])
lo = {}
for r in csv.DictReader(open(sys.argv[2], encoding="utf-8-sig")):
    lo[r["name"]] = float(r["blur_abs"])
top_n = int(sys.argv[3]) if len(sys.argv) > 3 else 25

common = sorted(set(xen) & set(lo))
only_xen = sorted(set(xen) - set(lo))
print("Xenon points %d, LibreOffice points %d, both %d, Xenon only (LibreOffice produced nothing for them) %d" % (len(xen), len(lo), len(common), len(only_xen)))

behind = [(n, xen[n], lo[n]) for n in common if xen[n] > lo[n]]
ahead = [(n, xen[n], lo[n]) for n in common if xen[n] < lo[n]]
tied = [n for n in common if xen[n] == lo[n]]
print("\nahead of LibreOffice (lower blur): %d   behind: %d   exactly equal: %d" % (len(ahead), len(behind), len(tied)))
print("margin: ahead by %.3f in all, behind by %.3f in all; over the %d common slides Xenon totals %.3f, LibreOffice %.3f" % (
    sum(l - x for _, x, l in ahead), sum(x - l for _, x, l in behind), len(common), sum(xen[n] for n in common), sum(lo[n] for n in common)))

print("\nbehind, by how far:")
for lim in (2.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01):
    k = [b for b in behind if b[1] - b[2] > lim]
    print("  by more than %5.2f: %4d slides (%.3f of margin)" % (lim, len(k), sum(x - l for _, x, l in k)))

fam = defaultdict(lambda: [0, 0, 0.0, 0.0])
def family(n):
    for p in ("gslides", "poi", "lo", "oxpt", "python-pptx", "keynote", "google"):
        if n.startswith(p + "_") or n.startswith(p + "-"):
            return p
    return n.split("_")[0]
for n in common:
    f = fam[family(n)]
    f[0] += 1
    if xen[n] > lo[n]:
        f[1] += 1
        f[2] += xen[n] - lo[n]
    f[3] += xen[n] - lo[n]
print("\nby family: slides, behind LibreOffice, margin behind, net (Xenon - LibreOffice, negative = Xenon ahead)")
for k, (c, b, m, net) in sorted(fam.items(), key=lambda kv: -kv[1][0]):
    print("  %-12s %5d slides  %4d behind  %7.3f behind-margin  net %+9.3f" % (k, c, b, m, net))

print("\nthe %d slides where LibreOffice is furthest ahead (Xenon, LibreOffice, margin):" % top_n)
for n, x, l in sorted(behind, key=lambda t: -(t[1] - t[2]))[:top_n]:
    print("  %-62s %7.3f %7.3f  %+7.3f" % (n, x, l, x - l))

decks = defaultdict(lambda: [0, 0])
def deck(n):
    import re
    m = re.match(r"^(.*)_s\d+$", n)
    return m.group(1) if m else n
for n in common:
    d = decks[deck(n)]
    d[0] += 1
    if xen[n] > lo[n]:
        d[1] += 1
print("\ndecks with at least one slide behind: %d of %d" % (sum(1 for v in decks.values() if v[1]), len(decks)))
