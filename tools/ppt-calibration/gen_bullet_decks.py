"""Where does PowerPoint start the FIRST line of a bulleted paragraph, left-to-right and right-to-left, against the lines that follow it?

One deck, one slide per configuration (bullet face / character / size x `marL` / `indent` x text size), each slide two boxes of one wrapped paragraph --
the top box right-to-left and right-aligned (`rtl="1" algn="r"`), the bottom one left-to-right (`algn="l"`) -- in Lucida Sans Unicode, zero insets, 640 pt
wide, so a line's ink edge IS its start edge. `report_bullets.py` reads the exports: the first line's start edge against the second's (an offset, in px), and
the same for this engine's render.

usage: python -I gen_bullet_decks.py OUT_DIR
Writes OUT_DIR/bullets.pptx and OUT_DIR/meta.csv (slide, bullet, marl, indent, size_pt). Export it with export_slides.ps1 (ABSOLUTE paths).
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

TEXT = "Thankfully, the fifth postulate is equivalent to another that is simpler to state and easier to remember than the original one."
BULLETS = {
    # name: (buSzPct or None, typeface, character)
    "w3": (68000, "Wingdings 3", ""),
    "ver": (None, "Verdana", "◦"),
    "arial": (None, "Arial", "•"),
}
# (marL, indent) in EMU
MARGINS = [(365760, -256032), (579438, -228600), (342900, -342900), (457200, -457200), (0, 0)]
SIZES_PT = [18, 28, 40]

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
<p:spPr><a:xfrm><a:off x="457200" y="{y}"/><a:ext cx="8128000" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"/><a:lstStyle/><a:p><a:pPr marL="{marl}" indent="{indent}" algn="{algn}" rtl="{rtl}"><a:lnSpc><a:spcPct val="100000"/></a:lnSpc><a:buClr><a:srgbClr val="C00000"/></a:buClr>{busz}<a:buFont typeface="{bufont}"/><a:buChar char="{buchar}"/></a:pPr><a:r><a:rPr lang="en-US" sz="{sz}" kern="1200"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Lucida Sans Unicode"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""


def build():
    configs = [(b, m, s) for s in SIZES_PT for b in BULLETS for m in MARGINS]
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
            for i in range(len(configs))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(configs)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(configs)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, (bullet, (marl, indent), sz) in enumerate(configs):
            busz_pct, face, char = BULLETS[bullet]
            busz = f'<a:buSzPct val="{busz_pct}"/>' if busz_pct else ""
            shapes = ""
            for j, (rtl, algn) in enumerate([(1, "r"), (0, "l")]):
                shapes += SHAPE.format(id=2 + j, y=300000 + j * 3300000, cy=3000000, marl=marl, indent=indent, algn=algn, rtl=rtl,
                                       busz=busz, bufont=face, buchar=char, sz=sz * 100, text=escape(TEXT))
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "bullets.pptx")
    open(path, "wb").write(buf.getvalue())
    with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
        f.write("slide,bullet,marl,indent,size_pt\n")
        for i, (bullet, (marl, indent), sz) in enumerate(configs):
            f.write(f"{i + 1},{bullet},{marl},{indent},{sz}\n")
    return path, len(configs)


if __name__ == "__main__":
    print(build())
