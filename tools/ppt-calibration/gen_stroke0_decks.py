"""The same outlines UNTURNED: how does PowerPoint rasterise the pen of a shape that is not turned off the pixel grid?

`gen_stroke_decks.py` (turned shapes) found an exact-width perpendicular polygon. An unturned shape's pen is a whole number of pixels (`fit_pen.py`): an odd pen is centred on pixel centres (the path moves
(+0.5, +0.5)) and a one-pixel pen is a thin line whose thickness runs along the minor axis. One 4:3 slide per kind (rect, line, ellipse, triangle, round rect, diamond), 9 columns x 5 rows of black outlines (no
fill), the pens 0.75, 1, 2, 3 and 4.5 pt down and nine sub-pixel positions across (x by eighths, y by three eighths a column).

usage: python -I gen_stroke0_decks.py OUT_DIR      (export at 960 x 720: `export_slides.ps1`)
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
os.makedirs(OUT, exist_ok=True)
EMU_PER_PX = 9525
EMU_PER_PT = 12700
ANGLES = [0.0] * 9          # unrotated, nine positions
WIDTHS_PT = [0.75, 1.0, 2.0, 3.0, 4.5]
COLS = 9
PITCH_X, PITCH_Y = 105, 110
X0, Y0 = 20, 25
# (slide name, preset, (w, h) px, fill?, join)
KINDS = [
    ("rect", "rect", (60, 60), True),
    ("line", "line", (70, 0), False),
    ("ellipse", "ellipse", (60, 40), True),
    ("triangle", "triangle", (60, 60), True),
    ("roundrect", "roundRect", (60, 60), True),
    ("diamond", "diamond", (60, 60), True),
]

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
<p:spPr><a:xfrm rot="{rot}"><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="{w}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:miter lim="800000"/></a:ln></p:spPr></p:sp>
"""


def centre(col, row):
    return X0 + col * PITCH_X + 50, Y0 + row * PITCH_Y + 50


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
        for i, (_name, prst, (w, h), _f) in enumerate(KINDS):
            shapes = ""
            k = 2
            for row, wpt in enumerate(WIDTHS_PT):
                for col, ang in enumerate(ANGLES):
                    cx, cy = centre(col, row)
                    x, y = cx - w // 2, cy - h // 2
                    shapes += SHAPE.format(id=k, x=x * EMU_PER_PX + round(((col % 8) / 8.0) * EMU_PER_PX), y=y * EMU_PER_PX + round(((col * 3 % 8) / 8.0) * EMU_PER_PX), cx=w * EMU_PER_PX, cy=h * EMU_PER_PX,
                                           prst=prst, rot=round(ang * 60000), w=round(wpt * EMU_PER_PT))
                    k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "strokes0.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    print(build())
