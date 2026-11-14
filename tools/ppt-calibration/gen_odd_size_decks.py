"""Where does PowerPoint put a filled shape when the slide is NOT a whole number of pixels (8,640,763 x 5,759,450 EMU = 907.17 x 604.67 px, the size of `lo_oox_tdf144742_funnel`)?

The ground-truth exports are 907 x 605 px for that slide: PowerPoint stretches the slide by 907/907.17 horizontally and 605/604.67 vertically, where the engine maps a flat
9,525 EMU a pixel. 60 of the 3,383 scored slides have such a size (43 of the corpus's 518 blur). On the funnel slide PowerPoint's two funnels, one at left 37.80 px and one
at 491.34, sit 453.0 px apart (their EMU offsets are 453.54 px apart), whole pixels, and about a quarter of a pixel off the engine's whole-pixel quad in both axes.
Is that a snap of the stretched position to whole pixels plus a constant, or no snap at all and the stretch?

One slide per shape kind (ellipse, funnel, rect: a control), each a grid of 8 columns x 6 rows of 40 px black shapes with no outline. Column c's left edge is
`X0 + c * 100 + PHASE[c]` px and row r's top edge `Y0 + r * 90 + PHASE[r]` px with the phases walking the eighths, so the 48 shapes cover every (x, y) sub-pixel phase on
the eighths AND a spread of positions down the slide (the stretch grows with the distance from the origin: 0.33 px at the bottom). `report_odd_size.py` reads the
export: each shape's coverage-weighted centroid against the exact one, with and without the stretch.

usage: python -I gen_odd_size_decks.py OUT_DIR       (export at 907 x 605: `export_slides.ps1 -Width 907 -Height 605`)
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
OUT = sys.argv[1] if len(sys.argv) > 1 else "."
EMU_PER_PX = 9525
SLIDE_W, SLIDE_H = 8640763, 5759450
KINDS = [("ellipse", "ellipse"), ("funnel", "funnel"), ("rect", "rect")]
SIZE = 40
COLS, ROWS = 8, 6
PITCH_X, PITCH_Y = 100, 90
X0, Y0 = 20, 15
EIGHTHS = [k / 8.0 for k in range(8)]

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
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""


def geometry(col, row):
    """Left/top in EMU of the shape in grid cell (col, row)."""
    x = round((X0 + col * PITCH_X + EIGHTHS[col]) * EMU_PER_PX)
    y = round((Y0 + row * PITCH_Y + EIGHTHS[(row * 3) % 8]) * EMU_PER_PX)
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
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', f'<p:sldSz cx="{SLIDE_W}" cy="{SLIDE_H}"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(n):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, (_name, prst) in enumerate(KINDS):
            shapes = ""
            k = 2
            for row in range(ROWS):
                for col in range(COLS):
                    x, y = geometry(col, row)
                    shapes += SHAPE.format(id=k, x=x, y=y, cx=SIZE * EMU_PER_PX, cy=SIZE * EMU_PER_PX, prst=prst)
                    k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "odd_size.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
