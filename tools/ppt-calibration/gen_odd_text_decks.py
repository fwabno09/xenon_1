"""Where do PowerPoint's text baselines land on a slide whose height the export rounds UP (see `gen_odd_scan_decks.py`)?

One slide at 8,640,763 x 5,759,450 EMU (907.17 x 604.67 px, exported at 907 x 605), 40 single-line text boxes of "HHHH" (Arial 18 pt, black, no insets, no wrap) at tops
`8 + 14 * k` px + a phase walking the eighths, down the slide, left at x = 20 px; a second column at x = 460 px with the tops shifted by a quarter of the pitch. `report_odd_text.py`
reads the export and this engine's render of the same deck: the baseline row (the bottom of the H stems) of each line in both.

usage: python -I gen_odd_text_decks.py OUT_DIR       (export at 907 x 605: `export_slides.ps1 -Width 907 -Height 605`)
"""
import io
import os
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_odd_size_decks as base  # noqa: E402

EMU = 9525
OUT = sys.argv[1] if len(sys.argv) > 1 else "."
EIGHTHS = [k / 8.0 for k in range(8)]

BOX = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="T {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>
<a:p><a:pPr algn="l"/><a:r><a:rPr lang="en-US" sz="1800" dirty="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>HHHH</a:t></a:r></a:p>
</p:txBody></p:sp>
"""


def slide():
    shapes = ""
    k = 0
    for col, x0 in enumerate((20, 460)):
        for row in range(40):
            y = 8 + 14 * row + EIGHTHS[(row + 3 * col) % 8] + (3.5 if col else 0.0)
            shapes += BOX.format(id=2 + k, x=round(x0 * EMU), y=round(y * EMU), cx=200 * EMU, cy=30 * EMU)
            k += 1
    return base.SLIDE.format(shapes=shapes)


def build():
    src = zipfile.ZipFile(base.TEMPLATE)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for info in src.infolist():
            name = info.filename
            if name.startswith("ppt/slides/") or name in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
                continue
            out.writestr(name, src.read(name))
        ct = src.read("[Content_Types].xml").decode("utf-8")
        ct = "\n".join(l for l in ct.splitlines() if "/ppt/slides/slide" not in l)
        ct = ct.replace("</Types>", '  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n</Types>')
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + '<p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst>' + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', f'<p:sldSz cx="{base.SLIDE_W}" cy="{base.SLIDE_H}"/>')
        out.writestr("ppt/presentation.xml", pres)
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join([
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
            '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>',
            '  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>',
            "</Relationships>"]))
        out.writestr("ppt/slides/slide1.xml", slide())
        out.writestr("ppt/slides/_rels/slide1.xml.rels", src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8"))
    path = os.path.join(OUT, "odd_text.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
