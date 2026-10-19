"""Multi-line calibration decks: PowerPoint's own line pitch for wrapped lines, by typeface, size and line spacing.

One deck per typeface; one slide per (size, spacing, phase-set); each slide holds 3 side-by-side text boxes of 4 lines
(`a:br`), their top insets stepping through a fraction of a pixel.

usage: python -I gen_calib2_decks.py OUT_DIR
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

STYLES = [("arial_r", "Arial", 0, 0), ("calibri_r", "Calibri", 0, 0), ("times_r", "Times New Roman", 0, 0)]
SIZES_PT = [10, 12, 14, 18, 24, 32]
SPACINGS = [None, 120000, 90000]      # None = no a:lnSpc (single)
SETS = 2
BOXES = 3
LINES = 4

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
<p:spPr><a:xfrm><a:off x="{x}" y="57150"/><a:ext cx="2800000" cy="6400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="91440" tIns="{tins}" rIns="91440" bIns="0" anchor="t"/><a:p>{ppr}{runs}</a:p></p:txBody></p:sp>
"""
RUN = '<a:r><a:rPr lang="en-US" sz="{sz}" b="{b}" i="{i}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>HEIL</a:t></a:r>'
BR = '<a:br><a:rPr lang="en-US" sz="{sz}"><a:latin typeface="{face}"/></a:rPr></a:br>'


def build(key, face, bold, italic):
    src = zipfile.ZipFile(TEMPLATE)
    slides = [(sz, sp, k) for sz in SIZES_PT for sp in SPACINGS for k in range(SETS)]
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
        a, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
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
        for i, (sz, sp, k) in enumerate(slides):
            shapes = ""
            for j in range(BOXES):
                phase = k * BOXES + j
                tins = 45720 + round(phase * 9525 / (SETS * BOXES))
                ppr = "<a:pPr/>" if sp is None else f'<a:pPr><a:lnSpc><a:spcPct val="{sp}"/></a:lnSpc></a:pPr>'
                runs = ""
                for ln in range(LINES):
                    runs += RUN.format(sz=sz * 100, b=bold, i=italic, face=face)
                    if ln < LINES - 1:
                        runs += BR.format(sz=sz * 100, face=face)
                shapes += SHAPE.format(id=2 + j, x=457200 + j * 2950000, tins=tins, ppr=ppr, runs=runs)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"calib2_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path, slides


with open(os.path.join(OUT, "meta2.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,italic,slide,pt,spacing,set\n")
    for key, face, bold, italic in STYLES:
        path, slides = build(key, face, bold, italic)
        print(path, len(slides), "slides")
        for i, (sz, sp, k) in enumerate(slides):
            f.write(f"{key},{face},{bold},{italic},{i + 1},{sz},{sp or 100000},{k}\n")
