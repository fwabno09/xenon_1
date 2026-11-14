"""Render ground-truth slide points through LibreOffice and score them with the corpus metric (sigma-2 blur mean abs diff against PowerPoint's own export).

usage: python -I lo_run.py OUT_DIR [workers] [name_substring ...]

Every deck is converted once to OUT_DIR/pdf/<stem>.pdf with `soffice --headless --convert-to pdf` (hidden slides included, so page numbers are slide
numbers), and the wanted page is rasterised with PyMuPDF at the ground-truth PNG's own pixel size into OUT_DIR/png/<name>.png. Scores go to
OUT_DIR/lo_blur.csv (name, blur_abs); a point whose page is missing is listed in OUT_DIR/lo_missing.txt, not scored.
Validated against the figures reported earlier in this project: poi_45541_Footer_s8 5.325 and oxpt_PB001-Input2 4.559.
"""
import csv
import os
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import pymupdf
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fid2
import render_gt

SOFFICE = os.environ.get("XENON_SOFFICE", r"C:\Program Files\LibreOffice\program\soffice.exe")
FILTER = 'pdf:impress_pdf_Export:{"ExportHiddenSlides":{"type":"boolean","value":"true"}}'

out = os.path.abspath(sys.argv[1])
workers = int(sys.argv[2]) if len(sys.argv) > 2 else 4
only = sys.argv[3:]
os.makedirs(os.path.join(out, "pdf"), exist_ok=True)
os.makedirs(os.path.join(out, "png"), exist_ok=True)
os.makedirs(os.path.join(out, "profiles"), exist_ok=True)

jobs = render_gt.jobs()
if only:
    jobs = [j for j in jobs if any(s in j[0] for s in only)]
decks = {}
for name, src, n in jobs:
    decks.setdefault(src, []).append((name, n))
print("points", len(jobs), "decks", len(decks), flush=True)

slot = threading.local()
slots = []
slots_lock = threading.Lock()


def profile():
    with slots_lock:
        if not hasattr(slot, "i"):
            slot.i = len(slots)
            slots.append(slot.i)
    return os.path.join(out, "profiles", "p%d" % slot.i)


def convert(src):
    stem = fid2.to_stem(src)
    pdf = os.path.join(out, "pdf", stem + ".pdf")
    if os.path.exists(pdf) and os.path.getsize(pdf) > 0:
        return pdf
    prof = profile()
    cmd = [SOFFICE, "-env:UserInstallation=file:///" + prof.replace("\\", "/"), "--headless", "--norestore", "--nolockcheck",
           "--convert-to", FILTER, "--outdir", os.path.join(out, "pdf"), src]
    try:
        subprocess.run(cmd, capture_output=True, timeout=300, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill", "/F", "/IM", "soffice.bin", "/FI", "WINDOWTITLE ne x"], capture_output=True)
        return None
    # LibreOffice names the PDF after the deck's file name (with any extra dots kept)
    base = os.path.splitext(os.path.basename(src))[0]
    cand = os.path.join(out, "pdf", base + ".pdf")
    if os.path.exists(cand):
        if cand != pdf:
            os.replace(cand, pdf)
        return pdf
    return None


t0 = time.time()
done = [0]
missing = []
rows = []
lock = threading.Lock()


def one_deck(item):
    src, pts = item
    pdf = convert(src)
    res = []
    if pdf is None:
        with lock:
            missing.extend((n, "no pdf") for n, _ in pts)
            done[0] += 1
        return
    try:
        doc = pymupdf.open(pdf)
    except Exception as e:  # noqa: BLE001
        with lock:
            missing.extend((n, "unreadable pdf: %s" % e) for n, _ in pts)
            done[0] += 1
        return
    for name, n in pts:
        gt_path = fid2.find_gt(name)
        if gt_path is None or n - 1 >= doc.page_count:
            with lock:
                missing.append((name, "page %d of %d" % (n, doc.page_count)))
            continue
        gt = Image.open(gt_path)
        w, h = gt.size
        page = doc[n - 1]
        pm = page.get_pixmap(matrix=pymupdf.Matrix(w / page.rect.width, h / page.rect.height), alpha=False)
        img = Image.frombytes("RGB", (pm.width, pm.height), pm.samples)
        if img.size != (w, h):
            img = img.resize((w, h), Image.BILINEAR)
        img.save(os.path.join(out, "png", name + ".png"))
        r = fid2.analyze(name, os.path.join(out, "png"))
        if r:
            res.append((name, r["blur_abs"]))
    doc.close()
    with lock:
        rows.extend(res)
        done[0] += 1
        if done[0] % 10 == 0:
            print("  .. %d/%d decks  %ds" % (done[0], len(decks), time.time() - t0), flush=True)


with ThreadPoolExecutor(max_workers=workers) as ex:
    list(ex.map(one_deck, decks.items()))

rows.sort()
with open(os.path.join(out, "lo_blur.csv"), "w", newline="", encoding="utf-8") as f:
    wr = csv.writer(f)
    wr.writerow(["name", "blur_abs"])
    for n, v in rows:
        wr.writerow([n, "%.4f" % v])
with open(os.path.join(out, "lo_missing.txt"), "w", encoding="utf-8") as f:
    for n, why in sorted(missing):
        f.write("%s\t%s\n" % (n, why))
print("scored", len(rows), "missing", len(missing), "total %.3f" % sum(v for _, v in rows), "in %ds" % (time.time() - t0), flush=True)
