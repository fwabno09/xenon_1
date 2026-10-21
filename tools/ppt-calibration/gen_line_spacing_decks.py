"""Line-spacing calibration decks: where PowerPoint puts the FIRST baseline and how far apart it puts the later ones, for
`a:lnSpc/a:spcPct` from 50% to 200%, by typeface and size.

One deck per typeface; one slide per (size, spacing); each slide holds 3 side-by-side text boxes of 4 lines (`a:br`, each
line the flat-stemmed word "HEIL"). The boxes' top insets differ by a fraction of a pixel (0, 0.30, 0.72) so that `Y0`
(the shape's whole-pixel top plus its inset) crosses a half pixel inside every slide and the rounding of `Y0` is observable
apart from the rounding of the baseline below it. The text boxes are `wrap="none"`, top-anchored, `bIns=0`.

usage: python -I gen_line_spacing_decks.py OUT_DIR [core|extra|fine|exact]

`exact`: a:lnSpc/a:spcPts of 10-50 pt (written as negative hundredths in the meta) at 12-36 pt, Arial/Calibri/Times.
`core` (default): Arial, Calibri, Times New Roman over ten sizes and eleven spacings. `extra`: the typefaces whose
ascent differs most (Courier New, Cambria, Verdana, Georgia, Tahoma, Segoe UI) over five sizes and seven spacings.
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
if MODE == "core":
    STYLES = [("arial_r", "Arial", 0, 0), ("calibri_r", "Calibri", 0, 0), ("times_r", "Times New Roman", 0, 0)]
    SIZES_PT = [10, 12, 14, 16, 18, 20, 24, 28, 32, 36]
    SPACINGS = [50000, 60000, 70000, 80000, 90000, None, 110000, 120000, 130000, 150000, 200000]  # None = no a:lnSpc
elif MODE == "extra":
    STYLES = [("courier_r", "Courier New", 0, 0), ("cambria_r", "Cambria", 0, 0), ("verdana_r", "Verdana", 0, 0),
              ("georgia_r", "Georgia", 0, 0), ("tahoma_r", "Tahoma", 0, 0), ("segoeui_r", "Segoe UI", 0, 0)]
    SIZES_PT = [12, 16, 20, 24, 32]
    SPACINGS = [70000, 80000, 90000, None, 110000, 120000, 150000]
elif MODE == "exact":  # EXACT spacing: `a:lnSpc/a:spcPts`, written as the NEGATIVE of its hundredths of a point (meta spacing -2000 = 20 pt)
    STYLES = [("arial_r", "Arial", 0, 0), ("calibri_r", "Calibri", 0, 0), ("times_r", "Times New Roman", 0, 0)]
    SIZES_PT = [12, 18, 24, 36]
    SPACINGS = [-1000, -1400, -2000, -3000, -3800, -5000, None]
else:  # fine: the neighbourhood of 100%, and an EXPLICIT 100% (meta spacing 100001) against none (100000)
    STYLES = [("arial_r", "Arial", 0, 0), ("calibri_r", "Calibri", 0, 0), ("courier_r", "Courier New", 0, 0),
              ("tahoma_r", "Tahoma", 0, 0)]
    SIZES_PT = [12, 16, 20, 24, 32]
    SPACINGS = [92000, 94000, 96000, 98000, None, "explicit100", 102000, 104000, 106000, 108000]
PHASES_PX = [0.0, 0.30, 0.72]  # extra top inset per box, in pixels
BOXES = len(PHASES_PX)
LINES = 4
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
<p:spPr><a:xfrm><a:off x="{x}" y="57150"/><a:ext cx="2800000" cy="6400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="91440" tIns="{tins}" rIns="91440" bIns="0" anchor="t"/><a:p>{ppr}{runs}</a:p></p:txBody></p:sp>
"""
RUN = '<a:r><a:rPr lang="en-US" sz="{sz}" b="{b}" i="{i}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>HEIL</a:t></a:r>'
BR = '<a:br><a:rPr lang="en-US" sz="{sz}"><a:latin typeface="{face}"/></a:rPr></a:br>'


def build(key, face, bold, italic):
    src = zipfile.ZipFile(TEMPLATE)
    slides = [(sz, sp) for sz in SIZES_PT for sp in SPACINGS]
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
        for i, (sz, sp) in enumerate(slides):
            shapes = ""
            for j, phase in enumerate(PHASES_PX):
                tins = 45720 + round(phase * EMU_PER_PX)
                xml_val = 100000 if sp == "explicit100" else sp
                if xml_val is None:
                    ppr = "<a:pPr/>"
                elif xml_val < 0:
                    ppr = f'<a:pPr><a:lnSpc><a:spcPts val="{-xml_val}"/></a:lnSpc></a:pPr>'
                else:
                    ppr = f'<a:pPr><a:lnSpc><a:spcPct val="{xml_val}"/></a:lnSpc></a:pPr>'
                runs = ""
                for ln in range(LINES):
                    runs += RUN.format(sz=sz * 100, b=bold, i=italic, face=face)
                    if ln < LINES - 1:
                        runs += BR.format(sz=sz * 100, face=face)
                shapes += SHAPE.format(id=2 + j, x=457200 + j * 2950000, tins=tins, ppr=ppr, runs=runs)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"lnspc_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path, slides


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,italic,slide,pt,spacing\n")
    for key, face, bold, italic in STYLES:
        path, slides = build(key, face, bold, italic)
        print(path, len(slides), "slides")
        for i, (sz, sp) in enumerate(slides):
            f.write(f"{key},{face},{bold},{italic},{i + 1},{sz},{100001 if sp == 'explicit100' else (sp or 100000)}\n")
