import csv, re, statistics, sys, collections

CSV = sys.argv[1]
rows = []
with open(CSV, newline="", encoding="utf-8") as f:
    for r in csv.DictReader(f):
        rows.append((r["name"], float(r["blur_abs"])))

total = sum(v for _, v in rows)
print("slides", len(rows), "total %.3f" % total)
vals = sorted(v for _, v in rows)
print("under 0.5:", sum(1 for v in vals if v < 0.5), " under 1:", sum(1 for v in vals if v < 1))
print("median %.4f  mean %.4f  max %.3f" % (statistics.median(vals), statistics.mean(vals), vals[-1]))
worst = max(rows, key=lambda r: r[1])
print("worst", worst)


def family(n):
    for p in ("gslides", "poi", "lo", "oxpt"):
        if n.startswith(p + "_"):
            return p
    return "other"


def deck(n):
    # per-slide names end in _s<N> (slide 1 has no suffix)
    return re.sub(r"_s\d+$", "", n)


fam = collections.defaultdict(lambda: [0, 0.0])
for n, v in rows:
    fam[family(n)][0] += 1
    fam[family(n)][1] += v
for k, (c, t) in sorted(fam.items(), key=lambda kv: -kv[1][1]):
    print("family %-8s slides %5d  blur %8.2f  per slide %.3f" % (k, c, t, t / c))

decks = collections.defaultdict(lambda: [0, 0.0, 0.0])
for n, v in rows:
    d = decks[deck(n)]
    d[0] += 1
    d[1] += v
    d[2] = max(d[2], v)
print("decks", len(decks))
for k, (c, t, m) in sorted(decks.items(), key=lambda kv: -kv[1][1])[:45]:
    print("%-70s slides %4d  blur %8.2f  per %.2f  max %.2f" % (k, c, t, t / c, m))
