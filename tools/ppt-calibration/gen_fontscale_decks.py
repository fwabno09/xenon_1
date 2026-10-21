"""What size does PowerPoint set text at under `a:normAutofit fontScale`? One slide per base size; eight boxes per slide, each with its own
fontScale (and a lnSpcReduction of 0), top-anchored, `wrap="none"`, one line of "HEIL". report_fontscale.py reads each box's cap height and
the width of its ink in the export and in this engine's render, which tells the EFFECTIVE size (and any rounding of it): the hinted cap
height steps by whole rows with the em, and the ink width scales with it.

usage: python -I gen_fontscale_decks.py OUT_DIR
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
BASES_PT = [14, 18, 20, 24, 28, 32, 40, 44]
SCALES = [100000, 92500, 85000, 77500, 70000, 62500, 55000, 47500]
STYLES = [("calibri_r", "Calibri"), ("arial_r", "Arial")]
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
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="2000000" cy="1500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="45720" tIns="45720" rIns="45720" bIns="0" anchor="t"><a:normAutofit fontScale="{scale}"/></a:bodyPr><a:p><a:r><a:rPr lang="en-US" sz="{sz}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>HEIL</a:t></a:r></a:p></p:txBody></p:sp>
"""


def build(key, face):
    src = zipfile.ZipFile(TEMPLATE)
    slides = BASES_PT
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
        for i, base in enumerate(slides):
            shapes = ""
            for j, scale in enumerate(SCALES):
                col, row = j % 4, j // 4
                shapes += SHAPE.format(id=2 + j, x=200000 + col * 2200000, y=200000 + row * 1500000, scale=scale, sz=base * 100, face=face)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"fs_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,slide,base_pt\n")
    for key, face in STYLES:
        print(build(key, face))
        for i, base in enumerate(BASES_PT):
            f.write(f"{key},{face},{i + 1},{base}\n")
