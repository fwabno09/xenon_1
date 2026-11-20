"""What envelope does PowerPoint give a WordArt preset (`a:prstTxWarp`)? One slide per case: a frame of known size holding a row of capital H's (flat tops and
bottoms, vertical stems) in Arial Bold, warped by the preset with an optional `adj`. report_warp_envelope.py reads each stem's ink top and bottom in the export:
that IS the envelope's top and bottom edge at the stem's x, as a fraction of the frame.

usage: python -I gen_warp_decks.py OUT_DIR [CASES.json]

CASES.json is a list of {"name", "prst", "adj" (optional, 1/1000 %), "w", "h" (frame, px), "text" (default 10 H's), "sz" (pt, default 72), "lines" (optional list of
strings, one paragraph each), "tail" (optional text of a second run appended to every paragraph, e.g. " "),
"lIns" / "tIns" / "rIns" / "bIns" (EMU, default 0), "face" (default Arial), "bold" (0/1, default 1), "autofit" ("sp", "norm" or default noAutofit), "wrap" ("none" by
default, or "square"), "algn" (paragraph alignment, default "ctr"), "x" / "y" (the frame's corner, px, default 130 / 200)}; without it the built-in triangle set below is
written. The slide is 960 x 720 px.
"""
import io
import json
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
EMU_PER_PX = 9525
os.makedirs(OUT, exist_ok=True)

DEFAULT_CASES = [
    {"name": "tri_inv_700x300", "prst": "textTriangleInverted", "w": 700, "h": 300},
    {"name": "tri_inv_500x200", "prst": "textTriangleInverted", "w": 500, "h": 200},
    {"name": "tri_inv_adj25", "prst": "textTriangleInverted", "adj": 25000, "w": 700, "h": 300},
    {"name": "tri_inv_adj75", "prst": "textTriangleInverted", "adj": 75000, "w": 700, "h": 300},
    {"name": "tri_700x300", "prst": "textTriangle", "w": 700, "h": 300},
    {"name": "plain_700x300", "prst": "textPlain", "w": 700, "h": 300},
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
SHAPE = """    <p:sp><p:nvSpPr><p:cNvPr id="2" name="Warp"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr>
<p:txBody><a:bodyPr wrap="{wrap}" lIns="{lins}" tIns="{tins}" rIns="{rins}" bIns="{bins}" anchor="ctr" anchorCtr="0"><a:prstTxWarp prst="{prst}"><a:avLst>{adj}</a:avLst></a:prstTxWarp>{autofit}</a:bodyPr><a:lstStyle/>
{paras}</p:txBody></p:sp>
"""
PARA = """<a:p><a:pPr algn="{algn}"/><a:r><a:rPr lang="en-US" sz="{sz}" b="{bold}" dirty="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r>{tail}</a:p>
"""
TAIL = """<a:r><a:rPr lang="en-US" sz="{sz}" b="{bold}" dirty="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r>"""


def slide_xml(case):
    adj = f'<a:gd name="adj" fmla="val {case["adj"]}"/>' if "adj" in case else ""
    lines = case.get("lines") or [case.get("text", "HHHHHHHHHH")]
    sz = int(case.get("sz", 72) * 100)
    face = case.get("face", "Arial")
    bold = case.get("bold", 1)
    tail = TAIL.format(sz=sz, text=escape(case["tail"]), face=face, bold=bold) if case.get("tail") else ""
    paras = "".join(PARA.format(sz=sz, text=escape(t), tail=tail, face=face, bold=bold, algn=case.get("algn", "ctr")) for t in lines)
    shape = SHAPE.format(
        x=round(case.get("x", 130) * EMU_PER_PX), y=round(case.get("y", 200) * EMU_PER_PX), cx=round(case["w"] * EMU_PER_PX), cy=round(case["h"] * EMU_PER_PX),
        prst=case["prst"], adj=adj, paras=paras, wrap=case.get("wrap", "none"),
        autofit={"sp": "<a:spAutoFit/>", "norm": "<a:normAutofit/>"}.get(case.get("autofit"), "<a:noAutofit/>"),
        lins=case.get("lIns", 0), tins=case.get("tIns", 0), rins=case.get("rIns", 0), bins=case.get("bIns", 0)
    )
    return SLIDE.format(shapes=shape)


def build(cases):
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
            for i in range(len(cases))) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(cases)))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(len(cases)):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, case in enumerate(cases):
            out.writestr(f"ppt/slides/slide{i + 1}.xml", slide_xml(case))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, "warp.pptx")
    open(path, "wb").write(buf.getvalue())
    json.dump(cases, open(os.path.join(OUT, "warp_cases.json"), "w"), indent=1)
    return path


cases = json.load(open(sys.argv[2])) if len(sys.argv) > 2 else DEFAULT_CASES
print(build(cases))
