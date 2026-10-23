"""Every distinct adjacent character pair inside a single <a:t> text of the corpus (slides, layouts, masters), with its count.

usage: python -I corpus_pairs.py OUT.csv         (OUT.csv: a_cp,b_cp,count, most frequent first)
The input for gen_pair_list.py; kerning never reaches across two runs, so a pair is only ever taken within one text.
"""
import collections
import csv
import glob
import os
import re
import sys
import zipfile
from xml.sax.saxutils import unescape

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "Test_Examples")
out = sys.argv[1]
pairs = collections.Counter()
RUN = re.compile(r"<a:r>(.*?)</a:r>", re.S)
T = re.compile(r"<a:t>(.*?)</a:t>", re.S)
n_files = 0
for path in sorted(glob.glob(os.path.join(ROOT, "**", "*.pptx"), recursive=True)):
    try:
        z = zipfile.ZipFile(path)
    except Exception:
        continue
    n_files += 1
    for name in z.namelist():
        if not (name.startswith("ppt/slides/slide") or name.startswith("ppt/slideLayouts/") or name.startswith("ppt/slideMasters/")) or not name.endswith(".xml"):
            continue
        try:
            xml = z.read(name).decode("utf-8", "replace")
        except Exception:
            continue
        for m in RUN.finditer(xml):
            body = m.group(1)
            t = T.search(body)
            if not t:
                continue
            text = unescape(t.group(1))
            for a, b in zip(text, text[1:]):
                pairs[(a, b)] += 1
print(n_files, "decks;", len(pairs), "distinct pairs;", sum(pairs.values()), "pair occurrences")
with open(out, "w", newline="", encoding="utf-8") as fh:
    w = csv.writer(fh)
    w.writerow(["a_cp", "b_cp", "count"])
    for (a, b), c in pairs.most_common():
        w.writerow([ord(a), ord(b), c])
