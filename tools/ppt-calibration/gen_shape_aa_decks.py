"""Where does PowerPoint put the edges of a NON-rectangular filled shape (an ellipse, a triangle, a diamond, a rotated square) at a fractional position?
`gen_rect_edge_decks.py` found that an axis-aligned rectangle's edges land on whole pixels in the export; the gallery slides of the corpus
(`gslides_*_shape_gallery_*`, rotated squares, triangles, pentagons) show PowerPoint's flat shapes sitting about 0.12 px LOWER than the exact
geometry, where LibreOffice and this engine are exact. One 4:3 slide (960 x 720 px, 9525 EMU a pixel) per shape kind, each a grid of 8 x 8 black
shapes (60 x 60 px, no outline) whose left edge steps through a pixel in 1/8 px along a row and whose top edge steps through a pixel in 1/8 px down
a column, so the 64 shapes of a slide cover every (x, y) sub-pixel phase on the eighths. Kinds: ellipse, triangle, diamond, roundRect (axis-aligned),
and a rect rotated 15 degrees, 45 degrees, 90 degrees (a square: a control, it should snap like a rect) and 7.5 degrees.
report_shape_aa.py reads the export: coverage-weighted centroid and mass of every shape against the exact ones.

usage: python -I gen_shape_aa_decks.py OUT_DIR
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
EMU_PER_PX = 9525
# (name, preset, rotation in degrees)
KINDS = [
    ("ellipse", "ellipse", 0),
    ("triangle", "triangle", 0),
    ("diamond", "diamond", 0),
    ("roundrect", "roundRect", 0),
    ("rect15", "rect", 15),
    ("rect45", "rect", 45),
    ("rect90", "rect", 90),
    ("rect7", "rect", 7.5),
]
SIZE = 60          # px
COLS, ROWS = 8, 8
PITCH_X, PITCH_Y = 110, 85
X0, Y0 = 30, 20

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm rot="{rot}"><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""


def geometry(col, row):
    """Left/top in EMU of the shape in grid cell (col, row): its phases are col/8 and row/8 of a pixel."""
    x = round((X0 + col * PITCH_X + col / 8.0) * EMU_PER_PX)
    y = round((Y0 + row * PITCH_Y + row / 8.0) * EMU_PER_PX)
    return x, y


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(KINDS)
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
            for i in range(n)) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(n))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(n):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, (_name, prst, rot) in enumerate(KINDS):
            shapes = ""
            k = 2
            for row in range(ROWS):
                for col in range(COLS):
                    x, y = geometry(col, row)
                    shapes += SHAPE.format(id=k, x=x, y=y, cx=SIZE * EMU_PER_PX, cy=SIZE * EMU_PER_PX, prst=prst, rot=round(rot * 60000))
                    k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "shape_aa.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


print(build())
