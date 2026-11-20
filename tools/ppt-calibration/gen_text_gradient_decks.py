"""Over what box does PowerPoint run a LINEAR GRADIENT text fill (`a:gradFill` in a run's `a:rPr`)? One deck, one case per slide, on bold capitals (flat tops, flat feet,
vertical stems). The gradient is a STAIRCASE -- black, grey, black, grey in four equal bands (two stops at each of 25 / 50 / 75 %) -- so the three band edges read the box's
start and size straight off the picture, whatever curve PowerPoint blends colours along; two cases keep a smooth black-to-white ramp and the corpus's five stops for that curve.

usage: python -I gen_text_gradient_decks.py OUT_DIR        (export at 960 x 720 with `export_slides.ps1`; `report_text_gradient.py` reads the exports)

Cases (the text frame is always at (60, 60) px, 840 x 600, insets 0, top-anchored, left-aligned, Arial Bold):
  v_one       one line "HIHIH" 96 pt, top-to-bottom (ang 5400000)
  v_two       two paragraphs of it: per line, or over the whole text?
  v_sizes     "HIH" at 96 pt followed by "HIH" at 48 pt on one line: per run, or over the line?
  v_two_runs  two runs of the same size on one line
  h_one       one line "HHHHHHHH", left-to-right (ang 0): per glyph, per run, or over the line?
  h_two_runs  the same in two runs
  h_centre    the same centred in the frame: the line's own box, or the frame's?
  d_one       a 45 degree gradient (ang 2700000)
  v_wave      the top-to-bottom gradient on a `textWave1` WordArt line: does the gradient follow the warp?
  v_stops     the five stops of `lo_sd_tdf114848` (light, light, dark, light, light at 0 / 9 / 50 / 79 / 100 %) as greys
  v_smooth, h_smooth   a smooth black-to-white ramp: the curve colours are blended along
  v_descender "HgHgH": does a descender stretch the box?
  h_spaces    " HHHH ": do leading and trailing spaces count in the box?
  h_wave      the left-to-right gradient on the warped line
  v_lnspc     two lines at 150% line spacing: the line's pitch, or its own box?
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
EMU = 9525
BW = '<a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>'
K, G = '<a:srgbClr val="000000"/>', '<a:srgbClr val="909090"/>'
STEP = (f'<a:gs pos="0">{K}</a:gs><a:gs pos="25000">{K}</a:gs><a:gs pos="25000">{G}</a:gs><a:gs pos="50000">{G}</a:gs><a:gs pos="50000">{K}</a:gs>'
        f'<a:gs pos="75000">{K}</a:gs><a:gs pos="75000">{G}</a:gs><a:gs pos="100000">{G}</a:gs>')
FIVE = ('<a:gs pos="0"><a:srgbClr val="C8C8C8"/></a:gs><a:gs pos="9000"><a:srgbClr val="B0B0B0"/></a:gs><a:gs pos="50000"><a:srgbClr val="202020"/></a:gs>'
        '<a:gs pos="79000"><a:srgbClr val="B0B0B0"/></a:gs><a:gs pos="100000"><a:srgbClr val="C8C8C8"/></a:gs>')


def run(text, sz, ang, stops=STEP):
    return (f'<a:r><a:rPr lang="en-US" sz="{sz}" b="1" dirty="0"><a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang="{ang}" scaled="0"/></a:gradFill>'
            f'<a:latin typeface="Arial"/></a:rPr><a:t>{text}</a:t></a:r>')


def para(runs, algn="l"):
    return f'<a:p><a:pPr algn="{algn}"/>{"".join(runs)}</a:p>'


CASES = [
    ("v_one", "", [para([run("HIHIH", 9600, 5400000)])]),
    ("v_two", "", [para([run("HIHIH", 9600, 5400000)]), para([run("HIHIH", 9600, 5400000)])]),
    ("v_sizes", "", [para([run("HIH", 9600, 5400000), run("HIH", 4800, 5400000)])]),
    ("v_two_runs", "", [para([run("HIH", 9600, 5400000), run("HIH", 9600, 5400000)])]),
    ("h_one", "", [para([run("HHHHHHHH", 9600, 0)])]),
    ("h_two_runs", "", [para([run("HHHH", 9600, 0), run("HHHH", 9600, 0)])]),
    ("h_centre", "", [para([run("HHHH", 9600, 0)], algn="ctr")]),
    ("d_one", "", [para([run("HHHHHHHH", 9600, 2700000)])]),
    ("v_wave", '<a:prstTxWarp prst="textWave1"><a:avLst/></a:prstTxWarp>', [para([run("HHHHHHHH", 9600, 5400000)], algn="ctr")]),
    ("v_stops", "", [para([run("HIHIH", 9600, 5400000, FIVE)])]),
    ("v_smooth", "", [para([run("HIHIH", 9600, 5400000, BW)])]),
    ("h_smooth", "", [para([run("HHHHHHHH", 9600, 0, BW)])]),
    ("v_descender", "", [para([run("HgHgH", 9600, 5400000)])]),
    ("h_spaces", "", [para([run(" HHHH ", 9600, 0)])]),
    ("h_wave", '<a:prstTxWarp prst="textWave1"><a:avLst/></a:prstTxWarp>', [para([run("HHHHHHHH", 9600, 0)], algn="ctr")]),
    ("v_lnspc", "", ['<a:p><a:pPr algn="l"><a:lnSpc><a:spcPct val="150000"/></a:lnSpc></a:pPr>' + run("HIHIH", 9600, 5400000) + '</a:p>',
                     '<a:p><a:pPr algn="l"><a:lnSpc><a:spcPct val="150000"/></a:lnSpc></a:pPr>' + run("HIHIH", 9600, 5400000) + '</a:p>']),
]

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    <p:sp><p:nvSpPr><p:cNvPr id="2" name="Text"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t">{warp}<a:noAutofit/></a:bodyPr><a:lstStyle/>{paras}</p:txBody></p:sp>
  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""


def build():
    src = zipfile.ZipFile(TEMPLATE)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for info in src.infolist():
            n = info.filename
            if n.startswith("ppt/slides/") or n in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
                continue
            out.writestr(n, src.read(n))
        ct = src.read("[Content_Types].xml").decode("utf-8")
        ct = "\n".join(l for l in ct.splitlines() if "/ppt/slides/slide" not in l)
        ct = ct.replace("</Types>", "".join(
            f'  <Override PartName="/ppt/slides/slide{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n'
            for i in range(len(CASES))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(CASES)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(CASES)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, (_name, warp, paras) in enumerate(CASES):
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(x=60 * EMU, y=60 * EMU, cx=840 * EMU, cy=600 * EMU, warp=warp, paras="".join(paras)))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "tgrad.pptx")
    open(path, "wb").write(buf.getvalue())
    open(os.path.join(OUT, "tgrad_cases.txt"), "w").write("\n".join(name for name, _w, _p in CASES) + "\n")
    return path


print(build())
