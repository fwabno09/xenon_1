"""Anchored-text calibration with line spacing: where does PowerPoint put a centre- or bottom-anchored block of 1 or 3
lines at `a:lnSpc` 80/90/100/120%, and how does it round the block's top?

One deck per typeface; one slide per (size, anchor, lines, spacing, set). Each slide holds 8 text boxes (4 columns x 2
rows) whose HEIGHT steps through a fraction of a pixel (so the block's exact top sweeps every sub-pixel phase) and whose TOP
is shifted by `set / 3` px (so the shape's own fractional top is observed too). Boxes are `wrap="none"`, 105 px wide, 210 px
tall, insets 4.8 px, lines are the flat-stemmed word "HEIL" separated by `a:br`. Nothing overflows.

usage: python -I gen_anchored_spacing_decks.py OUT_DIR [core|big|fine]

`fine`: whole-pixel tops, 1 line, one box height sweeping a whole pixel in 1/48 px steps over 6 slides, sizes 24-44 pt, insets 0/0 and 4.8/4.8.

`big`: title sizes (28-44 pt), 1 and 2 lines, spacing none/90%, and three inset pairs (4.8/4.8, 0/0, 7.2 above and 3.6 below).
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

MODE = sys.argv[2] if len(sys.argv) > 2 else "core"
STYLES = [("arial_r", "Arial"), ("calibri_r", "Calibri"), ("times_r", "Times New Roman")]
ANCHORS = ["ctr", "b"]
if MODE == "core":
    SIZES_PT = [14, 18, 24]
    LINES = [1, 3]
    SPACINGS = [None, 80000, 90000, 120000]
    INSETS = [(45720, 45720)]
elif MODE == "big":
    SIZES_PT = [28, 32, 40, 44]
    LINES = [1, 2]
    SPACINGS = [None, 90000]
    INSETS = [(45720, 45720), (0, 0), (91440, 45720)]
else:  # fine
    SIZES_PT = [24, 28, 32, 36, 40, 44]
    LINES = [1]
    SPACINGS = [None]
    INSETS = [(45720, 45720), (0, 0)]
BOXES = 8
SETS = 6 if MODE == "fine" else 3
PH = BOXES * SETS
BASE_H = 2000000  # EMU, 210 px
EMU_PER_PX = 9525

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
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="1000000" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="45720" tIns="{tins}" rIns="45720" bIns="{bins}" anchor="{anchor}"/><a:p>{ppr}{runs}</a:p></p:txBody></p:sp>
"""
RUN = '<a:r><a:rPr lang="en-US" sz="{sz}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>HEIL</a:t></a:r>'
BR = '<a:br><a:rPr lang="en-US" sz="{sz}"><a:latin typeface="{face}"/></a:rPr></a:br>'


def build(key, face):
    src = zipfile.ZipFile(TEMPLATE)
    slides = [(sz, an, ln, sp, k, ins) for sz in SIZES_PT for an in ANCHORS for ln in LINES for sp in SPACINGS for ins in INSETS for k in range(SETS)]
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
        for i, (sz, an, ln, sp, k, ins) in enumerate(slides):
            shapes = ""
            ppr = "<a:pPr/>" if sp is None else f'<a:pPr><a:lnSpc><a:spcPct val="{sp}"/></a:lnSpc></a:pPr>'
            for j in range(BOXES):
                phase = k * BOXES + j
                cy = BASE_H + round(phase * EMU_PER_PX / PH)
                runs = ""
                for n in range(ln):
                    runs += RUN.format(sz=sz * 100, face=face)
                    if n < ln - 1:
                        runs += BR.format(sz=sz * 100, face=face)
                col, row = j % 4, j // 4
                y = (304800 + row * 3200400) if MODE == "fine" else (300000 + row * 3200000 + round(k * EMU_PER_PX / SETS))
                boxes.write(f"{key},{i + 1},{j},{300000 + col * 2200000},{y},{cy}\n")
                shapes += SHAPE.format(id=2 + j, x=300000 + col * 2200000, y=y, cy=cy, anchor=an, ppr=ppr, runs=runs, tins=ins[0], bins=ins[1])
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"anch_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path, slides


boxes = open(os.path.join(OUT, "boxes.csv"), "w", encoding="utf-8")
boxes.write("key,slide,box,x,y,cy\n")
with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,slide,pt,anchor,lines,spacing,set,tins,bins\n")
    for key, face in STYLES:
        path, slides = build(key, face)
        print(path, len(slides), "slides")
        for i, (sz, an, ln, sp, k, ins) in enumerate(slides):
            f.write(f"{key},{face},{i + 1},{sz},{an},{ln},{sp or 100000},{k},{ins[0]},{ins[1]}\n")
boxes.close()
