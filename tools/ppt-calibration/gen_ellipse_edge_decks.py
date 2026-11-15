"""Where does PowerPoint put the extremes of an ELLIPSE, to the sub-pixel?

A table's border line has both edges taken UP to the next quarter pixel across a horizontal line and the next eighth across a vertical one (`gen_table_line_decks.py`), and a
nearly horizontal line shape (`lo_sd_slide-section-test_s13`'s, rising 0.04 px over 245) is drawn with coverage that steps along its length: PowerPoint's rasteriser seems to work
on a coarse vertical grid. If that is the rasteriser, not the table, an ellipse's top and bottom extremes (the central column's coverage) and its left and right extremes (the central
row's) show it too: a filled disc 40 px across with no outline, on a 1280 x 720 page.

Slide 1: 40 px discs. Slide 2: 40.5 px discs (a fractional size). Cell (col, row) of an 8 x 6 grid (150 x 110 px): the disc starts at x = 20 + 150 col + fx_col and
y = 20 + 110 row + fy_row with fx, fy walking the eighths. `report_ellipse_edges.py` reads the four extremes from the export's coverage.

usage: python -I gen_ellipse_edge_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
SIZES = [("d40", 40.0), ("d405", 40.5)]
COLS, ROWS = 8, 6
PITCH_X, PITCH_Y = 150, 110
X0, Y0 = 20, 20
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
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="E {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""


def emu(px):
    return round(px * EMU_PER_PX)


def origin(col, row):
    fx = EIGHTHS[col]
    fy = EIGHTHS[(row * 3) % 8]
    return emu(X0 + col * PITCH_X + fx) / EMU_PER_PX, emu(Y0 + row * PITCH_Y + fy) / EMU_PER_PX


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(SIZES)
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
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(n):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, (_name, d) in enumerate(SIZES):
            shapes = ""
            k = 2
            for row in range(ROWS):
                for col in range(COLS):
                    x, y = origin(col, row)
                    shapes += SHAPE.format(id=k, x=emu(x), y=emu(y), cx=emu(d), cy=emu(d))
                    k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "ellipse_edges.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
