"""At what box width does PowerPoint keep the last word of a line on the line? Per string, boxes of `wrap="square"` with NO insets whose widths
step by one master unit (1/576 in = 1/6 px) around the string's advance width (A, summed here from the real face's table the way the engine
does: each glyph's advance rounded to whole master units, pair kerning from the face's `kern` table), as many to a slide as fit. A box keeps "WORD1 WORD2" on one line
or breaks before WORD2; report_wrap_threshold.py reads which, in the export and in this engine's render, and prints the smallest width that fits as an
offset from A. A last glyph that overhangs its advance (an italic 'f' or 'j') versus one that does not shows whether the fit counts ink or advance.

usage: python -I gen_wrap_threshold_decks.py OUT_DIR
  XENON_WRAP_STRINGS="LOA of|LOA oz"  strings (default below)   XENON_WRAP_SIZE=20   size in pt
  XENON_WRAP_STYLES="arial_bi,arial_r"  styles (default: all)   XENON_WRAP_NAME=wrp   prefix of deck file and meta key
  XENON_WRAP_RANGE="-12,11"  box widths from A+lo to A+hi master units (default -12,11)
  XENON_WRAP_COMPAT=1  set bodyPr compatLnSpc="1" (or "0"); unset leaves the attribute out
  XENON_WRAP_WARP=1  add the bodyPr child a:prstTxWarp prst="textNoShape" (the master title placeholder has it)
  XENON_WRAP_INS=91440  left/right inset in EMU (the inner width is still A+k)   XENON_WRAP_ALGN=ctr  paragraph alignment
Needs fontTools and the real faces in C:\\Windows\\Fonts (analysis only).
"""
import io
import math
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
NAME = os.environ.get("XENON_WRAP_NAME", "wrp")
INS = int(os.environ.get("XENON_WRAP_INS", "0"))  # left and right inset in EMU; the INNER width is what steps
WARP = '<a:prstTxWarp prst="textNoShape"><a:avLst/></a:prstTxWarp>' if os.environ.get("XENON_WRAP_WARP") else ""  # the master title's bodyPr child
ALGN = os.environ.get("XENON_WRAP_ALGN", "l")  # paragraph alignment l / ctr / r
COMPAT = ' compatLnSpc="%s"' % os.environ["XENON_WRAP_COMPAT"] if os.environ.get("XENON_WRAP_COMPAT") else ""  # "0" / "1": the bodyPr attribute
SIZE_PT = float(os.environ.get("XENON_WRAP_SIZE", "20"))
STRINGS = os.environ.get("XENON_WRAP_STRINGS", "LOA of|LOA oz|LOA ox|LOA ol|LOA oj|LOA oy|Tag of|Tag oz").split("|")
# key, face, font file, bold, italic
STYLES = [("arial_r", "Arial", "arial.ttf", 0, 0), ("arial_i", "Arial", "ariali.ttf", 0, 1), ("arial_b", "Arial", "arialbd.ttf", 1, 0),
          ("arial_bi", "Arial", "arialbi.ttf", 1, 1), ("times_i", "Times New Roman", "timesi.ttf", 0, 1), ("calibri_i", "Calibri", "calibrii.ttf", 0, 1)]
if os.environ.get("XENON_WRAP_STYLES"):
    STYLES = [s for s in STYLES if s[0] in os.environ["XENON_WRAP_STYLES"].split(",")]
LO, HI = (int(v) for v in os.environ.get("XENON_WRAP_RANGE", "-12,11").split(","))
EMU_PER_MU = 1587.5  # 1/576 in
X0, Y0 = 285750, 285750

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="TextBox {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="square" lIns="{ins}" tIns="0" rIns="{ins}" bIns="0" anchor="t"{compat}>{warp}</a:bodyPr><a:p><a:pPr algn="{algn}"/><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}" i="{i}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""


def rd(x):
    return math.floor(x + 0.5)


def advance_mu(font, text, sz_pt):
    """The engine's line advance in whole master units: each glyph's advance (with the pair kerning after it) -> EMU -> master units, rounded each."""
    cmap, hm = font.getBestCmap(), font["hmtx"]
    kern = {}
    if "kern" in font:
        for st in font["kern"].kernTables:
            kern.update(st.kernTable)
    gl = [cmap[ord(c)] for c in text]
    total = 0
    for i, g in enumerate(gl):
        units = hm[g][0] + (kern.get((g, gl[i + 1]), 0) if i + 1 < len(gl) else 0)
        emu = rd(units * (sz_pt * 100) * 127 / font["head"].unitsPerEm)
        total += rd(emu * 2 / 3175)
    return total


def layout(a_mu):
    """(columns, rows) of boxes that fit a 960 x 720 px slide for a string of advance a_mu at this size: a box is as wide as the string and two lines tall."""
    box_w = a_mu / 6 + 4
    cols = max(1, int(900 // (box_w + 12)))
    rows = max(1, int(690 // (2.35 * SIZE_PT * 96 / 72)))
    return cols, rows


def build(key, face, fontfile, bold, italic, base):
    src = zipfile.ZipFile(TEMPLATE)
    buf = io.BytesIO()
    plan = []  # (string index, first offset, count, cols, rows) per slide
    for i in range(len(STRINGS)):
        cols, rows = layout(base[i])
        per = cols * rows
        k = LO
        while k <= HI:
            plan.append((i, k, min(per, HI - k + 1), cols, rows))
            k += per
    n = len(plan)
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
        for si, (i, k0, count, cols, rows) in enumerate(plan):
            text, a_mu = STRINGS[i], base[i]
            cell_w = round((a_mu / 6 + 12) * 9525)
            cell_h = round(2.35 * SIZE_PT * 96 / 72 * 9525)
            shapes = ""
            for j in range(count):
                width_mu = a_mu + k0 + j  # master units around the advance width
                col, row = j % cols, j // cols
                shapes += SHAPE.format(id=2 + j, x=X0 + col * cell_w, y=Y0 + row * cell_h, cx=round(width_mu * EMU_PER_MU) + 2 * INS, cy=cell_h - 100000,
                                       sz=round(SIZE_PT * 100), b=bold, i=italic, face=face, text=escape(text), compat=COMPAT, ins=INS, algn=ALGN, warp=WARP)
            out.writestr(f"ppt/slides/slide{si + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{si + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"{NAME}_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path, plan


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,italic,slide,text,advance_mu,sz_pt,first_offset,count,cols,rows\n")
    for key, face, fontfile, bold, italic in STYLES:
        font = TTFont("C:/Windows/Fonts/" + fontfile)
        base = [advance_mu(font, t, SIZE_PT) for t in STRINGS]
        path, plan = build(key, face, fontfile, bold, italic, base)
        print(path)
        for si, (i, k0, count, cols, rows) in enumerate(plan):
            f.write(f"{NAME}_{key},{face},{bold},{italic},{si + 1},{STRINGS[i]},{base[i]},{SIZE_PT:g},{k0},{count},{cols},{rows}\n")
