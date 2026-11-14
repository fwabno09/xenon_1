"""EXPERIMENT: merge adjacent a:r runs whose formatting differs only by proofing attributes, into <out_dir>/<same relative path>, to estimate what cross-run kerning is worth.
usage: python -I merge_runs_experiment.py OUT_DIR"""
import io, os, re, sys, zipfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import render_gt
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
DROP = {"dirty", "err", "smtClean", "noProof", "lang", "altLang", "bmk", "spc_"}
R = re.compile(r"<a:r>(<a:rPr\b[^>]*?(?:/>|>.*?</a:rPr>))<a:t>([^<]*)</a:t></a:r>", re.S)

def norm_rpr(rpr):
    m = re.match(r"<a:rPr\b([^>]*?)(/?)>", rpr)
    attrs = dict(re.findall(r'([\w:]+)="([^"]*)"', m.group(1)))
    for k in list(attrs):
        if k in DROP:
            del attrs[k]
    inner = rpr[m.end():]
    if inner.endswith("</a:rPr>"):
        inner = inner[:-len("</a:rPr>")]
    return (tuple(sorted(attrs.items())), inner)

def merge_slide(x):
    n_merged = 0
    def merge_para(pm):
        nonlocal n_merged
        p = pm.group(0)
        runs = list(R.finditer(p))
        if len(runs) < 2:
            return p
        out = []; last = 0; i = 0
        while i < len(runs):
            j = i
            key = norm_rpr(runs[i].group(1))
            text = runs[i].group(2)
            while j + 1 < len(runs) and runs[j + 1].start() == runs[j].end() and norm_rpr(runs[j + 1].group(1)) == key:
                j += 1
                text += runs[j].group(2)
            out.append(p[last:runs[i].start()])
            if j > i:
                n_merged += j - i
                out.append("<a:r>%s<a:t>%s</a:t></a:r>" % (runs[i].group(1), text))
            else:
                out.append(runs[i].group(0))
            last = runs[j].end()
            i = j + 1
        out.append(p[last:])
        return "".join(out)
    x2 = re.sub(r"<a:p>.*?</a:p>", merge_para, x, flags=re.S)
    return x2, n_merged

decks = sorted(set(j[1] for j in render_gt.jobs()))
tot = 0; changed_decks = 0
for src in decks:
    rel = os.path.relpath(src, render_gt.TE)
    dst = os.path.join(OUT, rel)
    try:
        zin = zipfile.ZipFile(src)
    except Exception:
        continue
    new_parts = {}
    n_deck = 0
    for name in zin.namelist():
        if re.match(r"ppt/(slides|slideLayouts|slideMasters)/[^/]+\.xml$", name):
            s = zin.read(name).decode("utf-8", "replace")
            s2, n = merge_slide(s)
            if n:
                new_parts[name] = s2.encode("utf-8"); n_deck += n
    if not n_deck:
        continue
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as zo:
        for it in zin.infolist():
            zo.writestr(it, new_parts.get(it.filename, zin.read(it.filename)))
    tot += n_deck; changed_decks += 1
print("merged runs:", tot, "in", changed_decks, "decks of", len(decks))
