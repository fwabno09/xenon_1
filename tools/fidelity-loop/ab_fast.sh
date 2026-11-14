#!/bin/bash
# usage: bash ab_fast.sh NAME BASE_RENDER_DIR BASE_CSV -- release-build wt_bul, render all 3,383 into all_NAME, byte-compare against BASE_RENDER_DIR, score only the differing PNGs, report
T="$(cd "$(dirname "$0")" && pwd)"            # this tools directory
B="${LOOP_DIR:-$PWD}"                          # scratch directory: builds, renders, logs
WT="${XENON_WT:-$(git -C "$T" rev-parse --show-toplevel)}"
NAME="$1"; BASE_DIR="$2"; BASE_CSV="$3"
cd "$WT" || exit 1
rm -f "$B/abf_$NAME.done"
cargo build --release -p xenon-cli > "$B/build_$NAME.log" 2>&1 || { echo "BUILD FAILED" > "$B/abf_$NAME.log"; touch "$B/abf_$NAME.done"; exit 1; }
cp target/release/xenon.exe "$B/xenon_$NAME.exe"
cd "$B"
rm -rf "all_$NAME"
python -I "$T/render_gt.py" "$B/xenon_$NAME.exe" "$B/all_$NAME" 8 > "render_$NAME.log" 2>&1
XENON_TOOLS="$T" python -I - "$NAME" "$BASE_DIR" "$BASE_CSV" > "abf_$NAME.log" 2>&1 <<'PY'
import csv, os, sys
sys.path.insert(0, os.environ["XENON_TOOLS"])
import fid2
name, base_dir, base_csv = sys.argv[1:4]
new_dir = "all_" + name
base = {r["name"]: float(r["blur"]) for r in csv.DictReader(open(base_csv, encoding="utf-8-sig"))}
names = sorted(f[:-4] for f in os.listdir(new_dir) if f.endswith(".png"))
changed = []
for n in names:
    a = open(os.path.join(new_dir, n + ".png"), "rb").read()
    p = os.path.join(base_dir, n + ".png")
    b = open(p, "rb").read() if os.path.exists(p) else None
    if a != b:
        changed.append(n)
print("rendered", len(names), "byte-identical", len(names) - len(changed), "changed", len(changed))
tot = 0.0
for n in changed:
    r = fid2.analyze(n, new_dir)
    after = r["blur_abs"] if r else float("nan")
    before = base.get(n, float("nan"))
    tot += after - before
    print("  %-60s %8.4f -> %8.4f  %+8.4f" % (n, before, after, after - before))
print("aggregate delta %+.4f   corpus %.3f -> %.3f" % (tot, sum(base.values()), sum(base.values()) + tot))
PY
touch "$B/abf_$NAME.done"
