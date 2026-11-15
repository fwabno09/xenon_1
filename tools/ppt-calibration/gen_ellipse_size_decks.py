"""How many segments does PowerPoint flatten an ellipse into, as a function of its size?

`gen_ellipse_edge_decks.py` / the fit in `fit_ellipse_polygon.py` found that a 40 px filled disc is a 32-gon (the first vertex at the rightmost point, 11.25 degree steps) sampled on an 8 x 4 grid
at the sub-cell origins: 21 coverage units of error over 12 discs, against 145 for the same polygon on centred samples and 87 for a smooth circle on the origin grid. GDI+ flattens a Bezier
until it is flat to a tolerance, so the segment count should depend on the radius.

One slide of filled black circles of 6, 10, 16, 24, 40, 64 px (8 per size, at eighth-pixel offsets in both axes; 5 of the larger ones) and one of 100, 160 px and two ellipses (96 x 40, 160 x 60), on a
1280 x 720 page.

usage: python -I gen_ellipse_size_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
EIGHTHS = [k / 8.0 for k in range(8)]
# the size sets (`XENON_ELLIPSE_SET`): a slide is a list of (w, h), one row each, eight copies of a small one along the row, fewer of a large one
SETS = {
    "a": [
        [(6, 6), (10, 10), (16, 16), (24, 24), (40, 40), (64, 64)],
        [(100, 100), (160, 160), (96, 40), (160, 60)],
    ],
    "b": [
        [(18, 18), (20, 20), (22, 22), (70, 70), (80, 80)],
        [(90, 90), (98, 98), (120, 120), (130, 130)],
        [(240, 240)],
        [(320, 320)],
        [(480, 480)],
        [(640, 640)],
    ],
}
SLIDES = SETS[os.environ.get("XENON_ELLIPSE_SET", "a")]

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


def layout(slide_index):
    """[(kind index, copy, x_px, y_px, w, h)]: sizes run down the page (one per row), eight copies along it."""
    out = []
    y = 20.0
    for si, (w, h) in enumerate(SLIDES[slide_index]):
        copies = max(1, min(8, int(1200 // (w + 70))))
        for c in range(copies):
            out.append((si, c, emu(30 + c * (w + 70) + EIGHTHS[c]) / EMU_PER_PX, emu(y + EIGHTHS[(c * 3 + si) % 8]) / EMU_PER_PX, float(w), float(h)))
        y += h + 40
    return out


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
            k = 2
            for _si, _c, x, y, w, h in layout(i):
                shapes += SHAPE.format(id=k, x=emu(x), y=emu(y), cx=emu(w), cy=emu(h))
                k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "ellipse_sizes.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
