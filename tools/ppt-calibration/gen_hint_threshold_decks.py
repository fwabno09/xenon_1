"""Where does PowerPoint stop hinting? One line of "HEIL" per box, eight boxes per slide whose top inset steps through a
pixel, sizes from 18 to 26 pt in half-point steps, three typefaces (regular, bold). The joiner side measures whether the
baseline sits on a whole row (hinted) or on quarter-pixel positions (unhinted).

usage: python -I gen_hint_threshold_decks.py OUT_DIR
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
STYLES = [("arial_r", "Arial", 0), ("arial_b", "Arial", 1), ("calibri_r", "Calibri", 0), ("calibri_b", "Calibri", 1),
          ("times_r", "Times New Roman", 0), ("cour_r", "Courier New", 0)]
SIZES_CPT = [1800, 1900, 2000, 2050, 2100, 2150, 2200, 2250, 2300, 2350, 2400, 2500, 2600]
if os.environ.get("XENON_HINT_SIZES"):  # e.g. "2200,2210,2220": a finer sweep around the threshold
    SIZES_CPT = [int(v) for v in os.environ["XENON_HINT_SIZES"].split(",")]
if os.environ.get("XENON_HINT_STYLES"):  # e.g. "arial_r,times_r"
    STYLES = [s for s in STYLES if s[0] in os.environ["XENON_HINT_STYLES"].split(",")]
BOXES = 8
EMU_PER_PX = 9525

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="TextBox {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="1000000" cy="600000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="45720" tIns="{tins}" rIns="45720" bIns="0" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>HEIL</a:t></a:r></a:p></p:txBody></p:sp>
"""


def build(key, face, bold):
    src = zipfile.ZipFile(TEMPLATE)
    slides = SIZES_CPT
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
            for i in range(len(slides))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(slides)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(slides)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, sz in enumerate(slides):
            shapes = ""
            for j in range(BOXES):
                tins = 45720 + round(j * EMU_PER_PX / BOXES)
                col, row = j % 4, j // 4
                shapes += SHAPE.format(id=2 + j, x=300000 + col * 2200000, y=300000 + row * 1300000, tins=tins, sz=sz, b=bold, face=face)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"hint_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,slide,sz_cpt\n")
    for key, face, bold in STYLES:
        print(build(key, face, bold))
        for i, sz in enumerate(SIZES_CPT):
            f.write(f"{key},{face},{bold},{i + 1},{sz}\n")
