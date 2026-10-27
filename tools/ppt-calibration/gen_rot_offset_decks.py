"""How far is a ROTATED filled shape from where its exact geometry puts it, as a function of the rotation angle? `gen_shape_aa_decks.py` found that a
rect rotated 7.5 or 15 degrees sits (+0.094, +0.157) px from the exact geometry whatever its sub-pixel position, and 45 degrees (+0.063, +0.09);
axis-aligned shapes snap to whole pixels. One 4:3 slide per shape kind (rect, ellipse, triangle, diamond), each a grid of 9 x 6 black shapes: the
rotations 5, 10, ... 85 degrees (17) and 0, over three sizes (40, 60 and 100 px, always at the same sub-pixel position, a whole pixel), rotated
about their centres. report_rot_offset.py reads the export (coverage-weighted centroid against the exact centre).

usage: python -I gen_rot_offset_decks.py OUT_DIR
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
KINDS = [("rect", "rect"), ("ellipse", "ellipse"), ("triangle", "triangle"), ("diamond", "diamond")]
ANGLES = [0.0] + [5.0 * k for k in range(1, 18)]   # 0, 5, ..., 85
SIZES = [40, 60, 100]
COLS = 9
PITCH_X, PITCH_Y = 105, 110
X0, Y0 = 20, 25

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


def cells():
    """(index, angle, size) in grid order: 18 angles x 3 sizes = 54 cells, 9 per row."""
    out = []
    for s in SIZES:
        for a in ANGLES:
            out.append((a, s))
    return out


def position(i, size):
    col, row = i % COLS, i // COLS
    cx = X0 + col * PITCH_X + 50
    cy = Y0 + row * PITCH_Y + 50
    return cx - size // 2, cy - size // 2     # whole pixels: the centre is a whole pixel for an even size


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
        for i, (_name, prst) in enumerate(KINDS):
            shapes = ""
            for k, (angle, size) in enumerate(cells()):
                x, y = position(k, size)
                shapes += SHAPE.format(id=2 + k, x=x * EMU_PER_PX, y=y * EMU_PER_PX, cx=size * EMU_PER_PX, cy=size * EMU_PER_PX, prst=prst, rot=round(angle * 60000))
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "rot_offset.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


print(build())
