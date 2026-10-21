"""How does PowerPoint colour and underline a hyperlink run? One slide, eight text boxes of 44 pt bold "HEIL", each a hyperlink with a different
combination of: an empty or a real relationship id, an authored solid fill, `u="none"`, and the Office 2019 `hlinkClr val="tx"` extension.
report_hyperlinks.py reads the core colour of the glyph stems and whether an underline is drawn, in the export and in this engine's render.

usage: python -I gen_hyperlink_decks.py OUT_DIR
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
HLINK_EXT = ('<a:extLst><a:ext uri="{A12FA001-AC4F-418D-AE19-62706E023703}"><ahyp:hlinkClr xmlns:ahyp="http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor" '
             'val="tx"/></a:ext></a:extLst>')
# (label, rid, fill, u, ext)
CASES = [("bare/empty-rid", "", None, None, False), ("bare/real-rid", "rId99", None, None, False), ("fill/empty-rid", "", "008000", None, False),
         ("fill/real-rid", "rId99", "008000", None, False), ("fill+u=none/real-rid", "rId99", "008000", "none", False),
         ("u=none/real-rid", "rId99", None, "none", False), ("fill+hlinkClr tx/real-rid", "rId99", "008000", None, True),
         ("plain fill, no link", None, "008000", None, False)]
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
<p:txBody><a:bodyPr wrap="none" lIns="45720" tIns="45720" rIns="45720" bIns="0" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="4400" b="1"{u}>{fill}<a:latin typeface="Arial"/>{link}</a:rPr><a:t>HEIL</a:t></a:r></a:p></p:txBody></p:sp>
"""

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
    slide_rels = slide_rels.replace("</Relationships>", '  <Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/>\n</Relationships>')
    shapes = ""
    for j, (label, rid, fill, u, ext) in enumerate(CASES):
        col, row = j % 4, j // 4
        fill_xml = f'<a:solidFill><a:srgbClr val="{fill}"/></a:solidFill>' if fill else ""
        link = "" if rid is None else (f'<a:hlinkClick r:id="{rid}">{HLINK_EXT if ext else ""}</a:hlinkClick>')
        shapes += SHAPE.format(id=2 + j, x=300000 + col * 2200000, y=500000 + row * 1900000, u=(f' u="{u}"' if u else ""), fill=fill_xml, link=link)
    out.writestr("ppt/slides/slide1.xml", SLIDE.format(shapes=shapes))
    out.writestr("ppt/slides/_rels/slide1.xml.rels", slide_rels)
open(os.path.join(OUT, "hlink.pptx"), "wb").write(buf.getvalue())
with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("box,label\n")
    for j, c in enumerate(CASES):
        f.write(f"{j},{c[0]}\n")
print(os.path.join(OUT, "hlink.pptx"))
