"""Controlled calibration decks for PowerPoint's text rendering: one deck per (typeface, style); one slide per (size,
phase-set); each slide holds 8 single-line text boxes whose top inset steps through a fraction of a pixel, so the exact
baseline sweeps every sub-pixel phase. Built on the corpus's own gslides template package.

usage: python -I gen_calib_decks.py OUT_DIR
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

STYLES = [
    # key, typeface, bold, italic
    ("arial_r", "Arial", 0, 0),
    ("arial_b", "Arial", 1, 0),
    ("times_r", "Times New Roman", 0, 0),
    ("times_b", "Times New Roman", 1, 0),
    ("times_i", "Times New Roman", 0, 1),
    ("calibri_r", "Calibri", 0, 0),
    ("calibri_b", "Calibri", 1, 0),
    ("courier_r", "Courier New", 0, 0),
    ("cambria_r", "Cambria", 0, 0),
]
SIZES_PT = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 44]
BOXES = 8            # per slide
SETS = 3             # phase sets per size -> 24 phases per (style, size)
PHASES = BOXES * SETS
ROW_EMU = 857250     # 90 px
TEXT = "HEIL xzv lpd"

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
<p:spPr><a:xfrm><a:off x="457200" y="{y}"/><a:ext cx="6400000" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="91440" tIns="{tins}" rIns="91440" bIns="0" anchor="t"/><a:p><a:pPr/><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}" i="{i}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""


def build(key, face, bold, italic):
    src = zipfile.ZipFile(TEMPLATE)
    slides = []   # (size_pt, set_index)
    for sz in SIZES_PT:
        for k in range(SETS):
            slides.append((sz, k))
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for info in src.infolist():
            name = info.filename
            if name.startswith("ppt/slides/") or name in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
                continue
            out.writestr(name, src.read(name))
        ct = src.read("[Content_Types].xml").decode("utf-8")
        ct = "\n".join(l for l in ct.splitlines() if "/ppt/slides/slide" not in l)
        overrides = "".join(
            f'  <Override PartName="/ppt/slides/slide{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n'
            for i in range(len(slides))
        )
        ct = ct.replace("</Types>", overrides + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(slides)))
        a, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        # 4:3 slide so the export is exactly 960 x 720 px at 96 DPI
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
        for i, (sz, k) in enumerate(slides):
            shapes = ""
            for j in range(BOXES):
                phase = k * BOXES + j                       # 0..PHASES-1
                tins = 45720 + round(phase * 9525 / PHASES)  # 0..1 px extra, in 1/24 px steps
                shapes += SHAPE.format(id=2 + j, y=57150 + j * ROW_EMU, cy=ROW_EMU - 9525, tins=tins, sz=sz * 100, b=bold, i=italic, face=face, text=TEXT)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"calib_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path, slides


meta = []
for key, face, bold, italic in STYLES:
    path, slides = build(key, face, bold, italic)
    meta.append((key, face, bold, italic, len(slides)))
    print(path, len(slides), "slides")
with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,italic,slides\n")
    for m in meta:
        f.write(",".join(str(x) for x in m) + "\n")
