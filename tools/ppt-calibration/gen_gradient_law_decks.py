"""Which curve does PowerPoint blend a SHAPE's gradient along, stop pattern by stop pattern, and which way does a turned one run? Two decks of plain rectangles
filled with `a:gradFill`:

* `grad.pptx`: bars 900 px long for the linear cases (six to a slide), 400 x 300 px boxes for the turned and the path ones (four to a slide).
  `report_gradient_law.py` reads each bar's profile off the export and says, segment by segment, whether it is the straight sRGB blend or the eased one (an erf
  S-curve in a 2.2-power space).
* `gradang.pptx`: one straight ramp (black, mid grey, white: three colours, so the blend is the straight one and the picture is a plane) at eleven angles, `scaled`
  0, 1 and absent, in boxes of three shapes (4:3, 2:3, 3:1). `report_gradient_angle.py` fits the plane in each box: which way the ramp runs and where its two ends lie.

usage: python -I gen_gradient_law_decks.py OUT_DIR      (writes OUT_DIR/grad.pptx + grad_cases.json and OUT_DIR/gradang.pptx + gradang_cases.json: every case
       with its slide and its box in px)
"""
import io
import json
import os
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.environ.get(
    "XENON_CALIB_TEMPLATE",
    os.path.join(HERE, "..", "..", "Test_Examples", "google_slides", "gslides_002_text_heavy_4sl.pptx"),
)
OUT = sys.argv[1]
EMU_PER_PX = 9525
NL = chr(10)
os.makedirs(OUT, exist_ok=True)

K, W, G4, G8, GC = "000000", "FFFFFF", "404040", "808080", "C0C0C0"
# name, stops [(pos, colour or raw XML of the colour element)]
BARS = [
    ("two_0_100", [(0, K), (100000, W)]),
    ("two_20_100", [(20000, K), (100000, W)]),
    ("two_0_80", [(0, K), (80000, W)]),
    ("two_30_70", [(30000, K), (70000, W)]),
    ("two_red_blue", [(0, "FF0000"), (100000, "0000FF")]),
    ("two_navy_blue", [(0, "000076"), (100000, "0000FF")]),
    ("two_reversed_xml", [(100000, W), (0, K)]),
    ("two_1250_100", [(1250, K), (100000, W)]),
    ("two_0_86", [(0, K), (86000, W)]),
    ("two_white_black", [(0, W), (100000, K)]),
    ("two_0_99", [(0, K), (99000, W)]),
    ("two_1_100", [(1000, K), (100000, W)]),
    ("mirror_50", [(0, K), (50000, W), (100000, K)]),
    ("mirror_40", [(0, K), (40000, W), (100000, K)]),
    ("mirror_55", [(0, K), (55000, W), (100000, K)]),
    ("mirror_50_white_ends", [(0, W), (50000, K), (100000, W)]),
    ("mirror_50_navy", [(0, "000076"), (50000, "0000FF"), (100000, "000076")]),
    ("near_mirror_50", [(0, K), (50000, W), (100000, "010101")]),
    ("three_50", [(0, K), (50000, G4), (100000, W)]),
    ("three_35", [(0, K), (35000, G4), (100000, W)]),
    ("three_80", [(0, K), (80000, G4), (100000, W)]),
    ("three_50_updown", [(0, K), (50000, W), (100000, G8)]),
    ("three_50_colours", [(0, "FF0000"), (50000, "00FF00"), (100000, "0000FF")]),
    ("three_10_60_100", [(10000, K), (60000, G4), (100000, W)]),
    ("four", [(0, K), (33000, G8), (66000, G4), (100000, W)]),
    ("four_palindrome", [(0, K), (30000, W), (70000, W), (100000, K)]),
    ("five_palindrome", [(0, K), (25000, W), (50000, K), (75000, W), (100000, K)]),
    ("six", [(0, K), (20000, GC), (40000, G4), (60000, W), (80000, G8), (100000, K)]),
    ("hard_edge", [(0, K), (50000, G8), (50000, GC), (100000, W)]),
    ("theme_fill_2", [
        (0, '<a:srgbClr val="4F81BD"><a:tint val="50000"/><a:satMod val="300000"/></a:srgbClr>'),
        (35000, '<a:srgbClr val="4F81BD"><a:tint val="37000"/><a:satMod val="300000"/></a:srgbClr>'),
        (100000, '<a:srgbClr val="4F81BD"><a:tint val="15000"/><a:satMod val="350000"/></a:srgbClr>'),
    ]),
    ("theme_fill_3", [
        (0, '<a:srgbClr val="4F81BD"><a:shade val="51000"/><a:satMod val="130000"/></a:srgbClr>'),
        (80000, '<a:srgbClr val="4F81BD"><a:shade val="93000"/><a:satMod val="130000"/></a:srgbClr>'),
        (100000, '<a:srgbClr val="4F81BD"><a:shade val="94000"/><a:satMod val="135000"/></a:srgbClr>'),
    ]),
    ("two_alpha", [(0, '<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>'), (100000, W)]),
    ("two_gamma_wrapped", [(0, K), (100000, '<a:srgbClr val="FFFFFF"><a:gamma/><a:shade val="46275"/><a:invGamma/></a:srgbClr>')]),
    ("three_gamma_wrapped", [(0, K), (50000, '<a:srgbClr val="FFFFFF"><a:gamma/><a:shade val="66275"/><a:invGamma/></a:srgbClr>'), (100000, W)]),
    ("two_scheme", [(0, '<a:schemeClr val="tx1"/>'), (100000, '<a:schemeClr val="bg1"/>')]),
    ("two_same_end_tint", [(0, '<a:srgbClr val="1F497D"/>'), (100000, '<a:srgbClr val="1F497D"><a:tint val="20000"/></a:srgbClr>')]),
    ("mirror_10_50_90", [(10000, K), (50000, W), (90000, K)]),
    ("mirror_alpha", [(0, '<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>'), (50000, W), (100000, '<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>')]),
    ("two_alpha_both", [(0, '<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>'), (100000, '<a:srgbClr val="FFFFFF"><a:alpha val="50000"/></a:srgbClr>')]),
    ("two_alpha_end", [(0, K), (100000, '<a:srgbClr val="FFFFFF"><a:alpha val="0"/></a:srgbClr>')]),
    ("two_alpha_same_colour", [(0, '<a:srgbClr val="FF0000"/>'), (100000, '<a:srgbClr val="FF0000"><a:alpha val="0"/></a:srgbClr>')]),
    ("three_alpha", [(0, '<a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr>'), (50000, G4), (100000, W)]),
]
# name, stops, kind, angle in degrees
BOXES = [
    ("down_two", [(0, K), (100000, W)], "lin", 90),
    ("down_mirror_50", [(0, K), (50000, W), (100000, K)], "lin", 90),
    ("down_three_50", [(0, K), (50000, G4), (100000, W)], "lin", 90),
    ("diag_two_scaled", [(0, K), (100000, W)], "lin", 45),
    ("circle_two", [(0, K), (100000, W)], "circle", 0),
    ("circle_mirror_50", [(0, K), (50000, W), (100000, K)], "circle", 0),
    ("circle_three_40", [(0, K), (40000, G4), (100000, W)], "circle", 0),
    ("rect_two", [(0, K), (100000, W)], "rect", 0),
    ("rect_three_40", [(0, K), (40000, G4), (100000, W)], "rect", 0),
    ("shape_two", [(0, K), (100000, W)], "shape", 0),
    ("circle_corner", [(0, K), (100000, W)], "circle_tl", 0),
    ("rect_corner", [(0, K), (100000, W)], "rect_tl", 0),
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
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
<a:gradFill rotWithShape="1"><a:gsLst>{stops}</a:gsLst>{axis}</a:gradFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>
"""
CENTRE = '<a:fillToRect l="50000" t="50000" r="50000" b="50000"/>'
CORNER = '<a:fillToRect r="100000" b="100000"/>'


def colour(c):
    return c if c.startswith("<") else f'<a:srgbClr val="{c}"/>'


def shape_xml(ident, name, box, stops, kind, angle, scaled=1):
    axis = {
        "lin": f'<a:lin ang="{round(angle * 60000)}"/>' if scaled is None else f'<a:lin ang="{round(angle * 60000)}" scaled="{scaled}"/>',
        "circle": f'<a:path path="circle">{CENTRE}</a:path>',
        "rect": f'<a:path path="rect">{CENTRE}</a:path>',
        "shape": f'<a:path path="shape">{CENTRE}</a:path>',
        "circle_tl": f'<a:path path="circle">{CORNER}</a:path>',
        "rect_tl": f'<a:path path="rect">{CORNER}</a:path>',
    }[kind]
    return SHAPE.format(
        id=ident, name=name, x=box[0] * EMU_PER_PX, y=box[1] * EMU_PER_PX, cx=box[2] * EMU_PER_PX, cy=box[3] * EMU_PER_PX,
        stops="".join(f'<a:gs pos="{p}">{colour(c)}</a:gs>' for p, c in stops), axis=axis,
    )


def write_deck(stem, slides, cases):
    src = zipfile.ZipFile(TEMPLATE)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for info in src.infolist():
            name = info.filename
            if name.startswith("ppt/slides/") or name in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
                continue
            out.writestr(name, src.read(name))
        ct = src.read("[Content_Types].xml").decode("utf-8")
        ct = NL.join(line for line in ct.splitlines() if "/ppt/slides/slide" not in line)
        ct = ct.replace("</Types>", "".join(
            f'  <Override PartName="/ppt/slides/slide{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>' + NL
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
        out.writestr("ppt/_rels/presentation.xml.rels", NL.join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, xml in enumerate(slides):
            out.writestr(f"ppt/slides/slide{i + 1}.xml", xml)
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, stem + ".pptx")
    open(path, "wb").write(buf.getvalue())
    json.dump(cases, open(os.path.join(OUT, stem + "_cases.json"), "w"), indent=1)
    print(path, len(cases), "cases on", len(slides), "slides")


cases, slides = [], []
for k in range(0, len(BARS), 6):
    shapes = ""
    for j, (name, stops) in enumerate(BARS[k:k + 6]):
        box = [30, 15 + 117 * j, 900, 100]
        shapes += shape_xml(2 + j, name, box, stops, "lin", 0)
        cases.append({"name": name, "slide": len(slides) + 1, "box": box, "stops": [[p, c] for p, c in stops], "kind": "lin", "angle": 0})
    slides.append(SLIDE.format(shapes=shapes))
for k in range(0, len(BOXES), 4):
    shapes = ""
    for j, (name, stops, kind, angle) in enumerate(BOXES[k:k + 4]):
        box = [40 + 460 * (j % 2), 30 + 340 * (j // 2), 400, 300]
        shapes += shape_xml(2 + j, name, box, stops, kind, angle)
        cases.append({"name": name, "slide": len(slides) + 1, "box": box, "stops": [[p, c] for p, c in stops], "kind": kind, "angle": angle})
    slides.append(SLIDE.format(shapes=shapes))
write_deck("grad", slides, cases)

# ---- the angle deck: a straight ramp at eleven angles, scaled or not, in three box shapes
RAMP = [(0, K), (50000, G8), (100000, W)]
ANGLES = [7.5, 30, 45, 50, 60, 120, 135, 210, 225, 300, 315]
SHAPES = {"4x3": (280, 210, 3, 3), "2x3": (200, 300, 4, 2), "3x1": (420, 140, 2, 4)}   # w, h, columns, rows
ang_cases, ang_slides = [], []
for label, (bw, bh, cols, rows) in SHAPES.items():
    # `None`: no `scaled` attribute at all
    todo = [(angle, scaled) for scaled in (1, 0) for angle in ANGLES] + [(angle, None) for angle in (30, 45, 135)]
    per = cols * rows
    for k in range(0, len(todo), per):
        shapes = ""
        for j, (angle, scaled) in enumerate(todo[k:k + per]):
            box = [20 + (j % cols) * ((960 - 40) // cols), 20 + (j // cols) * ((720 - 40) // rows), bw, bh]
            name = f"{label}_{angle:g}_" + ("unscaled_attr_absent" if scaled is None else f"scaled{scaled}")
            shapes += shape_xml(2 + j, name, box, RAMP, "lin", angle, scaled)
            ang_cases.append({"name": name, "slide": len(ang_slides) + 1, "box": box, "angle": angle, "scaled": scaled})
        ang_slides.append(SLIDE.format(shapes=shapes))
write_deck("gradang", ang_slides, ang_cases)
