"""How does PowerPoint quantise a TRANSLUCENT gradient and a flat translucent fill?

`lo_oox_gradient-multistep-transparency` (a white-to-clear five-stop gradient over blue) differs from PowerPoint's export by up to 1 code value in 78% of the gradient's
pixels, and the engine's mean is 0.46 of a code value HIGHER than PowerPoint's (R +0.62, G +0.49, B +0.26: proportional to how far each channel is from white, so it is
in the alpha, not the colour). The engine's gradient and blend run in `f32` and round to nearest; PowerPoint's irregular run lengths (2,1,2,4,1,1,4,2,...) say it does
not. This deck family isolates the pieces over a BLACK page (so the output code value IS the composited alpha) and over a BLUE page (so a per-channel rounding shows):

  row 0   256 px wide, two stops, white alpha 0 -> 100%, left to right   (one alpha level per pixel: reads the phase and the rounding exactly)
  row 1   512 px wide, the same
  row 2   1024 px wide, the corpus slide's five stops (0/19/35/58/100% at alpha 0/38/79/100/100), right to left, `scaled="0"`
  row 3   256 px wide, OPAQUE black -> white (no alpha: the colour interpolation on its own)
  row 4   256 px wide, white alpha 0 -> 100% but stop COLOURS differ (white to white, so identical: a control that the colour channel does not leak into alpha)
  row 5   sixteen 40 px squares of FLAT white at alpha n/255 (n = 8, 24, ..., 248): the flat blend's rounding
  slide 3 (black page) two-stop ramps of other widths and slopes, to see whether the position quantisation follows the slope
  slide 4 (black page) vertical, leftward and 45 degree ramps
  slide 5 (white page) the COLOUR channels of plain three-stop gradients (both directions) and translucent colour stops
  slide 6 (black page) flat white fills whose alpha is a tie / not a tie in 8 bits: does the alpha attribute round or truncate?

usage: python -I gen_alpha_ramp_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
PAGES = [("black", "000000"), ("blue", "4472C4")]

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
FLAT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="F {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFFFFF"><a:alpha val="{alpha}"/></a:srgbClr></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""


def stop(pos, alpha=None, colour="FFFFFF"):
    if alpha is None:
        return f'<a:gs pos="{pos}"><a:srgbClr val="{colour}"/></a:gs>'
    return f'<a:gs pos="{pos}"><a:srgbClr val="{colour}"><a:alpha val="{alpha}"/></a:srgbClr></a:gs>'


ROW_Y = [20, 80, 140, 200, 260, 320]
ROW_H = 40
LEFT = 100  # rows 0, 1, 3, 4 start at x = LEFT; row 2 at x = 0
ROWS = [
    # (x_px, width_px, ang, stops)
    (LEFT, 256, 0, stop(0, 0) + stop(100000, 100000)),
    (LEFT, 512, 0, stop(0, 0) + stop(100000, 100000)),
    (0, 1024, 10800000, stop(58000, 100000) + stop(35000, 79000) + stop(19000, 38000) + stop(0, 0) + stop(100000, 100000)),
    (LEFT, 256, 0, stop(0, None, "000000") + stop(100000, None, "FFFFFF")),
    (LEFT, 256, 0, stop(0, 0, "FFFFFF") + stop(100000, 100000, "FFFFFF")),
]


def alpha_val(n):
    """DrawingML alpha (1/1000 of a percent) for the 8-bit alpha n/255."""
    return round(n / 255.0 * 100000)


FLAT_N = [8 + 16 * i for i in range(16)]


def grad_shape(k, x, y, w, h, ang, stops):
    return GRAD.format(id=k, x=x * EMU, y=y * EMU, cx=w * EMU, cy=h * EMU, ang=ang, stops=stops)


def slide3_shapes():
    """Black page: does the position quantisation depend on the slope? Two-stop ramps of different slope, rows 85 px apart."""
    two = lambda a0, a1: stop(0, a0) + stop(100000, a1)  # noqa: E731
    rows = [
        (100, 640, 0, two(0, 100000)),
        (100, 768, 0, two(0, 100000)),
        (100, 1024, 0, two(0, 100000)),
        (100, 1100, 0, two(0, 100000)),
        (100, 1024, 0, two(100000, 79000)),
        (100, 1024, 0, two(79000, 100000)),
        (100, 1024, 0, two(0, 38000)),
        (100, 1024, 0, stop(0, 0) + stop(50000, 100000) + stop(100000, 79000)),
    ]
    return "".join(grad_shape(2 + r, x, 10 + 85 * r, w, 40, ang, stops) for r, (x, w, ang, stops) in enumerate(rows))


def slide4_shapes():
    """Black page: the other directions. Vertical ramps (down, up), a leftward ramp and a 45 degree one."""
    two = stop(0, 0) + stop(100000, 100000)
    shapes = [
        grad_shape(2, 100, 50, 60, 256, 5400000, two),     # down
        grad_shape(3, 200, 50, 60, 256, 16200000, two),    # up
        grad_shape(4, 300, 50, 256, 60, 10800000, two),    # left
        grad_shape(5, 600, 50, 256, 256, 2700000, two),    # 45 degrees
        grad_shape(6, 100, 400, 60, 256, 5400000, stop(0, 0) + stop(50000, 100000) + stop(100000, 79000)),
        grad_shape(7, 300, 400, 512, 60, 10800000, stop(58000, 100000) + stop(35000, 79000) + stop(19000, 38000) + stop(0, 0) + stop(100000, 100000)),
    ]
    return "".join(shapes)


def slide5_shapes():
    """White page: COLOUR channels of plain (three-stop, so not the two-colour sigma blend) gradients, both directions, plus translucent colours."""
    bw = stop(0, None, "000000") + stop(50000, None, "FFFFFF") + stop(100000, None, "FFFFFF")
    col = stop(0, None, "4472C4") + stop(50000, None, "ED7D31") + stop(100000, None, "FFC000")
    red_to_blue_clear = stop(0, 100000, "FF0000") + stop(100000, 0, "0000FF")
    red_fade = stop(0, 100000, "FF0000") + stop(100000, 0, "FF0000")
    shapes = [
        grad_shape(2, 100, 10, 512, 40, 0, bw),
        grad_shape(3, 100, 70, 512, 40, 10800000, bw),
        grad_shape(4, 100, 130, 1024, 40, 0, col),
        grad_shape(5, 100, 190, 1024, 40, 10800000, col),
        grad_shape(6, 100, 250, 512, 40, 0, red_to_blue_clear),
        grad_shape(7, 100, 310, 512, 40, 0, red_fade),
        grad_shape(8, 100, 370, 60, 256, 5400000, col),
        grad_shape(9, 200, 370, 60, 256, 16200000, col),
    ]
    return "".join(shapes)


FLAT_PCT = [10000, 20000, 30000, 38000, 50000, 61000, 70000, 79000, 87000, 91000, 99000, 1000, 2000, 500, 99500, 99900]


def slide6_shapes():
    """Black page: flat white fills at alphas whose 8-bit value is a tie (x.5) or not (96.9, 155.55, ...): does the alpha attribute round or truncate?"""
    out = ""
    for j, a in enumerate(FLAT_PCT):
        out += FLAT.format(id=2 + j, x=(60 + 70 * j) * EMU if j < 16 else 0, y=100 * EMU, cx=60 * EMU, cy=60 * EMU, alpha=a)
    return out


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(PAGES) + 4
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
        for i, (_page_name, page) in enumerate(PAGES):
            shapes = ""
            k = 2
            for r, (x, w, ang, stops) in enumerate(ROWS):
                shapes += GRAD.format(id=k, x=x * EMU, y=ROW_Y[r] * EMU, cx=w * EMU, cy=ROW_H * EMU, ang=ang, stops=stops)
                k += 1
            for j, nn in enumerate(FLAT_N):
                shapes += FLAT.format(id=k, x=(LEFT + j * 50) * EMU, y=ROW_Y[5] * EMU, cx=40 * EMU, cy=ROW_H * EMU, alpha=alpha_val(nn))
                k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(page=page, shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
        for j, (page, shapes) in enumerate((("000000", slide3_shapes()), ("000000", slide4_shapes()), ("FFFFFF", slide5_shapes()), ("000000", slide6_shapes()))):
            i = len(PAGES) + j
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(page=page, shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "alpha_ramp.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
