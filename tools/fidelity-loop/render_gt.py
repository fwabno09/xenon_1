"""Render every ground-truth measurement point, enumerated from the GT tree.

The old corpus list did not survive the temp cleanup, so the authoritative
enumeration is now the export tree itself: one directory per fixture, one PNG
per exported slide. That is also the more honest source -- a measurement point
exists precisely when PowerPoint exported a slide for it.

Deck lookup has to tolerate the exporter's sanitising: `...id=5864.pptx` exports
to `..._id_5864`, so a name that does not resolve directly is matched against a
sanitised index of the real decks rather than silently dropped.

    python render_gt.py <xenon.exe> <out_dir> [workers]
"""
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2

TE = os.environ.get("XENON_TEST_EXAMPLES", os.path.join(fid2.ROOT, "Test_Examples"))


def deck_index():
    """{name: path} plus {sanitised name: path} for every deck in the corpus."""
    idx = {}
    for root, _dirs, files in os.walk(TE):
        for f in files:
            if f.lower().endswith((".pptx", ".pptm", ".potx", ".ppsx")):
                stem = fid2.to_stem(f)
                idx.setdefault(stem, os.path.join(root, f))
                san = re.sub(r"[=]", "_", stem)
                idx.setdefault(san, os.path.join(root, f))
    return idx


def jobs():
    idx = deck_index()
    out, unmatched = [], []
    for d in sorted(os.listdir(fid2.GT_ROOT)):
        gd = os.path.join(fid2.GT_ROOT, d)
        if not os.path.isdir(gd):
            continue
        src = idx.get(d)
        if src is None:
            unmatched.append(d)
            continue
        for f in sorted(os.listdir(gd)):
            m = re.match(r"^slide(\d+)\.png$", f)
            if not m:
                continue
            n = int(m.group(1))
            name = d if n == 1 else f"{d}_s{n}"
            out.append((name, src, n))
    if unmatched:
        print(f"note: {len(unmatched)} GT dir(s) have no deck: "
              f"{', '.join(unmatched[:4])}{' ...' if len(unmatched) > 4 else ''}",
              flush=True)
    return out


def main():
    binary, outdir = sys.argv[1:3]
    workers = int(sys.argv[3]) if len(sys.argv) > 3 else 4
    os.makedirs(outdir, exist_ok=True)
    t0 = time.time()
    js = jobs()
    print(f"rendering {len(js)} measurement points on {workers} workers", flush=True)

    def run(job):
        name, src, n = job
        dst = os.path.join(outdir, name + ".png")
        try:
            p = subprocess.run([binary, "render", src, "--slide", str(n),
                                "--scale", "1.0", "-o", dst],
                               capture_output=True, timeout=300)
        except subprocess.TimeoutExpired:
            return f"TIMEOUT {name}"
        # Only a PNG written by THIS run is evidence. A quarantined binary
        # leaves the previous one in place and would score as a pass.
        if p.returncode == 0 and os.path.exists(dst) and os.path.getmtime(dst) >= t0:
            return None
        err = (p.stderr or b"").decode("utf-8", "replace")[:110].replace("\n", " ")
        return f"FAIL {name} rc={p.returncode} {err}"

    ok = fail = 0
    with ThreadPoolExecutor(max_workers=workers) as ex:
        for i, msg in enumerate(ex.map(run, js), 1):
            if msg:
                fail += 1
                print(msg, flush=True)
            else:
                ok += 1
            if i % 100 == 0:
                print(f"  .. {i}/{len(js)}  {time.time() - t0:.0f}s", flush=True)
    print(f"DONE ok={ok} fail={fail} of {len(js)} in {time.time() - t0:.0f}s", flush=True)


if __name__ == "__main__":
    main()
