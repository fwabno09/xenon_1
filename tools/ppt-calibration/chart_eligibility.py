"""Why each chart slide of the corpus is or is not covered by the exact automatic layout (a Python mirror of RawChart::auto_layout + chart_exact_layout).
usage: python -I chart_eligibility.py BLUR.csv"""
import csv, posixpath, re, sys, zipfile
sys.path.insert(0, "fleet2")
import render_gt
blur = {r["name"]: float(r["blur_abs"]) for r in csv.DictReader(open(sys.argv[1], encoding="utf-8-sig"))}
jobs = {n: (src, k) for n, src, k in render_gt.jobs()}
def rels_of(z, part):
    d, b = posixpath.split(part)
    try: x = z.read(posixpath.join(d, "_rels", b + ".rels")).decode("utf-8", "replace")
    except KeyError: return {}
    out = {}
    for m in re.finditer(r"<Relationship [^>]*>", x):
        tag = m.group(0)
        i = re.search(r'Id="([^"]+)"', tag); t = re.search(r'Target="([^"]+)"', tag); ty = re.search(r'Type="([^"]+)"', tag)
        if i and t and ty:
            out[i.group(1)] = (ty.group(1).rsplit("/", 1)[-1], t.group(1))
    return out
cache = {}
def deck(src):
    if src not in cache:
        z = zipfile.ZipFile(src)
        pres = z.read("ppt/presentation.xml").decode("utf-8", "replace")
        r = rels_of(z, "ppt/presentation.xml")
        order = []
        for m in re.finditer(r'<p:sldId [^>]*r:id="([^"]+)"', pres):
            if m.group(1) in r:
                t = r[m.group(1)][1]
                order.append(t.lstrip("/") if t.startswith("/") else posixpath.normpath(posixpath.join("ppt", t)))
        cache[src] = (z, order)
    return cache[src]
rows = []
for name, (src, n) in jobs.items():
    if name not in blur: continue
    try: z, order = deck(src)
    except Exception: continue
    if not (0 < n <= len(order)): continue
    part = order[n - 1]
    for ty, tgt in rels_of(z, part).values():
        if ty != "chart": continue
        cp = tgt.lstrip("/") if tgt.startswith("/") else posixpath.normpath(posixpath.join(posixpath.dirname(part), tgt))
        try: c = z.read(cp).decode("utf-8", "replace")
        except KeyError: continue
        why = []
        kinds = re.findall(r"<c:(bar3DChart|barChart|lineChart|scatterChart|pieChart|pie3DChart|radarChart|areaChart|doughnutChart|bubbleChart|stockChart|surfaceChart|ofPieChart|line3DChart|area3DChart)>", c)
        if len(kinds) != 1: why.append("kinds=" + "+".join(kinds))
        elif kinds[0] not in ("barChart", "lineChart"): why.append(kinds[0])
        if kinds and kinds[0] == "barChart":
            m = re.search(r'<c:barDir val="(\w+)"', c)
        ncat = len(re.findall(r"<c:catAx>", c)); nval = len(re.findall(r"<c:valAx>", c))
        if ncat != 1 or nval != 1: why.append(f"axes cat{ncat}/val{nval}")
        for ax in re.findall(r"<c:(?:catAx|valAx)>.*?</c:(?:catAx|valAx)>", c, re.S):
            tag = re.match(r"<c:(\w+)>", ax).group(1)
            if re.search(r'<c:delete val="(1|true)"', ax): why.append(tag + " deleted")
            if "<c:title>" in ax: why.append(tag + " titled")
            m = re.search(r'<c:tickLblPos val="(\w+)"', ax)
            if m and m.group(1) != "nextTo": why.append(tag + " tickLblPos=" + m.group(1))
            m = re.search(r'<c:crosses val="(\w+)"', ax)
            if m and m.group(1) != "autoZero": why.append(tag + " crosses=" + m.group(1))
            if "<c:crossesAt" in ax: why.append(tag + " crossesAt")
            if re.search(r'<c:orientation val="maxMin"', ax): why.append(tag + " reversed")
            if "<c:dispUnits" in ax: why.append(tag + " dispUnits")
        if "<c:dTable" in c: why.append("dTable")
        for tag in ("plotArea", "title", "legend"):
            m = re.search(r"<c:%s>.*?</c:%s>" % (tag, tag), c, re.S)
            if m:
                head = m.group(0) if tag != "plotArea" else m.group(0).split("<c:barChart")[0].split("<c:lineChart")[0]
                if "<c:manualLayout>" in head: why.append(tag + " manual")
                if re.search(r'<c:overlay val="(1|true)"', m.group(0)) and tag != "plotArea": why.append(tag + " overlay")
        m = re.search(r'<c:legendPos val="(\w+)"', c)
        if m and m.group(1) == "tr": why.append("legend corner")
        negs = []
        for blk in re.findall(r"<c:val>.*?</c:val>", c, re.S):
            for x in re.findall(r"<c:v>([^<]*)</c:v>", blk):
                try:
                    negs.append(float(x) < 0)
                except ValueError:
                    pass
        if any(negs): why.append("negative")
        if re.search(r'<c:valAx>.*?<c:min val="-', c, re.S): why.append("min<0")
        if re.search(r'<a:bodyPr [^>]*rot="-?[1-9]\d*"', c) and "<c:catAx>" in c:
            ax = re.search(r"<c:catAx>.*?</c:catAx>", c, re.S).group(0)
            if re.search(r'<a:bodyPr [^>]*rot="-?[1-9]\d*"', ax): why.append("cat rot")
        if "<c:crossBetween val=\"midCat\"" in c and kinds[:1] == ["lineChart"]: why.append("midCat")
        rows.append((blur[name], name, cp.rsplit("/", 1)[-1], ", ".join(sorted(set(why))) or "ELIGIBLE"))
rows.sort(reverse=True)
tot = sum(r[0] for r in rows)
print(f"{len(rows)} chart parts on {len(set(r[1] for r in rows))} slides, blur {tot:.1f}")
el = [r for r in rows if r[3] == "ELIGIBLE"]
print(f"ELIGIBLE: {len(el)} blur {sum(r[0] for r in el):.1f}")
for r in rows[:70]:
    print(f"{r[0]:7.3f}  {r[1][:60]:60s} {r[2]:12s} {r[3]}")
