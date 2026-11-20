"""How does PowerPoint shade a 3-D shape (`a:scene3d` + `a:sp3d`) seen through the front camera? Eleven decks of plain shapes, all but one under
`<a:camera prst="orthographicFront"/>` (what each one found is in this directory's README):

* `face3d.pptx`: small rectangles, one per light rig x material, a slide per base colour. The middle of each is the FACE colour (the surface that looks straight
  at the camera) under that rig and material. A last slide of controls says which markup switches the 3-D renderer on at all.
* `matcap3d.pptx`: discs whose circle bevel is as wide and as high as the disc's radius, i.e. HEMISPHERES. With a front orthographic camera and directional
  lights, shading depends on the surface normal only, so the picture of a hemisphere is the whole colour-by-normal map of its rig, material and base colour.
* `bevel3d.pptx`: wide rectangles (and a few other outlines) with every bevel preset at three sizes, a contour, an extrusion: the deck the model is checked on.
* `ramp3d.pptx`, `quant3d.pptx`: 86 and 256 grey levels under a handful of rig / material pairs: the exact arithmetic and rounding of a lit face.
* `ctrl3d.pptx`: what else the renderer touches: a backdrop behind the see-through materials, the outline, the text, a gradient fill, a turned shape.
* `profile3d.pptx`: every bevel preset 100 px wide and 10 px (then 30 px) high: lit cross-sections shallow enough to read as tilts.
* `side3d.pptx`: every bevel preset seen EDGE-ON (the camera turned 90 degrees about the vertical axis): the strip's outline is the bevel's profile.
* `thru3d.pptx`: the see-through materials as hemispheres over white and over a green backdrop: opacity by tilt.
* `flip3d.pptx`: a bevelled rectangle flipped: do the lights flip with it?
* `theme3d.pptx`: a theme whose third effect style carries the 3-D (as the Office theme's does): what of it a shape keeps when it sets something of its own.

usage: python -I gen_3d_decks.py OUT_DIR      (writes the decks and a `<deck>_cases.json` beside each: every case with its slide and its box in px)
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

RIGS = [
    "threePt", "balanced", "soft", "harsh", "flood", "contrasting", "morning", "sunrise", "sunset", "chilly", "freezing", "flat", "twoPt", "glow", "brightRoom",
    "legacyFlat1", "legacyFlat2", "legacyFlat3", "legacyFlat4", "legacyNormal1", "legacyNormal2", "legacyNormal3", "legacyNormal4",
    "legacyHarsh1", "legacyHarsh2", "legacyHarsh3", "legacyHarsh4",
]
MATERIALS = [
    "warmMatte", "matte", "plastic", "metal", "dkEdge", "softEdge", "flat", "softmetal", "clear", "powder", "translucentPowder",
    "legacyMatte", "legacyPlastic", "legacyMetal",
]
BEVELS = ["circle", "relaxedInset", "cross", "coolSlant", "angle", "softRound", "convex", "slope", "divot", "riblet", "hardEdge", "artDeco"]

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
<p:spPr><a:xfrm{turn}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{geom}"><a:avLst/></a:prstGeom>
{fill}{line}{effects}{three_d}</p:spPr>{style}{text}</p:sp>
"""
STYLE = ("""<p:style><a:lnRef idx="0"><a:srgbClr val="000000"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="000000"/></a:fillRef>"""
         """<a:effectRef idx="{idx}"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="000000"/></a:fontRef></p:style>""")
# the Office theme's own third effect style: a shadow, the threePt rig turned 20 degrees and a 5 pt x 2 pt circle bevel
THEME_3D = ('<a:effectStyle><a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="35000"/>'
            '</a:srgbClr></a:outerShdw></a:effectLst><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="0" rev="0"/></a:camera>'
            '<a:lightRig rig="threePt" dir="t"><a:rot lat="0" lon="0" rev="1200000"/></a:lightRig></a:scene3d><a:sp3d><a:bevelT w="63500" h="25400"/></a:sp3d></a:effectStyle>')

TEXT = """<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="ctr"/><a:lstStyle/>
<a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="2800" b="1"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody>"""


def three_d(case):
    """The `a:scene3d` and `a:sp3d` of a case (either may be left out by a control)."""
    out = ""
    if case.get("scene", True):
        rot = case.get("rot")
        rot_xml = '<a:rot lat="%d" lon="%d" rev="%d"/>' % tuple(rot) if rot else ""
        cam = case.get("camera_rot")       # the CAMERA turned (lat, lon, rev): a side view shows a bevel's profile as its silhouette
        cam_xml = '<a:camera prst="orthographicFront"><a:rot lat="%d" lon="%d" rev="%d"/></a:camera>' % tuple(cam) if cam else '<a:camera prst="orthographicFront"/>'
        out += '<a:scene3d>%s<a:lightRig rig="%s" dir="%s">%s</a:lightRig></a:scene3d>' % (cam_xml, case["rig"], case.get("dir", "t"), rot_xml)
    if case.get("sp3d", True):
        attrs = ""
        if case.get("extrusion"):
            attrs += ' extrusionH="%d"' % case["extrusion"]
        if case.get("contour"):
            attrs += ' contourW="%d"' % case["contour"]
        if case.get("material"):
            attrs += ' prstMaterial="%s"' % case["material"]
        kids = ""
        for tag in ("bevelT", "bevelB"):
            b = case.get(tag)
            if b:
                kids += '<a:%s w="%d" h="%d" prst="%s"/>' % (tag, b[1], b[2], b[0])
        if case.get("contour"):
            kids += '<a:contourClr><a:srgbClr val="%s"/></a:contourClr>' % case.get("contour_clr", "FF0000")
        out += "<a:sp3d%s>%s</a:sp3d>" % (attrs, kids) if kids else "<a:sp3d%s/>" % attrs
    return out


def shape_xml(ident, case):
    x, y, w, h = case["box"]
    fill = case.get("fill_xml") or '<a:solidFill><a:srgbClr val="%s"/></a:solidFill>' % case["fill"]
    line = '<a:ln w="%d"><a:solidFill><a:srgbClr val="%s"/></a:solidFill></a:ln>' % tuple(case["line"]) if case.get("line") else "<a:ln><a:noFill/></a:ln>"
    text = TEXT.format(colour=case["text"][1], text=case["text"][0]) if case.get("text") else ""
    turn = (' rot="%d"' % round(case["turn"] * 60000) if case.get("turn") else "") + case.get("flip", "")
    flat = case.get("plain")       # a backdrop: no 3-D markup at all
    return SHAPE.format(
        id=ident, name=case["name"], x=x * EMU_PER_PX, y=y * EMU_PER_PX, cx=w * EMU_PER_PX, cy=h * EMU_PER_PX,
        geom=case.get("geom", "rect"), fill=fill, line=line, text=text, turn=turn, three_d="" if flat else three_d(case),
        effects=case.get("effects", ""), style=STYLE.format(idx=case["style"]) if case.get("style") else "",
    )


def write_deck(stem, slides, cases, theme_3d=False):
    src = zipfile.ZipFile(TEMPLATE)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for info in src.infolist():
            name = info.filename
            if name.startswith("ppt/slides/") or name in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
                continue
            data = src.read(name)
            if theme_3d and name.startswith("ppt/theme/") and name.endswith(".xml"):
                text = data.decode("utf-8")
                plain = "<a:effectStyle><a:effectLst/></a:effectStyle>"
                last = text.rindex(plain)
                data = (text[:last] + THEME_3D + text[last + len(plain):]).encode("utf-8")
            out.writestr(name, data)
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


def pack(per_slide_cases):
    """[[case, ...] per slide] -> (slides xml, flat case list with the slide number filled in)."""
    slides, flat = [], []
    for group in per_slide_cases:
        shapes = ""
        for j, case in enumerate(group):
            case["slide"] = len(slides) + 1
            shapes += shape_xml(2 + j, case)
            flat.append(case)
        slides.append(SLIDE.format(shapes=shapes))
    return slides, flat


TINY = ("circle", 12700, 12700)   # a 1.33 px bevel: enough to make the shape 3-D without touching its middle

# ---- face3d: 27 rigs across, 14 materials down, one slide per base colour
BASES = ["FFFFFF", "000000", "808080", "404040", "4F81BD", "FFC000"]
groups = []
for base in BASES:
    group = []
    for mi, material in enumerate(MATERIALS):
        for ri, rig in enumerate(RIGS):
            group.append({
                "name": f"face_{base}_{rig}_{material}", "box": [15 + 34 * ri, 14 + 50 * mi, 32, 46], "fill": base, "rig": rig, "material": material,
                "bevelT": TINY,
            })
    groups.append(group)
# the controls: what switches the 3-D renderer on? Same blue, rig chilly; rows = eight markup variants, columns = six materials
CONTROL_MATERIALS = ["warmMatte", "plastic", "metal", "dkEdge", "translucentPowder", "flat"]
VARIANTS = [
    ("tiny_bevel", {"bevelT": TINY}),
    ("material_only", {}),
    ("scene_only", {"sp3d": False}),
    ("sp3d_only", {"scene": False, "bevelT": TINY}),
    ("extrusion_only", {"extrusion": 76200}),
    ("contour_only", {"contour": 25400}),
    ("corpus_bevel", {"bevelT": ("circle", 63500, 25400)}),
    ("plain", {"scene": False, "sp3d": False}),
]
group = []
for vi, (label, extra) in enumerate(VARIANTS):
    for mi, material in enumerate(CONTROL_MATERIALS):
        case = {"name": f"control_{label}_{material}", "box": [30 + 150 * mi, 20 + 85 * vi, 130, 70], "fill": "4F81BD", "rig": "chilly", "material": material}
        case.update(extra)
        group.append(case)
groups.append(group)
slides, cases = pack(groups)
write_deck("face3d", slides, cases)

# ---- matcap3d: hemispheres (a disc of diameter D whose circle bevel is D/2 wide and D/2 high)
D = 150
HEMI = ("circle", D // 2 * EMU_PER_PX, D // 2 * EMU_PER_PX)
MID = "404040"      # dark enough that no rig clips it: white saturates over half a hemisphere under most rigs
todo = []
for rig in RIGS:                                   # every rig: the matte material (no highlight at all) on the mid grey, the light alone ...
    todo.append({"name": f"mc_{rig}_matte_{MID}", "fill": MID, "rig": rig, "material": "matte"})
for rig in RIGS:                                   # ... and the default material on black: what the surface adds whatever its colour
    todo.append({"name": f"mc_{rig}_default_000000", "fill": "000000", "rig": rig})
PROBE_RIGS = ["threePt", "harsh", "soft", "chilly", "flat", "twoPt", "contrasting", "glow"]
for rig in PROBE_RIGS:                             # every material under eight rigs, on the mid grey and on black
    for material in MATERIALS:
        for base in (MID, "000000"):
            name = f"mc_{rig}_{material}_{base}"
            if all(c["name"] != name for c in todo):
                todo.append({"name": name, "fill": base, "rig": rig, "material": material})
for direction in ("tl", "l", "bl", "b", "br", "r", "tr"):   # the rig turned by its `dir`
    todo.append({"name": f"mc_threePt_matte_{MID}_dir_{direction}", "fill": MID, "rig": "threePt", "material": "matte", "dir": direction})
for label, rot in (("rev20", (0, 0, 1200000)), ("rev90", (0, 0, 5400000)), ("rev180", (0, 0, 10800000)), ("lat30", (1800000, 0, 0)), ("lon30", (0, 1800000, 0))):
    todo.append({"name": f"mc_threePt_matte_{MID}_{label}", "fill": MID, "rig": "threePt", "material": "matte", "rot": rot})
for base in ("808080", "202020", "4F81BD", "FFC000", "C0504D", "9BBB59"):   # is the shading proportional to the base colour?
    todo.append({"name": f"mc_threePt_matte_{base}", "fill": base, "rig": "threePt", "material": "matte"})
    todo.append({"name": f"mc_threePt_default_{base}", "fill": base, "rig": "threePt"})
    todo.append({"name": f"mc_threePt_metal_{base}", "fill": base, "rig": "threePt", "material": "metal"})
    todo.append({"name": f"mc_chilly_translucentPowder_{base}", "fill": base, "rig": "chilly", "material": "translucentPowder"})
PER = 6 * 4
groups = []
for k in range(0, len(todo), PER):
    group = []
    for j, case in enumerate(todo[k:k + PER]):
        case["box"] = [8 + 158 * (j % 6), 12 + 176 * (j // 6), D, D]
        case["geom"] = "ellipse"
        case["bevelT"] = HEMI
        group.append(case)
    groups.append(group)
slides, cases = pack(groups)
write_deck("matcap3d", slides, cases)

# ---- bevel3d: every bevel preset at three sizes on a wide rectangle, then other outlines, contours and an extrusion
SIZES = [(381000, 152400), (381000, 381000), (63500, 25400)]      # 40 x 16 px, 40 x 40 px, and the Office theme's own 5 pt x 2 pt
todo = []
for w, h in SIZES:
    for preset in BEVELS:
        todo.append({"name": f"bv_{preset}_{w}_{h}", "fill": "808080", "rig": "threePt", "bevelT": (preset, w, h)})
for preset, w, h in (("softRound", 127000, 25400), ("softRound", 25400, 6350), ("circle", 50800, 16510), ("circle", 127000, 63500), ("relaxedInset", 127000, 25400),
                     ("artDeco", 25400, 55880), ("circle", 88900, 88900), ("circle", 50800, 50800)):
    todo.append({"name": f"bv_corpus_{preset}_{w}_{h}", "fill": "808080", "rig": "threePt", "bevelT": (preset, w, h)})
for geom in ("ellipse", "roundRect", "triangle", "diamond", "hexagon", "rightArrow", "donut", "star5"):
    todo.append({"name": f"bv_geom_{geom}", "fill": "808080", "rig": "threePt", "geom": geom, "bevelT": ("circle", 190500, 76200)})
todo.append({"name": "bv_contour_25400", "fill": "808080", "rig": "threePt", "contour": 25400, "bevelT": ("circle", 63500, 25400)})
todo.append({"name": "bv_contour_only_76200", "fill": "808080", "rig": "threePt", "contour": 76200})
todo.append({"name": "bv_extrusion_76200", "fill": "808080", "rig": "threePt", "extrusion": 76200, "bevelT": ("circle", 63500, 25400)})
todo.append({"name": "bv_bottom_only", "fill": "808080", "rig": "threePt", "bevelB": ("circle", 381000, 152400)})
todo.append({"name": "bv_top_and_bottom", "fill": "808080", "rig": "threePt", "bevelT": ("circle", 381000, 152400), "bevelB": ("angle", 381000, 152400)})
todo.append({"name": "bv_wider_than_half", "fill": "808080", "rig": "threePt", "bevelT": ("circle", 1524000, 152400)})
for base in ("FFFFFF", "4F81BD", "FFC000"):
    todo.append({"name": f"bv_circle_base_{base}", "fill": base, "rig": "threePt", "bevelT": ("circle", 381000, 152400)})
PER = 3 * 3
groups = []
for k in range(0, len(todo), PER):
    group = []
    for j, case in enumerate(todo[k:k + PER]):
        case["box"] = [20 + 312 * (j % 3), 20 + 232 * (j // 3), 280, 200]
        group.append(case)
    groups.append(group)
slides, cases = pack(groups)
write_deck("bevel3d", slides, cases)

# ---- ramp3d: 86 greys (0, 3, .. 255) under thirteen rig / material pairs: the exact arithmetic of a lit face
RAMP_ROWS = [
    ("harsh", "matte"), ("flood", "matte"), ("threePt", "matte"), ("balanced", "matte"), ("soft", "matte"), ("morning", "matte"), ("legacyNormal2", "matte"),
    ("legacyHarsh2", "matte"), ("threePt", "warmMatte"), ("threePt", "softmetal"), ("threePt", "legacyMetal"), ("contrasting", "powder"), ("twoPt", "plastic"),
]
group = []
for ri, (rig, material) in enumerate(RAMP_ROWS):
    for gi, grey in enumerate(range(0, 256, 3)):
        group.append({
            "name": f"ramp_{rig}_{material}_{grey}", "box": [7 + 11 * gi, 10 + 54 * ri, 11, 50], "fill": "%02X%02X%02X" % (grey, grey, grey), "rig": rig,
            "material": material, "bevelT": TINY, "grey": grey,
        })
slides, cases = pack([group])
write_deck("ramp3d", slides, cases)

# ---- ctrl3d: what else the 3-D renderer touches -- a backdrop behind the see-through materials, the outline, the text, a gradient fill, a turned shape
BEVEL = ("circle", 63500, 25400)
SEE_THROUGH = ["plastic", "clear", "translucentPowder", "powder", "flat", "softEdge"]
groups = []
group = [{"name": "backdrop_green", "box": [20, 20, 920, 150], "fill": "00B050", "plain": True}]       # the top half of each shape lies on green, the bottom half on white
for i, material in enumerate(SEE_THROUGH):
    group.append({"name": f"over_{material}", "box": [40 + 150 * i, 95, 120, 150], "fill": "808080", "rig": "threePt", "material": material, "bevelT": BEVEL})
group.append({"name": "backdrop_blue", "box": [20, 290, 920, 150], "fill": "4F81BD", "plain": True})
for i, material in enumerate(SEE_THROUGH):
    group.append({"name": f"over2_{material}", "box": [40 + 150 * i, 365, 120, 150], "fill": "FFC000", "rig": "contrasting", "material": material, "bevelT": BEVEL})
for i, material in enumerate(["clear", "translucentPowder", "powder"]):       # no bevel at all: scene3d + material only
    group.append({"name": f"over3_{material}_nobevel", "box": [40 + 150 * i, 560, 120, 130], "fill": "808080", "rig": "threePt", "material": material})
groups.append(group)
GRAD = ('<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:srgbClr val="202020"/></a:gs><a:gs pos="50000"><a:srgbClr val="808080"/></a:gs>'
        '<a:gs pos="100000"><a:srgbClr val="E0E0E0"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>')
group = []
for i, (rig, material) in enumerate([("harsh", "matte"), ("threePt", "warmMatte"), ("chilly", "translucentPowder"), ("flat", "plastic")]):
    x = 20 + 235 * i
    group.append({"name": f"line_{rig}_{material}", "box": [x, 20, 200, 120], "fill": "808080", "rig": rig, "material": material, "bevelT": BEVEL, "line": (57150, "FF0000")})
    group.append({"name": f"text_{rig}_{material}", "box": [x, 170, 200, 120], "fill": "4F81BD", "rig": rig, "material": material, "bevelT": BEVEL, "text": ("HEH", "FFFFFF")})
    group.append({"name": f"textdark_{rig}_{material}", "box": [x, 320, 200, 120], "fill": "DDDDDD", "rig": rig, "material": material, "bevelT": BEVEL, "text": ("HEH", "C00000")})
    group.append({"name": f"grad_{rig}_{material}", "box": [x, 470, 200, 100], "fill": "808080", "fill_xml": GRAD, "rig": rig, "material": material, "bevelT": BEVEL})
    group.append({"name": f"gradplain_{rig}_{material}", "box": [x, 590, 200, 100], "fill": "808080", "fill_xml": GRAD, "plain": True})
groups.append(group)
group = []
for i, turn in enumerate([0, 90, 180, 270, 45, 30]):                          # do the lights turn with the shape?
    group.append({"name": f"turn_{turn}", "box": [40 + 300 * (i % 3), 50 + 330 * (i // 3), 240, 160], "fill": "808080", "rig": "threePt", "material": "matte",
                  "bevelT": ("circle", 190500, 76200), "turn": turn})
groups.append(group)
slides, cases = pack(groups)
write_deck("ctrl3d", slides, cases)

# ---- profile3d: every bevel preset 100 px wide and 10 px (then 30 px) high: shallow enough that every part of the profile is a readable tilt
todo = []
for h in (95250, 285750):
    for preset in BEVELS:
        todo.append({"name": f"pf_{preset}_952500_{h}", "fill": "808080", "rig": "threePt", "bevelT": (preset, 952500, h)})
groups = []
for k in range(0, len(todo), 4):
    group = []
    for j, case in enumerate(todo[k:k + 4]):
        case["box"] = [20 + 470 * (j % 2), 20 + 350 * (j // 2), 440, 320]
        group.append(case)
    groups.append(group)
slides, cases = pack(groups)
write_deck("profile3d", slides, cases)

# ---- quant3d: all 256 levels, 3 px a level, under eight rig / material pairs (an extrusion makes the shape 3-D and leaves its face whole): the rounding
QUANT_ROWS = [
    ("contrasting", "matte", "grey"), ("harsh", "matte", "grey"), ("threePt", "matte", "grey"), ("threePt", "warmMatte", "grey"), ("flood", "matte", "grey"),
    ("legacyNormal2", "matte", "grey"), ("harsh", "matte", "red"), ("harsh", "matte", "mixed"),
]
group = []
for ri, (rig, material, kind) in enumerate(QUANT_ROWS):
    for v in range(256):
        fill = {"grey": "%02X%02X%02X" % (v, v, v), "red": "%02X0000" % v, "mixed": "%02X%02X80" % (v, 255 - v)}[kind]
        group.append({"name": f"quant_{rig}_{material}_{kind}_{v}", "box": [96 + 3 * v, 12 + 88 * ri, 3, 80], "fill": fill, "rig": rig, "material": material,
                      "extrusion": 12700, "level": v, "kind": kind})
slides, cases = pack([group])
write_deck("quant3d", slides, cases)

# ---- side3d: every bevel preset seen EDGE-ON (the camera turned 90 degrees about the vertical axis): a 300 x 400 px rectangle with a bevel 150 px wide and
# 150 px high on a 60 px extrusion shows as a strip whose front outline, near its top and bottom ends, is the bevel's profile itself
todo = []
for preset in BEVELS:
    todo.append({"name": f"side_{preset}", "fill": "808080", "rig": "flat", "material": "matte", "bevelT": (preset, 1428750, 1428750), "extrusion": 571500,
                 "camera_rot": (0, 5400000, 0)})
for preset in ("circle", "angle", "softRound", "relaxedInset"):      # the same, half as high: how h scales the profile
    todo.append({"name": f"side_{preset}_h75", "fill": "808080", "rig": "flat", "material": "matte", "bevelT": (preset, 1428750, 714375), "extrusion": 571500,
                 "camera_rot": (0, 5400000, 0)})
groups = []
for k in range(0, len(todo), 2):         # two to a slide: the strip stands from the box's centre line 210 px to the right
    group = []
    for j, case in enumerate(todo[k:k + 2]):
        case["box"] = [90 + 480 * j, 160, 300, 400]
        group.append(case)
    groups.append(group)
slides, cases = pack(groups)
write_deck("side3d", slides, cases)

# ---- thru3d: the see-through materials as hemispheres over white and over a green backdrop, on grey and on black: opacity by tilt
todo = []
backs = []
for row, (rig, base) in enumerate([("threePt", "404040"), ("threePt", "000000"), ("chilly", "404040"), ("chilly", "000000")]):
    for col, material in enumerate(["clear", "translucentPowder", "powder"]):
        for k, over in enumerate(("white", "green")):
            x, y = 8 + 158 * (2 * col + k), 12 + 176 * row
            if over == "green":
                backs.append({"name": f"back_{row}_{col}", "box": [x - 4, y - 4, D + 8, D + 8], "fill": "00B050", "plain": True})
            todo.append({"name": f"thru_{rig}_{material}_{base}_{over}", "box": [x, y, D, D], "fill": base, "rig": rig, "material": material, "geom": "ellipse",
                         "bevelT": HEMI})
slides, cases = pack([backs + todo])
write_deck("thru3d", slides, cases)

# ---- flip3d: a bevelled rectangle flipped: do the lights flip with it?
group = []
for i, (label, flip) in enumerate([("none", ""), ("flipH", ' flipH="1"'), ("flipV", ' flipV="1"'), ("both", ' flipH="1" flipV="1"')]):
    group.append({"name": f"flip_{label}", "box": [40 + 460 * (i % 2), 40 + 340 * (i // 2), 400, 280], "fill": "808080", "rig": "threePt", "material": "matte",
                  "bevelT": ("circle", 381000, 152400), "flip": flip})
slides, cases = pack([group])
write_deck("flip3d", slides, cases)

# ---- theme3d: the THEME's third effect style carries the 3-D (as the Office theme's does): what of it does a shape keep when it sets something of its own?
PLAIN_NO_3D = {"scene": False, "sp3d": False}
SHADOW = ('<a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000" algn="tl" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr>'
          '</a:outerShdw></a:effectLst>')
THEME_CASES = [
    ("style_only", {"style": 3, **PLAIN_NO_3D}),
    ("style_and_empty_effect_list", {"style": 3, "effects": "<a:effectLst/>", **PLAIN_NO_3D}),
    ("style_and_own_shadow", {"style": 3, "effects": SHADOW, **PLAIN_NO_3D}),
    ("style_and_own_scene", {"style": 3, "rig": "harsh", "sp3d": False}),
    ("style_and_own_sp3d", {"style": 3, "scene": False, "material": "plastic", "bevelT": ("angle", 190500, 76200)}),
    ("style_and_empty_sp3d", {"style": 3, "scene": False}),
    ("style_2_no_3d", {"style": 2, **PLAIN_NO_3D}),
    ("no_style_scene_only", {"rig": "threePt", "sp3d": False}),
    ("no_style_plain", dict(PLAIN_NO_3D)),
]
group = []
for i, (label, extra) in enumerate(THEME_CASES):
    case = {"name": f"theme_{label}", "box": [40 + 310 * (i % 3), 40 + 230 * (i // 3), 240, 160], "fill": "808080", "rig": "threePt"}
    case.update(extra)
    group.append(case)
slides, cases = pack([group])
write_deck("theme3d", slides, cases, theme_3d=True)
