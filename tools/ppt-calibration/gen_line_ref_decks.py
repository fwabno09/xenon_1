"""When does a shape draw an outline whose `a:ln` names no colour? One slide, twelve filled rectangles, each a different combination of: a `p:style` line
reference (none, `idx="0"` -- ECMA's "no line" slot --, or `idx="1"`/`"2"` naming green) and a `p:spPr/a:ln` that states only geometry (`@w`, a dash, a join,
`a:headEnd`/`a:tailEnd`), or is absent. report_line_ref.py reads the pixels along each box's four edges, in the export and in this engine's render.

usage: python -I gen_line_ref_decks.py OUT_DIR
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
ENDS = '<a:headEnd type="none" w="med" len="med"/><a:tailEnd type="none" w="med" len="med"/>'
# (label, p:style line idx or None, a:ln xml or None)
CASES = [
    ("no style / ln w", None, '<a:ln w="38100"/>'),
    ("no style / ln w+dash", None, '<a:ln w="38100"><a:prstDash val="dash"/></a:ln>'),
    ("no style / ln ends only", None, f"<a:ln>{ENDS}</a:ln>"),
    ("lnRef 0 / ln w", 0, '<a:ln w="38100"/>'),
    ("lnRef 0 / ln ends only", 0, f"<a:ln>{ENDS}</a:ln>"),
    ("lnRef 0 / ln w+dash", 0, '<a:ln w="38100"><a:prstDash val="dash"/></a:ln>'),
    ("lnRef 1 green / ln w", 1, '<a:ln w="38100"/>'),
    ("lnRef 1 green / ln ends only", 1, f"<a:ln>{ENDS}</a:ln>"),
    ("lnRef 2 green / no ln", 2, None),
    ("lnRef 0 / no ln", 0, None),
    ("no style / no ln", None, None),
    ("lnRef 0 / ln w+round", 0, '<a:ln w="38100"><a:round/></a:ln>'),
]
SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Rect {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="1800000" cy="1200000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFFFCC"/></a:solidFill>{ln}</p:spPr>{style}
<p:txBody><a:bodyPr/><a:p><a:endParaRPr lang="en-US" sz="1200"/></a:p></p:txBody></p:sp>
"""
STYLE = ('<p:style><a:lnRef idx="{idx}"><a:srgbClr val="00AA00"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="000000"/></a:fillRef>'
         '<a:effectRef idx="0"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="000000"/></a:fontRef></p:style>')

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
    ct = ct.replace("</Types>", '  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n</Types>')
    out.writestr("[Content_Types].xml", ct)
    pres = src.read("ppt/presentation.xml").decode("utf-8")
    a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
    pres = pres[:a_] + '<p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst>' + pres[b_:]
    pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
    out.writestr("ppt/presentation.xml", pres)
    rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
            '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>',
            '  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>',
            "</Relationships>"]
    out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
    slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
    shapes = ""
    for j, (label, idx, ln) in enumerate(CASES):
        col, row = j % 4, j // 4
        shapes += SHAPE.format(id=2 + j, x=300000 + col * 2150000, y=400000 + row * 1900000,
                               ln=ln or "", style=(STYLE.format(idx=idx) if idx is not None else ""))
    out.writestr("ppt/slides/slide1.xml", SLIDE.format(shapes=shapes))
    out.writestr("ppt/slides/_rels/slide1.xml.rels", slide_rels)
open(os.path.join(OUT, "calib_lineref.pptx"), "wb").write(buf.getvalue())
with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("box,label\n")
    for j, c in enumerate(CASES):
        f.write(f"{j},{c[0]}\n")
print(os.path.join(OUT, "calib_lineref.pptx"))
