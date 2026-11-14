"""How does PowerPoint interpolate a TRANSLUCENT gradient whose stops differ in colour as well as alpha?

`gen_alpha_ramp_decks.py` pinned the alpha of a one-colour fade. A fade whose colour changes along with its alpha (red at 100% to blue at 0%, white clear to red
opaque) does not follow the straight-alpha model: over white, a red-to-clear-blue ramp is 3 to 6 code values off it, the colour lagging the alpha.

Every row here is drawn TWICE, on a black page (slide 1) and on a white page (slide 2). Per pixel and channel, out_black = alpha * c and out_white = alpha * c
+ (1 - alpha) * 255, so `alpha = 1 - (out_white - out_black) / 255` (the same on all three channels) and `c = out_black / alpha`: the export hands back the
ramp's alpha AND its colour separately, with no model in between. `report_alpha_colour.py` does the arithmetic.

Rows (x = 100, 40 px tall, 60 px apart; stops (colour, alpha%) at 0 and 100%):
  0  red 100  -> blue 0          256 px, right
  1  red 50   -> blue 50         256 px, right      (constant alpha, the colour changes)
  2  red 100  -> blue 50
  3  red 50   -> blue 100
  4  white 0  -> red 100         (the colour comes from white)
  5  black 0  -> red 100
  6  red 0    -> blue 100
  7  red 100 | green 50 @50% | blue 0     three stops, 256 px
  8  red 100  -> blue 0          512 px
  9  red 100  -> blue 0          256 px, to the left (ang 180)
 10  red 100  -> blue 0          a 256 px column, down (x = 700, 60 px wide)
 11  red 100  -> blue 0          a 256 px column, up   (x = 800)

usage: python -I gen_alpha_colour_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
EMU = 9525
PAGES = [("black", "000000"), ("white", "FFFFFF")]

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="{page}"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
GRAD = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="G {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang="{ang}" scaled="0"/></a:gradFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""

RED, GREEN, BLUE, WHITE, BLACK = "FF0000", "00FF00", "0000FF", "FFFFFF", "000000"


def stop(pos, colour, alpha_pct):
    return f'<a:gs pos="{pos}"><a:srgbClr val="{colour}"><a:alpha val="{alpha_pct * 1000}"/></a:srgbClr></a:gs>'


def two(c0, a0, c1, a1):
    return stop(0, c0, a0) + stop(100000, c1, a1)


# (x, y, w, h, ang, stops)
ROWS = [
    (100, 10, 256, 40, 0, two(RED, 100, BLUE, 0)),
    (100, 70, 256, 40, 0, two(RED, 50, BLUE, 50)),
    (100, 130, 256, 40, 0, two(RED, 100, BLUE, 50)),
    (100, 190, 256, 40, 0, two(RED, 50, BLUE, 100)),
    (100, 250, 256, 40, 0, two(WHITE, 0, RED, 100)),
    (100, 310, 256, 40, 0, two(BLACK, 0, RED, 100)),
    (100, 370, 256, 40, 0, two(RED, 0, BLUE, 100)),
    (100, 430, 256, 40, 0, stop(0, RED, 100) + stop(50000, GREEN, 50) + stop(100000, BLUE, 0)),
    (100, 490, 512, 40, 0, two(RED, 100, BLUE, 0)),
    (100, 550, 256, 40, 10800000, two(RED, 100, BLUE, 0)),
    (700, 10, 60, 256, 5400000, two(RED, 100, BLUE, 0)),
    (800, 10, 60, 256, 16200000, two(RED, 100, BLUE, 0)),
]


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(PAGES)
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
        for i, (_name, page) in enumerate(PAGES):
            shapes = "".join(
                GRAD.format(id=2 + r, x=x * EMU, y=y * EMU, cx=w * EMU, cy=h * EMU, ang=ang, stops=stops)
                for r, (x, y, w, h, ang, stops) in enumerate(ROWS)
            )
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(page=page, shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "alpha_colour.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
