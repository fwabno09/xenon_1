"""How wide does PowerPoint set the text of a TABLE CELL -- kerning pairs, spaces -- against this engine? One single-column table per slide (one slide per size), one row per
string, no fill and no borders, cell margins 0, left aligned; the run carries a `kern` attribute (XENON_TW_KERN: 1200 default, `none` leaves it out, `0`). report_table_widths.py reads each
row's ink extent in the export and in this engine's render and prints the width difference. The twin of gen_width_decks.py, which sets the same strings in text boxes.

usage: python -I gen_table_width_decks.py OUT_DIR
Environment: XENON_TW_FACES (default "Arial,Calibri"), XENON_TW_SIZES (points, default 12,20), XENON_TW_STRINGS ("a|b|c"), XENON_TW_KERN, XENON_TW_NAME (default tw).
"""
import io
import os
import sys
import zipfile
from xml.sax.saxutils import escape

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.environ.get(
    "XENON_CALIB_TEMPLATE",
    os.path.join(HERE, "..", "..", "Test_Examples", "google_slides", "gslides_002_text_heavy_4sl.pptx"),
)
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
FACES = [f.strip() for f in os.environ.get("XENON_TW_FACES", "Arial,Calibri").split(",")]
SIZES_PT = [int(v) for v in os.environ.get("XENON_TW_SIZES", "12,20").split(",")]
STRINGS = os.environ.get("XENON_TW_STRINGS", "AVATAR WAVE|To Wave Type|Summary of Lower-Level Identity|office fifth affix|Typography Yo.|LTLTLT P. V. Y.|the quick brown fox|1234567890 $%&").split("|")
KERN = "" if os.environ.get("XENON_TW_KERN") == "none" else ' kern="%s"' % os.environ.get("XENON_TW_KERN", "1200")
NAME = os.environ.get("XENON_TW_NAME", "tw")
X0, Y0 = 500000, 300000
SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
NOLN = "".join(f'<a:{e} w="0"><a:noFill/></a:{e}>' for e in ("lnL", "lnR", "lnT", "lnB"))
CELL = ('<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn="l"/><a:r><a:rPr lang="en-US" sz="{sz}" b="0"{kern}><a:solidFill><a:srgbClr val="000000"/></a:solidFill>'
        '<a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></a:txBody><a:tcPr marL="0" marR="0" marT="0" marB="0">' + NOLN + '<a:noFill/></a:tcPr></a:tc>')
TABLE = """    <p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 1"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>
<p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="7000000" cy="{cy}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">
<a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="7000000"/></a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>
"""


def row_h_emu(sz_pt):
    return int(sz_pt * 12700 * 2.0)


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
            for i in range(len(SIZES_PT))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(SIZES_PT)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(SIZES_PT)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, sz in enumerate(SIZES_PT):
            h = row_h_emu(sz)
            rows = "".join(f'<a:tr h="{h}">' + CELL.format(sz=sz * 100, kern=KERN, face=face, text=escape(t)) + "</a:tr>" for t in STRINGS)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=TABLE.format(x=X0, y=Y0, cy=h * len(STRINGS), rows=rows)))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"{NAME}_{face.lower().replace(' ', '_')}.pptx")
    open(path, "wb").write(buf.getvalue())
    print(path)


for f in FACES:
    build(f)
