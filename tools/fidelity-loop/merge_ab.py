"""Fold an ab_fast.sh report into a baseline CSV.  usage: python -I merge_ab.py BASE.csv ABF.log OUT.csv"""
import csv, re, sys
base_csv, log, out = sys.argv[1:4]
rows = {r["name"]: r["blur"] for r in csv.DictReader(open(base_csv, encoding="utf-8-sig"))}
n = 0
for line in open(log, encoding="utf-8"):
    m = re.match(r"\s+(\S+)\s+([0-9.]+)\s+->\s+([0-9.]+)\s+[+-][0-9.]+\s*$", line)
    if m:
        rows[m.group(1)] = m.group(3); n += 1
with open(out, "w", newline="") as f:
    w = csv.writer(f); w.writerow(["name", "blur"])
    for k, v in sorted(rows.items(), key=lambda kv: -float(kv[1])):
        w.writerow([k, v])
print("merged", n, "changed slides; total %.4f" % sum(float(v) for v in rows.values()))
