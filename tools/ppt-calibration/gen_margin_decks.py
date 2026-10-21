"""Where does PowerPoint start, centre or end a line whose paragraph has a left margin (`marL`) or an indent, in a box that wraps (`wrap="square"`) and in one that does not (`wrap="none"`)?
Two slides of twelve boxes: slide 1 `wrap="none"`, slide 2 `wrap="square"`; per slide alignment l / ctr / r x paragraph margin and indent {marL 0 indent 0; marL 48 px; marL 48 px indent -24 px;
marL 0 indent 24 px}. One line of 20 pt Calibri bold "Recommendation 3:" (no trailing space) in a 315 x 70 px box. report_margins.py prints each box's ink extents in the export and in this engine's render.

usage: python -I gen_margin_decks.py OUT_DIR
"""
import io
import os
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.environ.get(
    "XENON_CALIB_TEMPLATE",
    os.path.join(HERE, "..", "..", "Test_Examples", "google_slides", "gslides_002_text_heavy_4sl.pptx"),
)
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
ALGN = ["l", "ctr", "r"]
MARGINS = [(0, 0), (457200, 0), (457200, -228600), (0, 228600)]
COL_STEP, ROW_STEP, X0, Y0 = 3000000, 666750, 142875, 285750  # 315 px, 70 px; the box is 2857500 EMU = 300 px wide
SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
TEXT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Box {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="2857500" cy="571500"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="{wrap}" lIns="91440" tIns="45720" rIns="91440" bIns="45720" anchor="t"/><a:lstStyle/><a:p><a:pPr marL="{marl}" indent="{indent}" algn="{algn}"/><a:r><a:rPr lang="en-US" sz="2000" b="1"><a:latin typeface="Calibri"/></a:rPr><a:t>Recommendation 3:</a:t></a:r></a:p></p:txBody></p:sp>
"""
WRAPS = ["none", "square"]

src = zipfile.ZipFile(TEMPLATE)
buf = io.BytesIO()
with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
    for info in src.infolist():
        name = info.filename
        if name.startswith("ppt/slides/") or name in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
            continue
        out.writestr(name, src.read(name))
    ct = src.read("[Content_Types].xml").decode("utf-8")
    ct = "\n".join(l for l in ct.splitlines() if "/ppt/slides/slide" not in l)
    ct = ct.replace("</Types>", "".join(
        f'  <Override PartName="/ppt/slides/slide{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n'
        for i in range(len(WRAPS))) + "</Types>")
    out.writestr("[Content_Types].xml", ct)
    pres = src.read("ppt/presentation.xml").decode("utf-8")
    ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(WRAPS)))
    a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
    pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
    pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
    out.writestr("ppt/presentation.xml", pres)
    rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
            '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
    for i in range(len(WRAPS)):
        rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
    rels.append("</Relationships>")
    out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
    slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
    for i, wrap in enumerate(WRAPS):
        shapes = ""
        j = 0
        for algn in ALGN:
            for marl, indent in MARGINS:
                col, row = j % 3, j // 3
                shapes += TEXT.format(id=2 + j, x=X0 + col * COL_STEP, y=Y0 + row * ROW_STEP, wrap=wrap, marl=marl, indent=indent, algn=algn)
                j += 1
        out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
        out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
open(os.path.join(OUT, "calib_margins.pptx"), "wb").write(buf.getvalue())
with open(os.path.join(OUT, "meta_margins.csv"), "w", encoding="utf-8") as f:
    f.write("box,algn,marL,indent\n")
    j = 0
    for algn in ALGN:
        for marl, indent in MARGINS:
            f.write(f"{j},{algn},{marl},{indent}\n")
            j += 1
print(os.path.join(OUT, "calib_margins.pptx"))
