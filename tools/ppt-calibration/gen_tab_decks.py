"""Where does PowerPoint put the text after a Tab: default stops (every `defTabSz` from the text origin), the hanging indent's `marL`, custom `a:tabLst` stops?

One deck, a few slides, each ONE text box (Lucida Sans Unicode 24 pt, zero insets, 640 pt wide, on a 4:3 slide so that one export pixel is 9525 EMU, `wrap="square"`, left aligned) holding one single-line paragraph per
case; every paragraph ends in a capital A, so the ink of that A says where the text after the last Tab starts (its left edge; for a right-aligned stop its right edge).
`report_tabs.py` reads the exports (and this engine's render beside them): the A's ink edge in pixels from the box's left edge, per case.

usage: python -I gen_tab_decks.py OUT_DIR       -> OUT_DIR/tabs.pptx and OUT_DIR/meta.csv (slide, row, case, expect-edge)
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
PT = 12700
X = "\t"
# case = (label, text, pPr attributes, tabLst xml, edge) -- edge is "l" (left edge of the A) or "r" (its right edge)
CASES = [
    # --- default stops: where does the pen stand when the Tab arrives (marL / indent / text before it)
    ("default, marL 0, leading tab", X + "A", 'marL="0" indent="0"', "", "l"),
    ("default, marL 36pt", X + "A", 'marL="457200" indent="0"', "", "l"),
    ("default, marL 72pt (on a stop)", X + "A", 'marL="914400" indent="0"', "", "l"),
    ("default, marL 108pt", X + "A", 'marL="1371600" indent="0"', "", "l"),
    ("default, two leading tabs", X + X + "A", 'marL="0" indent="0"', "", "l"),
    ("default, three leading tabs", X + X + X + "A", 'marL="0" indent="0"', "", "l"),
    ("default, text then tab (short)", "xxxx" + X + "A", 'marL="0" indent="0"', "", "l"),
    ("default, text then tab (past 72pt)", "xxxxxxxxxxxxxxxx" + X + "A", 'marL="0" indent="0"', "", "l"),
    ("default, spaces then tab", "     " + X + "A", 'marL="0" indent="0"', "", "l"),
    ("default, marL 0 indent -36pt", X + "A", 'marL="0" indent="-457200"', "", "l"),
    # --- hanging indent: the marL stop
    ("hang marL 36 indent -36, leading tab", X + "A", 'marL="457200" indent="-457200"', "", "l"),
    ("hang marL 36 indent -36, text then tab", "Q:" + X + "A", 'marL="457200" indent="-457200"', "", "l"),
    ("hang marL 108 indent -36, text then tab", "Q:" + X + "A", 'marL="1371600" indent="-457200"', "", "l"),
    ("hang marL 108 indent -36, two tabs", "Q:" + X + X + "A", 'marL="1371600" indent="-457200"', "", "l"),
    ("hang marL 18 indent -18, long label then tab", "Question:" + X + "A", 'marL="228600" indent="-228600"', "", "l"),
    # --- defTabSz
    ("defTabSz 36pt, leading tab", X + "A", 'marL="0" indent="0" defTabSz="457200"', "", "l"),
    ("defTabSz 36pt, two tabs", X + X + "A", 'marL="0" indent="0" defTabSz="457200"', "", "l"),
    ("defTabSz 144pt, leading tab", X + "A", 'marL="0" indent="0" defTabSz="1828800"', "", "l"),
    ("defTabSz 36pt, text then tab", "xxxxxxxx" + X + "A", 'marL="0" indent="0" defTabSz="457200"', "", "l"),
    # --- custom stops
    ("custom l 180pt, leading tab", X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="2286000" algn="l"/></a:tabLst>', "l"),
    ("custom l 180pt, text then tab", "Label:" + X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="2286000" algn="l"/></a:tabLst>', "l"),
    ("custom l 180pt, two tabs", X + X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="2286000" algn="l"/></a:tabLst>', "l"),
    ("custom l 180pt, three tabs", X + X + X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="2286000" algn="l"/></a:tabLst>', "l"),
    ("custom l 180pt + marL 36 hang", "Label:" + X + "A", 'marL="457200" indent="-457200"', '<a:tabLst><a:tab pos="2286000" algn="l"/></a:tabLst>', "l"),
    ("custom l 36pt and 180pt, two tabs", X + X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="457200" algn="l"/><a:tab pos="2286000" algn="l"/></a:tabLst>', "l"),
    ("custom r 180pt, leading tab (A right edge)", X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="2286000" algn="r"/></a:tabLst>', "r"),
    ("custom ctr 180pt, leading tab (A centre)", X + "A", 'marL="0" indent="0"', '<a:tabLst><a:tab pos="2286000" algn="ctr"/></a:tabLst>', "c"),
    ("custom l 20pt (before marL 36), leading tab", X + "A", 'marL="457200" indent="0"', '<a:tabLst><a:tab pos="254000" algn="l"/></a:tabLst>', "l"),
]
PER_SLIDE = 8

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
BOX = """    <p:sp><p:nvSpPr><p:cNvPr id="2" name="TextBox 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="457200" y="300000"/><a:ext cx="8128000" cy="6000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"/><a:lstStyle/>{paras}</p:txBody></p:sp>
"""
PARA = ('<a:p><a:pPr {attrs} algn="l" rtl="0"><a:lnSpc><a:spcPct val="100000"/></a:lnSpc><a:spcBef><a:spcPts val="0"/></a:spcBef><a:buNone/>{tabs}</a:pPr>'
        '<a:r><a:rPr lang="en-US" sz="2400" kern="1200"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Lucida Sans Unicode"/></a:rPr>'
        '<a:t>{text}</a:t></a:r></a:p>')


def build():
    slides = [CASES[i:i + PER_SLIDE] for i in range(0, len(CASES), PER_SLIDE)]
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
            for i in range(len(slides))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(slides)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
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
        for i, cases in enumerate(slides):
            paras = "".join(PARA.format(attrs=attrs, tabs=tabs, text=escape(text)) for (_l, text, attrs, tabs, _e) in cases)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=BOX.format(paras=paras)))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "tabs.pptx")
    open(path, "wb").write(buf.getvalue())
    with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8", newline="") as f:
        f.write("slide,row,edge,label\n")
        for i, cases in enumerate(slides):
            for j, (label, _t, _a, _tabs, edge) in enumerate(cases):
                f.write(f'{i + 1},{j},{edge},"{label}"\n')
    return path, len(slides), len(CASES)


if __name__ == "__main__":
    print(build())
