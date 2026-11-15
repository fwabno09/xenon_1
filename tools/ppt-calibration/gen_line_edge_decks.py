"""Where does PowerPoint put the edges of a STRAIGHT LINE shape (`p:cxnSp`, `prstGeom prst="line"`), to the sub-pixel?

`gen_table_line_decks.py` found that a table's border line has both edges taken UP to the next quarter pixel across a horizontal line and the next eighth across a vertical one, and
never thinner than 1 px. Does a line shape do the same, or is it the crisp whole-pixel snap an ordinary shape's outline gets (and is it snapped at all: `lo_sd_slide-section-test_s13`'s thin
lines draw "slightly stepped")?

One slide per line width (0.5, 0.75, 1, 1.5, 2, 3 pt), black on a 1280 x 720 px page. In cell (col, row) of an 8 x 6 grid (150 x 110 px) a HORIZONTAL line starts at x = 20 + 150 col + fx_col
at y = 20 + 110 row + fy_row, 100 px long, and a VERTICAL one at x = 20 + 150 col + 120 + fx2_col from y = 20 + 110 row to 60 px below, with fx, fy, fx2 walking the eighths (`geometry`).
`report_line_edges.py` reads each line's two edges from the export's coverage.

usage: python -I gen_line_edge_decks.py OUT_DIR      (export at 1280 x 720: `export_slides.ps1 -Width 1280 -Height 720`)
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
EIGHTHS = [k / 8.0 for k in range(8)]

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
LINE = """    <p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="L {id}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="{w}" cap="flat"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></p:spPr></p:cxnSp>
"""


def emu(px):
    return round(px * EMU_PER_PX)


def geometry(col, row):
    """(hx, hy, hlen_px, vx, vy, vlen_px) in px for cell (col, row): horizontal line origin and length, vertical line origin and length."""
    fx = EIGHTHS[col]
    fy = EIGHTHS[(row * 3) % 8]
    fx2 = EIGHTHS[(col * 5 + 3) % 8]
    return emu(X0 + col * PITCH_X + fx) / EMU_PER_PX, emu(Y0 + row * PITCH_Y + fy) / EMU_PER_PX, 100.0, \
        emu(X0 + col * PITCH_X + 120 + fx2) / EMU_PER_PX, emu(Y0 + row * PITCH_Y) / EMU_PER_PX, 60.0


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
            shapes = ""
            k = 2
            for row in range(ROWS):
                for col in range(COLS):
                    hx, hy, hl, vx, vy, vl = geometry(col, row)
                    shapes += LINE.format(id=k, x=emu(hx), y=emu(hy), cx=emu(hl), cy=0, w=w)
                    shapes += LINE.format(id=k + 1, x=emu(vx), y=emu(vy), cx=0, cy=emu(vl), w=w)
                    k += 2
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "line_edges.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
