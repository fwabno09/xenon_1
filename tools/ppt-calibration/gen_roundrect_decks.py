"""How does PowerPoint anti-alias a ROUNDED RECTANGLE: straight sides plus four flattened quarter arcs on the 8 x 4 sample grid?

`gen_ellipse_size_decks.py` found that an ellipse is four quarter Beziers each cut into the smallest power-of-two `m` of equal parameter steps with `d0 <= 0.23 m^2` (`d0` = the larger distance of a control
point from the chord) and counted on 8 x 4 origin samples. A round rect's corner arc has the same `d0 = 0.39 r`, so the same rule should predict its edge from the corner radius `r`.

Two slides of black `roundRect` shapes on white at whole-pixel positions, corner radii from 4 to 100 px (`r = adj / 100000 * min(w, h)`), a few of them square-ish and one a full capsule.

usage: python -I gen_roundrect_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
# a slide is a list of (x, y, w, h, adj) in whole pixels; r = adj / 100000 * min(w, h)
SLIDES = [
    [
        (40, 40, 80, 40, 10000),    # r = 4
        (180, 40, 80, 40, 20000),   # r = 8
        (320, 40, 100, 60, 18333),  # r = 11
        (480, 40, 120, 80, 25000),  # r = 20
        (660, 40, 160, 100, 30000),  # r = 30
        (880, 40, 60, 60, 50000),   # r = 30, a circle
        (40, 200, 200, 150, 30000),  # r = 45
        (300, 200, 240, 160, 37500),  # r = 60
        (600, 200, 300, 200, 50000),  # r = 100, a capsule... on a 300 x 200 box
        (960, 200, 240, 400, 12000),  # r = 28.8 on a tall box
    ],
    [
        (40, 40, 40, 40, 25000),    # r = 10
        (120, 40, 40, 40, 12500),   # r = 5
        (200, 40, 24, 24, 50000),   # r = 12, a small circle
        (260, 40, 200, 24, 50000),  # a thin capsule, r = 12
        (500, 40, 400, 60, 16667),  # r = 10 on a wide box
        (40, 160, 160, 160, 16667),  # r = 26.7
        (240, 160, 160, 160, 8000),  # r = 12.8
        (440, 160, 520, 300, 5000),  # r = 15
        (40, 360, 360, 300, 33333),  # r = 100
    ],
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
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="R {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val {adj}"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""


def emu(px):
    return round(px * EMU_PER_PX)


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(SLIDES)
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
        for i in range(n):
            shapes = ""
            for k, (x, y, w, h, adj) in enumerate(SLIDES[i], start=2):
                shapes += SHAPE.format(id=k, x=emu(x), y=emu(y), cx=emu(w), cy=emu(h), adj=adj)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "roundrect.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
