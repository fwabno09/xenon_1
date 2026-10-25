"""Run a list of synthetic chart cases through PowerPoint and return what its chart object model says about each.

    import chart_sweep as S
    res = S.run("title1", cases)          # cases: gen_chart_decks.py case dicts (label, kind, w, h, ...); <= 60 per deck, chunked here
    res["label"]["title"]["rect"]  -> "left top w h" (points)

Decks and CSVs land in chartsweep/. Refuses to run when PowerPoint is already up (chart_oracle.ps1's own guard)."""
import csv
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_chart_decks as G  # noqa: E402

OUT = os.path.join(HERE, "chartsweep")


def wait_for_no_powerpoint(limit=120):
    """A previous run's PowerPoint may still be shutting down; the oracle refuses to run beside any POWERPNT process."""
    t0 = time.time()
    while time.time() - t0 < limit:
        out = subprocess.run(["tasklist"], capture_output=True, text=True).stdout.lower()
        if "powerpnt.exe" not in out:
            return
        time.sleep(2)
    raise SystemExit("PowerPoint is still running")


def run(name, cases, chunk=50):
    os.makedirs(OUT, exist_ok=True)
    results = {}
    for ci, start in enumerate(range(0, len(cases), chunk)):
        part = cases[start:start + chunk]
        dname = f"{name}_{ci}"
        G.build(OUT, {"name": dname, "cases": part})
        in_csv = os.path.join(OUT, dname + "_in.csv")
        out_csv = os.path.join(OUT, dname + "_out.csv")
        wait_for_no_powerpoint()
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", os.path.join(HERE, "chart_oracle.ps1"),
                        "-InCsv", in_csv, "-OutCsv", out_csv], check=True, capture_output=True)
        for r in csv.DictReader(open(out_csv, encoding="utf-8")):
            results.setdefault(r["label"], {}).setdefault(r["part"], {})[r["k"]] = r["v"]
    json.dump(results, open(os.path.join(OUT, name + "_results.json"), "w"), indent=1)
    return results


def floats(s):
    return [float(t) for t in s.replace("min=", "").split()]


def rect(res, label, part):
    return floats(res[label][part]["rect"] if "rect" in res[label][part] else res[label][part]["inside"])
