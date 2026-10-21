"""After which characters does PowerPoint allow a line break inside a word? One box per character c, holding "xx nnnnnnCnnnnnnnn" (C is the character under test) in a `wrap="square"` box whose width
fits the word "nnnnnnCnnnnnnnn" alone with XENON_BREAK_SLACK_PX (14) pixels to spare and not "xx nnnnnnCnnnnnnnn": a break after C puts "xx nnnnnnC" on line 1 (a wide first line), no break after C leaves "xx"
alone (a narrow one). report_breaks.py reads the right edge of line 1's ink in the export and in this engine's render and prints the verdict of each next to the character.

The widths are Calibri's own (read from `C:\\Windows\\Fonts\\calibri.ttf`: analysis only), in 20 pt, so the box is exact for the export and within a pixel for this engine's Carlito.

usage: python -I gen_break_decks.py OUT_DIR
"""
import io
import os
import sys
import zipfile
from xml.sax.saxutils import escape

from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.environ.get(
    "XENON_CALIB_TEMPLATE",
    os.path.join(HERE, "..", "..", "Test_Examples", "google_slides", "gslides_002_text_heavy_4sl.pptx"),
)
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
CHARS = "/\\-\u2010\u2011\u2013\u2014.,;:!?)(][}{@&|_+=*#%$~^'\"`<>\u00b0\u00b7\u2022\u2026\u00ad\u00a0\u2212\u00d7\u00f7\u201c\u201d\u2018\u2019\u00bb\u00ab\u2192\u00a9\u00ae\u2122\u00a7\u00b6"
CHARS += "0123456789"
SIZE_PT = 20
FONT = TTFont(r"C:\Windows\Fonts\calibri.ttf")
CMAP = FONT.getBestCmap()
HMTX = FONT["hmtx"]
UPEM = FONT["head"].unitsPerEm
PX_PER_EM = SIZE_PT * 96 / 72
SLACK_PX = float(os.environ.get("XENON_BREAK_SLACK_PX", "14"))  # room left beside the whole word (the prefix "xx " is wider than this, so the word never shares line 1 with it)
EMU_PER_PX = 9525


def width_px(s):
    return sum(HMTX[CMAP[ord(ch)]][0] for ch in s if ord(ch) in CMAP) / UPEM * PX_PER_EM


def box_width_emu(c):
    word = "nnnnnn" + c + "nnnnnnnn"
    return int((width_px(word) + SLACK_PX + 2 * 9.6) * EMU_PER_PX)  # + the 9.6 px insets of both sides


COLS, ROWS = 3, 10
COL_STEP, ROW_STEP = 3100000, 600000
SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
TEXT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Box {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="560000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="square" lIns="91440" tIns="45720" rIns="91440" bIns="45720" anchor="t"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="0" kern="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Calibri"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""

per_slide = COLS * ROWS
slides = [CHARS[i:i + per_slide] for i in range(0, len(CHARS), per_slide)]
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
    for i, chars in enumerate(slides):
        shapes = ""
        for j, c in enumerate(chars):
            col, row = j % COLS, j // COLS
            text = "xx " + "nnnnnn" + c + "nnnnnnnn"
            shapes += TEXT.format(id=2 + j, x=250000 + col * COL_STEP, y=150000 + row * ROW_STEP, cx=box_width_emu(c), sz=SIZE_PT * 100, text=escape(text))
        out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
        out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
open(os.path.join(OUT, "calib_breaks.pptx"), "wb").write(buf.getvalue())
with open(os.path.join(OUT, "meta_breaks.csv"), "w", encoding="utf-8") as f:
    f.write("slide,box,codepoint\n")
    for i, chars in enumerate(slides):
        for j, c in enumerate(chars):
            f.write(f"{i + 1},{j},{ord(c)}\n")
print(os.path.join(OUT, "calib_breaks.pptx"), len(CHARS), "characters on", len(slides), "slides")
