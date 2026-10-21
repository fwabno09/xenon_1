"""How does PowerPoint paint the `a:outerShdw` of TEXT? Three slides (28, 48 and 72 pt), each eight text boxes holding one bold black "I" over white; box 0 has no shadow
(the reference for the glyph's own ink), the others step the blur radius, distance, direction and alpha through a table. Every box sits at a whole-pixel offset, so the ink
is identical from box to box. report_text_shadow.py fits, per box, the shadow of the stem as the ink's profile shifted, blurred by a Gaussian and darkened.

usage: python -I gen_text_shadow_decks.py OUT_DIR
Environment: XENON_TSHADOW_COLOR (text colour, default 000000), XENON_TSHADOW_FACE (default Arial), XENON_TSHADOW_NAME (deck name, default tshadow),
XENON_TSHADOW_BOLD (1 or 0), XENON_TSHADOW_PLACE (rpr or sppr), XENON_TSHADOW_SIZES (sizes in hundredths of a point, one slide each; default 2800,4800,7200), XENON_TSHADOW_SETTINGS (blur:dist:dir:alpha;... or "none").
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
COLOR = os.environ.get("XENON_TSHADOW_COLOR", "000000")
FACE = os.environ.get("XENON_TSHADOW_FACE", "Arial")
NAME = os.environ.get("XENON_TSHADOW_NAME", "tshadow")
BOLD = os.environ.get("XENON_TSHADOW_BOLD", "1")
PLACE = os.environ.get("XENON_TSHADOW_PLACE", "rpr")  # "rpr": the effect on the run; "sppr": on the text box shape (no fill, no line)
SIZES = [2800, 4800, 7200]
if os.environ.get("XENON_TSHADOW_SIZES"):  # e.g. "1200,1800,2400": font sizes in hundredths of a point, one slide each
    SIZES = [int(v) for v in os.environ["XENON_TSHADOW_SIZES"].split(",")]
# (blurRad, dist, dir, alpha pct) -- None = no shadow (the ink reference)
SETTINGS = [None, (0, 38100, 2700000, 100), (12700, 38100, 2700000, 100), (25400, 38100, 2700000, 100), (38100, 38100, 2700000, 100),
            (38100, 38100, 0, 100), (38100, 38100, 5400000, 100), (63500, 63500, 2700000, 60)]
if os.environ.get("XENON_TSHADOW_SETTINGS"):  # "blur:dist:dir:alpha;..." (eight entries; "none" for the reference)
    SETTINGS = [None if t == "none" else tuple(int(v) for v in t.split(":")) for t in os.environ["XENON_TSHADOW_SETTINGS"].split(";")][:8]
COL_STEP, ROW_STEP, X0, Y0 = 2286000, 1905000, 285750, 476250  # 240 px, 200 px, 30 px, 50 px: whole-pixel boxes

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
TEXT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="1905000" cy="1524000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{sp_eff}</p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="190500" tIns="190500" rIns="45720" bIns="45720" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="{bold}"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill>{eff}<a:latin typeface="{face}"/></a:rPr><a:t>I</a:t></a:r></a:p></p:txBody></p:sp>
"""


def build():
    src = zipfile.ZipFile(TEMPLATE)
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
            for i in range(len(SIZES))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(SIZES)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(SIZES)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, sz in enumerate(SIZES):
            shapes = ""
            for j, st in enumerate(SETTINGS):
                col, row = j % 4, j // 4
                eff = "" if st is None else SHDW.format(blur=st[0], dist=st[1], dir=st[2], alpha=st[3] * 1000)
                shapes += TEXT.format(id=2 + j, x=X0 + col * COL_STEP, y=Y0 + row * ROW_STEP, sz=sz, eff=(eff if PLACE == "rpr" else ""),
                                      sp_eff=("<a:noFill/><a:ln><a:noFill/></a:ln>" + eff if PLACE == "sppr" else ""), color=COLOR, face=FACE, bold=BOLD)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, NAME + ".pptx")
    open(path, "wb").write(buf.getvalue())
    return path


print(build())
