"""Where does PowerPoint put a table's border lines, to the sub-pixel?

`poi_present1` is a one-row table in `Medium Style 2 - Accent 1` at y = 146.667 px, 38.94 px tall, its borders white: the engine's left and right lines are PowerPoint's
to the pixel, but PowerPoint's top line covers 0.25 of row 147 where the engine's covers 0.16, and its 3 pt (4 px) bottom line starts at y = 183.75 where the engine's starts
at 183.5, the exact edge being 185.6 (so a line from 183.6). Is a line's start edge ceiled to a quarter pixel?

One slide per line width (0.5, 0.75, 1, 1.5, 2, 3 pt, i.e. 0.67 to 4 px), 8 columns x 6 rows of one-cell tables with explicit black cell borders on all four sides and no style,
on a 1280 x 720 px page (9,525 EMU a pixel). Table (i, j) starts at x = 20 + 150 i + fx_i and y = 20 + 110 j + fy_j px with fx, fy walking the eighths, is 100 + gw_i wide and
60 + gh_j tall with the extra also on the eighths: every (position, size) fraction in both axes. `report_table_borders.py` reads each edge from the export's coverage.

usage: python -I gen_table_line_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
OUT = sys.argv[1] if len(sys.argv) > 1 else "."
EMU_PER_PX = 9525
WIDTHS = [("w05", 6350), ("w075", 9525), ("w10", 12700), ("w15", 19050), ("w20", 25400), ("w30", 38100)]
COLS, ROWS = 8, 6
PITCH_X, PITCH_Y = 150, 110
X0, Y0 = 20, 20

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
LINE = '<a:{edge} w="{w}" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:prstDash val="solid"/></a:{edge}>'
TABLE = """    <p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="T {id}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>
<p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="{cx}"/></a:tblGrid>
<a:tr h="{cy}"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US" sz="100"/></a:p></a:txBody><a:tcPr marL="0" marR="0" marT="0" marB="0">{lines}<a:noFill/></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>
"""
EIGHTHS = [k / 8.0 for k in range(8)]


def emu(px):
    return round(px * EMU_PER_PX)


def geometry(col, row):
    """(x, y, cx, cy) in EMU of the table in cell (col, row): position and size both walk the eighths."""
    fx = EIGHTHS[col]
    fy = EIGHTHS[(row * 3) % 8]
    gw = EIGHTHS[(col * 5 + 3) % 8]
    gh = EIGHTHS[(row * 5 + 1) % 8]
    return emu(X0 + col * PITCH_X + fx), emu(Y0 + row * PITCH_Y + fy), emu(100 + gw), emu(60 + gh)


def build():
    src = zipfile.ZipFile(TEMPLATE)
    n = len(WIDTHS)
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
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(n):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, (_name, w) in enumerate(WIDTHS):
            lines = "".join(LINE.format(edge=e, w=w) for e in ("lnL", "lnR", "lnT", "lnB"))
            shapes = ""
            k = 2
            for row in range(ROWS):
                for col in range(COLS):
                    x, y, cx, cy = geometry(col, row)
                    shapes += TABLE.format(id=k, x=x, y=y, cx=cx, cy=cy, lines=lines)
                    k += 1
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "table_lines.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
