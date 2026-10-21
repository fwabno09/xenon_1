"""Where does PowerPoint draw an underline, a strikethrough and a double underline, and how thick? One slide per size, five rows of four boxes:
row 0 plain text (the baseline reference), row 1 `u="sng"`, row 2 `strike="sngStrike"`, row 3 `u="dbl"`, row 4 `u="heavy"`; the four columns are
regular and bold, each at two vertical phases of the box top (0 and 1/2 px). The plain boxes hold "HI"; the decorated ones "HI" and a tail of
no-break spaces, so the decoration can be read where there is no glyph ink at all. One deck per typeface.
report_underline.py reads the decoration's rows against the baseline of the plain box, in the export and in this engine's render.

usage: python -I gen_underline_decks.py OUT_DIR
  XENON_UL_FACES="Arial,Calibri"   typefaces (default: the five with glyph-zone tables)
  XENON_UL_SIZES="12,18,44"        sizes in pt
  XENON_UL_PPEMS="8-80"            instead: one slide per whole pixel size (size in pt = ppem * 0.75), a range or a list
  XENON_UL_NAME="uld"              prefix of the deck's file name and meta key (default ul)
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
FACES = os.environ.get("XENON_UL_FACES", "Arial,Calibri,Times New Roman,Courier New,Cambria").split(",")
NAME = os.environ.get("XENON_UL_NAME", "ul")


def ppem_list(spec):
    out = []
    for part in spec.split(","):
        lo, _, hi = part.partition("-")
        out += list(range(int(lo), int(hi or lo) + 1))
    return out


if os.environ.get("XENON_UL_PPEMS"):
    SIZES_CPT = [p * 75 for p in ppem_list(os.environ["XENON_UL_PPEMS"])]  # hundredths of a point: p px = p * 0.75 pt
else:
    SIZES_CPT = [int(v) * 100 for v in os.environ.get("XENON_UL_SIZES", "8,9,10,11,12,14,16,18,20,24,28,32,36,44,54").split(",")]
SPACE_EM = {"Arial": 0.278, "Calibri": 0.226, "Times New Roman": 0.25, "Courier New": 0.6, "Cambria": 0.22}  # the no-break space's advance, in em
TAIL_PX = 70  # the tail of no-break spaces is about this wide
EMU_PER_PX = 9525
X0, COL_W = 285750, 2200000  # 30 px; a column is 231 px
Y0, ROW_H = 285750, 1257300  # 30 px; a row is 132 px
# (bold, vertical phase in px) per column; rows: (label, extra rPr attributes)
COLUMNS = [(0, 0.0), (0, 0.5), (1, 0.0), (1, 0.5)]
ROWS = [("plain", ""), ("sng", ' u="sng"'), ("strike", ' strike="sngStrike"'), ("dbl", ' u="dbl"'), ("heavy", ' u="heavy"')]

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
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="2000000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="45720" tIns="45720" rIns="45720" bIns="0" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}"{extra}><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""


def text_for(face, sz_pt, row):
    """Row 0 is the plain reference "HI"; the decorated rows add a tail of no-break spaces about TAIL_PX wide."""
    if row == 0:
        return "HI"
    n = -(-TAIL_PX // int(SPACE_EM.get(face, 0.25) * sz_pt * 4 / 3) or 1)
    return "HI" + " " * max(2, min(40, n))


def key_of(face):
    return face.lower().replace(" ", "_")


def build(face):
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
            for i in range(len(SIZES_CPT))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(SIZES_CPT)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(SIZES_CPT)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, cpt in enumerate(SIZES_CPT):
            shapes, sid = "", 2
            for r, (_label, extra) in enumerate(ROWS):
                for c, (bold, phase) in enumerate(COLUMNS):
                    shapes += SHAPE.format(id=sid, x=X0 + c * COL_W, y=Y0 + r * ROW_H + round(phase * EMU_PER_PX), sz=cpt, b=bold, extra=extra, face=face, text=text_for(face, cpt / 100, r))
                    sid += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"{NAME}_{key_of(face)}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,slide,sz_pt\n")
    for face in FACES:
        print(build(face))
        for i, cpt in enumerate(SIZES_CPT):
            f.write(f"{NAME}_{key_of(face)},{face},{i + 1},{cpt / 100:g}\n")
