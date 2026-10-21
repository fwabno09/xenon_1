"""Does a title PLACEHOLDER kern LETTER pairs, SPACE pairs, both or neither when its chain authors no `kern`, against a plain text box with the same run?
Built on the real package `Test_Examples/pptx/poi_alterman_security.pptx` (a master whose title/body styles define their levels without a `kern`, while the
presentation's default text style and the master's other style author `kern="1200"`): slide 6's title becomes, per slide, a 28 pt bold italic Arial line in
a wide box with the run's kern attribute absent, "1200" and "0", and the same run in a text box.

usage: python -I gen_title_kern_probe.py OUT_DIR                 write OUT_DIR/a6k.pptx and meta.csv
       python -I gen_title_kern_probe.py --read OUT_DIR EXPORT_DIR   print the ink width of each slide's line (EXPORT_DIR/a6k/slide<N>.png)
Result: ph_absent == ph_k0 (unkerned, letters and spaces) while ph_k1200 == tb_absent (kerned): `ResolvedTextRun::kerning`.
"""
import os
import re
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.environ.get("XENON_KERN_PROBE_SRC", os.path.join(HERE, "..", "..", "Test_Examples", "pptx", "poi_alterman_security.pptx"))
READ = len(sys.argv) > 1 and sys.argv[1] == "--read"
if READ:
    import csv

    import numpy as np
    from PIL import Image

    out_dir, export_dir = sys.argv[2:4]
    res = {}
    for r in csv.DictReader(open(os.path.join(out_dir, "meta.csv"), encoding="utf-8")):
        img = np.asarray(Image.open(os.path.join(export_dir, "a6k", f"slide{r['slide']}.png")).convert("L"), dtype=float)
        reg = 255 - img[20:170, :]
        cols = np.where((reg > 100).any(axis=0))[0]
        col = (reg / 255.0).max(axis=0)
        a, b = cols.min(), cols.max()
        res.setdefault(r["text"], {})[r["variant"]] = (b + min(col[b], 1.0)) - (a + (1 - min(col[a], 1.0)))
    for text, d in res.items():
        print(f"{text!r:24} " + "  ".join(f"{k}={v:7.2f}" for k, v in d.items()))
    sys.exit(0)
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
TEXT_OLD = "General Considerations for Determining LOA of an Electronic Identity Credential (EIC)"
TEXTS = ["AVAVAVAV", "A A A A A A A A", "AVAVAVAV AVAVAVAV", "To Wave Type"]
z = zipfile.ZipFile(SRC)
rels6 = z.read("ppt/slides/_rels/slide6.xml.rels").decode("utf-8")
slide6 = z.read("ppt/slides/slide6.xml").decode("utf-8")
OLD_PH = '<p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/>'
assert OLD_PH in slide6


def variant(text, kern, textbox):
    x = slide6.replace(TEXT_OLD, text)
    i = x.index(text)
    ph = x.rindex(OLD_PH, 0, i)
    wide = '<a:xfrm><a:off x="0" y="274638"/><a:ext cx="9144000" cy="1143000"/></a:xfrm>'
    if textbox:
        new = f'</p:nvPr></p:nvSpPr><p:spPr>{wide}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>'
        x = x[: ph - len("<p:nvPr>")] + "<p:nvPr>" + new + x[ph + len(OLD_PH):]
        x = x.replace('<p:cNvSpPr><a:spLocks noGrp="1" noChangeArrowheads="1"/></p:cNvSpPr><p:nvPr></p:nvPr>', '<p:cNvSpPr txBox="1"/><p:nvPr></p:nvPr>', 1)
        j = x.index("<a:bodyPr/>", x.index('name="Rectangle 2"'))
        x = x[:j] + '<a:bodyPr vert="horz" wrap="square" lIns="91440" tIns="45720" rIns="91440" bIns="45720" numCol="1" anchor="ctr" anchorCtr="0" compatLnSpc="1"/>' + x[j + len("<a:bodyPr/>"):]
        k = x.index("<a:p><a:r>", j)
        x = x[:k] + '<a:p><a:pPr algn="ctr"/><a:r>' + x[k + len("<a:p><a:r>"):]
    else:
        new = f'<p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr>{wide}</p:spPr>'
        x = x[:ph] + new + x[ph + len(OLD_PH):]
    if kern is not None:
        x = x.replace('sz="2800" b="1" i="1"', f'sz="2800" b="1" i="1" kern="{kern}"', 1)
    return x


plan = []
for text in TEXTS:
    for name, kern, textbox in (("ph_absent", None, False), ("ph_k1200", "1200", False), ("ph_k0", "0", False), ("tb_absent", None, True), ("tb_k0", "0", True)):
        plan.append((text, name, variant(text, kern, textbox)))
path = os.path.join(OUT, "a6k.pptx")
zs = zipfile.ZipFile(SRC)
zo = zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED)
n = len(plan)
for item in zs.infolist():
    nm = item.filename
    if nm.startswith("ppt/slides/") or nm in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
        continue
    zo.writestr(nm, zs.read(nm))
ct = zs.read("[Content_Types].xml").decode("utf-8")
ct = re.sub(r'<Override PartName="/ppt/slides/slide\d+\.xml"[^>]*/>', "", ct)
ct = ct.replace("</Types>", "".join(
    f'<Override PartName="/ppt/slides/slide{k + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>' for k in range(n)) + "</Types>")
zo.writestr("[Content_Types].xml", ct)
pres = zs.read("ppt/presentation.xml").decode("utf-8")
ids = "".join(f'<p:sldId id="{256 + k}" r:id="rIdW{k + 1}"/>' for k in range(n))
a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
zo.writestr("ppt/presentation.xml", pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:])
prels = zs.read("ppt/_rels/presentation.xml.rels").decode("utf-8")
prels = re.sub(r'<Relationship [^>]*relationships/slide"[^>]*/>', "", prels)
prels = prels.replace("</Relationships>", "".join(
    f'<Relationship Id="rIdW{k + 1}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{k + 1}.xml"/>' for k in range(n)) + "</Relationships>")
zo.writestr("ppt/_rels/presentation.xml.rels", prels)
for k, (text, name, xml) in enumerate(plan):
    zo.writestr(f"ppt/slides/slide{k + 1}.xml", xml)
    zo.writestr(f"ppt/slides/_rels/slide{k + 1}.xml.rels", rels6)
zo.close()
with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("slide,text,variant\n")
    for k, (text, name, _) in enumerate(plan):
        f.write(f'{k + 1},"{text}",{name}\n')
print(path, n, "slides")
