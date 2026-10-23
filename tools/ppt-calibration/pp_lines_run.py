"""Read PowerPoint's per-line text layout for every corpus deck that has ground truth (pp_lines_batch.ps1, in batches, with a watchdog).

usage: python -I pp_lines_run.py [OUT_DIR=pp_lines] [BATCH=12]
Decks are COPIED into deck_copies/ (next to this script) first and the copies are what PowerPoint opens (read-only, hidden). A batch that hangs is killed (PowerPoint
and the shell) and its decks are retried one by one. Prints which decks produced a CSV and which did not.
"""
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import corpus_points  # noqa: E402

out_dir = os.path.join(HERE, sys.argv[1] if len(sys.argv) > 1 else "pp_lines")
batch = int(sys.argv[2]) if len(sys.argv) > 2 else 12
copies = os.path.join(HERE, "deck_copies")
os.makedirs(out_dir, exist_ok=True)
os.makedirs(copies, exist_ok=True)
PS1 = os.path.join(HERE, "pp_lines_batch.ps1")

decks = sorted({src for _name, src, _n in corpus_points.points()})
print(len(decks), "decks with ground truth", flush=True)
local = []
for src in decks:
    dst = os.path.join(copies, os.path.basename(src))
    if not os.path.exists(dst):
        shutil.copy2(src, dst)
    local.append(dst)


def stem(path):
    return os.path.splitext(os.path.basename(path))[0]


def kill_powerpoint():
    subprocess.run(["taskkill", "/F", "/IM", "POWERPNT.EXE"], capture_output=True)
    time.sleep(2)


def wait_for_exit(limit=90):
    t0 = time.time()
    while time.time() - t0 < limit:
        out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq POWERPNT.EXE"], capture_output=True, text=True).stdout
        if "POWERPNT" not in out.upper():
            return
        time.sleep(2)
    kill_powerpoint()


def run_batch(paths, timeout):
    wait_for_exit()
    lf = os.path.join(HERE, "pp_lines_list.txt")
    open(lf, "w", encoding="utf-8").write("\n".join(paths) + "\n")
    try:
        p = subprocess.run(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", PS1, "-ListFile", lf, "-OutDir", out_dir],
                           capture_output=True, text=True, timeout=timeout)
        for line in p.stdout.splitlines():
            if line.startswith("FAIL"):
                print(line[:200], flush=True)
        if p.returncode != 0:
            print("powershell exit", p.returncode, (p.stderr or "")[:200].replace("\n", " "), flush=True)
    except subprocess.TimeoutExpired:
        print("TIMEOUT on a batch starting", stem(paths[0]), "-- killing PowerPoint", flush=True)
        kill_powerpoint()


t0 = time.time()
todo = [p for p in local if not os.path.exists(os.path.join(out_dir, stem(p) + ".csv"))]
for i in range(0, len(todo), batch):
    chunk = todo[i:i + batch]
    run_batch(chunk, timeout=1500)
    print(f"  .. {min(i + batch, len(todo))}/{len(todo)}  {time.time() - t0:.0f}s", flush=True)
missing = [p for p in local if not os.path.exists(os.path.join(out_dir, stem(p) + ".csv"))]
print(len(missing), "decks without a CSV after the batches; retrying one by one", flush=True)
for p in missing:
    run_batch([p], timeout=600)
missing = [p for p in local if not os.path.exists(os.path.join(out_dir, stem(p) + ".csv"))]
print("DONE; still missing:", [stem(p) for p in missing], f"({time.time() - t0:.0f}s)", flush=True)
wait_for_exit()
