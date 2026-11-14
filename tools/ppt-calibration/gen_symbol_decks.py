"""How far does PowerPoint advance past a character of a legacy SYMBOL font (`a:sym`), by font size?

`lo_sd_tdf106638` slide 1 sets `U+F0E0` (Wingdings' right arrow, hmtx advance 2006/2048 em) and a space in a run that names `a:sym typeface="Wingdings"`, then the
sentence in Arial. The engine, with the real advance, started the sentence 0.5 px early; one em fitted best. `GeomLec1` slide 7 is the same with Symbol's `U+F0DE`
(2021/2048 em). The fonts' `hdmx` tables (device advances at integer ppem) say 26 px for the arrow at 27 ppem and 8 px for Arial's space, which also adds up to
what fits: so is it the hinted device advance, a whole em, or the unhinted advance in master units? One 4:3 slide (960 x 720 px, 9525 EMU a pixel) per size, each four
black single-line boxes, no wrap, no insets, left at x = 50 px, in rows 150 px apart:
  A  Wingdings U+F0E0 + space, then "I" (a bar whose left edge is sharp), Arial
  B  Wingdings U+F0E0 straight into "I"
  C  Symbol    U+F0DE + space, then "I"
  D  Symbol    U+F0DE straight into "I"
`report_symbol.py` reads the export: the column where each "I" starts, minus the box's left edge.

usage: python -I gen_symbol_decks.py OUT_DIR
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
SIZES_PT = [10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 32, 36, 40, 48]
# (key, symbol face, code point, trailing space?)
BOXES = [("A", "Wingdings", 0xF0E0, True), ("B", "Wingdings", 0xF0E0, False), ("C", "Symbol", 0xF0DE, True), ("D", "Symbol", 0xF0DE, False)]
X0_PX = 50
ROW_PX = 150
Y0_PX = 30

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{key}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>
<a:p><a:pPr algn="l"/><a:r><a:rPr lang="en-US" sz="{sz}" dirty="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Arial"/><a:sym typeface="{face}"/></a:rPr><a:t>{sym}</a:t></a:r><a:r><a:rPr lang="en-US" sz="{sz}" dirty="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>I</a:t></a:r></a:p>
</p:txBody></p:sp>
"""


def make(size_pt):
    shapes = ""
    for k, (key, face, cp, space) in enumerate(BOXES):
        shapes += SHAPE.format(
            id=2 + k,
            key=key,
            x=X0_PX * EMU_PER_PX,
            y=(Y0_PX + k * ROW_PX) * EMU_PER_PX,
            cx=800 * EMU_PER_PX,
            cy=100 * EMU_PER_PX,
            sz=size_pt * 100,
            face=face,
            sym=chr(cp) + (" " if space else ""),
        )
    return SLIDE.format(shapes=shapes)


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(SIZES_PT)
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
        for i, size_pt in enumerate(SIZES_PT):
            out.writestr(f"ppt/slides/slide{i + 1}.xml", make(size_pt))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "symbol.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


print(build())
