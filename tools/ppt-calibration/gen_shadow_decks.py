"""How does PowerPoint paint an `a:outerShdw` -- of a filled rectangle and of text? One slide per kind; each holds eight shapes whose
shadow blur radius / distance / direction / alpha step through a table. compare_shadow.py prints, per shape, the shadow's profile
(darkness along the offset direction, beyond the shape's own edge) in the export and in this engine's render.

usage: python -I gen_shadow_decks.py OUT_DIR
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
# (blurRad, dist, dir, alpha pct)
SETTINGS = [(0, 38100, 2700000, 100), (38100, 38100, 2700000, 100), (76200, 38100, 2700000, 100), (152400, 38100, 2700000, 100),
            (76200, 76200, 5400000, 100), (76200, 76200, 0, 100), (76200, 38100, 2700000, 50), (228600, 114300, 2700000, 60)]
if os.environ.get("XENON_SHADOW_RADII"):  # e.g. "40000,45720,50800,61925,...": eight blur radii in EMU, vertical offset, opaque
    SETTINGS = [(int(v), 0, 5400000, 100) for v in os.environ["XENON_SHADOW_RADII"].split(",")][:8]

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
SHDW = '<a:effectLst><a:outerShdw blurRad="{blur}" dist="{dist}" dir="{dir}" algn="tl" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="{alpha}"/></a:srgbClr></a:outerShdw></a:effectLst>'
RECT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Rect {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="1400000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="C00000"/></a:solidFill><a:ln><a:noFill/></a:ln>{eff}</p:spPr></p:sp>
"""
TEXT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="1400000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="45720" tIns="45720" rIns="45720" bIns="45720" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="4800" b="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill>{eff}<a:latin typeface="Arial"/></a:rPr><a:t>HIL</a:t></a:r></a:p></p:txBody></p:sp>
"""


def build():
    src = zipfile.ZipFile(TEMPLATE)
    slides = ["rect", "text"]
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
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, kind in enumerate(slides):
            shapes = ""
            for j, (blur, dist, direction, alpha) in enumerate(SETTINGS):
                col, row = j % 4, j // 4
                x = 300000 + col * 2200000
                y = 500000 + row * 1900000
                eff = SHDW.format(blur=blur, dist=dist, dir=direction, alpha=alpha * 1000)
                shapes += (RECT if kind == "rect" else TEXT).format(id=2 + j, x=x, y=y, eff=eff)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, os.environ.get("XENON_SHADOW_NAME", "shadow") + ".pptx")
    open(path, "wb").write(buf.getvalue())
    return path


print(build())
