"""Where does PowerPoint start the line AFTER an `a:br` when the paragraph has a first-line indent: at `marL` (a continuation line) or at `marL + indent` (a first line again)?
And how wide is that line? One slide of ten 300 px boxes, each holding one paragraph "Alpha / Beta / Gamma delta epsilon zeta eta theta iota kappa lambda" split by two `a:br` (20 pt Calibri),
under: a hanging indent without a bullet, a first-line indent, a zero-indent bullet, a hanging bullet, and the same four with a long last segment that wraps.
pp_lines_batch.ps1 reads each box's lines (`Lines(i).BoundLeft/Width`); report_br_indent.py compares them with this engine's render.

usage: python -I gen_br_indent_decks.py OUT_DIR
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

SHORT = ["Alpha", "Beta", "Gamma"]
LONG = ["Alpha", "Beta", "Gamma delta epsilon zeta eta theta iota kappa lambda mu"]
# key, marL, indent, bullet, segments
CASES = [
    ("hang", 457200, -228600, None, SHORT),
    ("first", 0, 228600, None, SHORT),
    ("zero_bullet", 0, 0, "•", SHORT),
    ("hang_bullet", 457200, -228600, "•", SHORT),
    ("none", 0, 0, None, SHORT),
    ("hang_long", 457200, -228600, None, LONG),
    ("first_long", 0, 228600, None, LONG),
    ("zero_bullet_long", 0, 0, "•", LONG),
    ("hang_bullet_long", 457200, -228600, "•", LONG),
    ("none_long", 0, 0, None, LONG),
]
COL_STEP, ROW_STEP, X0, Y0 = 4500000, 1333500, 142875, 142875
SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
BOX = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="2857500" cy="1219200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="square" lIns="91440" tIns="45720" rIns="91440" bIns="45720" anchor="t"/><a:lstStyle/><a:p><a:pPr marL="{marl}" indent="{indent}">{bu}</a:pPr>{runs}</a:p></p:txBody></p:sp>
"""
RPR = '<a:rPr lang="en-US" sz="2000"><a:latin typeface="Calibri"/></a:rPr>'


def runs_of(segments):
    out = []
    for i, seg in enumerate(segments):
        out.append(f"<a:r>{RPR}<a:t>{seg}</a:t></a:r>")
        if i + 1 < len(segments):
            out.append(f"<a:br>{RPR}</a:br>")
    return "".join(out)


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
    ct = ct.replace("</Types>", '  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n</Types>')
    out.writestr("[Content_Types].xml", ct)
    pres = src.read("ppt/presentation.xml").decode("utf-8")
    a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
    pres = pres[:a_] + '<p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst>' + pres[b_:]
    pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
    out.writestr("ppt/presentation.xml", pres)
    rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
            '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>',
            '  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>',
            "</Relationships>"]
    out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
    shapes = ""
    for j, (key, marl, indent, bullet, segs) in enumerate(CASES):
        bu = f'<a:buFont typeface="Arial"/><a:buChar char="{bullet}"/>' if bullet else "<a:buNone/>"
        shapes += BOX.format(id=2 + j, name=key, x=X0 + (j % 2) * COL_STEP, y=Y0 + (j // 2) * ROW_STEP, marl=marl, indent=indent, bu=bu, runs=runs_of(segs))
    out.writestr("ppt/slides/slide1.xml", SLIDE.format(shapes=shapes))
    out.writestr("ppt/slides/_rels/slide1.xml.rels", src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8"))
path = os.path.join(OUT, "calib_br_indent.pptx")
open(path, "wb").write(buf.getvalue())
print(path)
