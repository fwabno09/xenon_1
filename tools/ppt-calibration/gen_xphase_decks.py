"""Where does PowerPoint put the HORIZONTAL start of a line of text, and in what steps? One line of "HEIL" (or XENON_XPH_TEXT) per box, eight boxes
per slide whose left edge steps through a pixel in 1/8 px, one slide per size (10-44 pt), one deck per typeface and style. The
joiner side (report_xphase.py) reads the sub-pixel left edge of the stems against the box's exact left edge + inset, in the export
and in this engine's own render of the same deck.

usage: python -I gen_xphase_decks.py OUT_DIR [LIN_INSET_EMU]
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
LINS = int(sys.argv[2]) if len(sys.argv) > 2 else 45720
os.makedirs(OUT, exist_ok=True)
STYLES = [("arial_r", "Arial", 0), ("calibri_r", "Calibri", 0), ("calibri_b", "Calibri", 1), ("times_r", "Times New Roman", 0)]
SIZES_PT = [10, 12, 14, 18, 24, 28, 32, 36, 44]
if os.environ.get("XENON_XPH_SIZES"):  # e.g. "12,18,24"
    SIZES_PT = [int(v) for v in os.environ["XENON_XPH_SIZES"].split(",")]
if os.environ.get("XENON_XPH_STYLES"):  # e.g. "arial_r,calibri_r"
    STYLES = [s for s in STYLES if s[0] in os.environ["XENON_XPH_STYLES"].split(",")]
TEXT = os.environ.get("XENON_XPH_TEXT", "HEIL")  # "llllllllll" gives one stem per glyph: the glyph origins
BOXES = 8
EMU_PER_PX = 9525
X0 = 300000
COL_W = 2200000
ROW_H = 1300000
Y0 = 300000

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
<p:txBody><a:bodyPr wrap="none" lIns="{lins}" tIns="45720" rIns="45720" bIns="0" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""


def box_x(j):
    """Box j's left edge: its column, plus j/8 of a pixel (so the eight boxes sweep one pixel)."""
    return X0 + (j % 4) * COL_W + round(j * EMU_PER_PX / BOXES)


def build(key, face, bold):
    src = zipfile.ZipFile(TEMPLATE)
    slides = SIZES_PT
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
                row = j // 4
                shapes += SHAPE.format(id=2 + j, x=box_x(j), y=Y0 + row * ROW_H, sz=sz * 100, b=bold, face=face, lins=LINS, text=TEXT)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"xph_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,slide,sz_pt,lins\n")
    for key, face, bold in STYLES:
        print(build(key, face, bold))
        for i, sz in enumerate(SIZES_PT):
            f.write(f"{key},{face},{bold},{i + 1},{sz},{LINS}\n")
