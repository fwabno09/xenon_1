"""Paragraph-spacing calibration decks: what PowerPoint does with `a:spcBef` / `a:spcAft` (points and percent), alone and
with `a:lnSpc`, between paragraphs of one size and of different sizes -- and whether the FIRST paragraph's `spcBef` moves
the first baseline.

One deck per typeface. Every slide holds 3 side-by-side text boxes of 5 single-line paragraphs ("HEIL"), top-anchored,
`wrap="none"`, tIns 4.8 px plus 0 / 0.30 / 0.72 px so the rounding of `Y0` is observable. All five paragraphs of a box carry
the same spacing properties; in `mixed` mode the sizes alternate between two values.

usage: python -I gen_para_spacing_decks.py OUT_DIR [uniform|mixed]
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
MODE = sys.argv[2] if len(sys.argv) > 2 else "uniform"
os.makedirs(OUT, exist_ok=True)

STYLES = [("arial_r", "Arial"), ("calibri_r", "Calibri"), ("times_r", "Times New Roman")]
PHASES_PX = [0.0, 0.30, 0.72]
PARAS = 5
EMU_PER_PX = 9525

# a spacing spec is None, ("pts", hundredths of a point) or ("pct", Pct1000)
if MODE == "uniform":
    SIZE_SETS = [(12, 12), (18, 18), (24, 24)]
    BEFORE = [None, ("pts", 600), ("pts", 1200), ("pts", 1800), ("pct", 20000), ("pct", 50000), ("pct", 100000)]
    AFTER = [None, ("pts", 600), ("pts", 1200), ("pct", 20000)]
    LNSPC = [None, 90000, 150000]
else:  # mixed: paragraphs alternate between two sizes; one kind of spacing at a time
    SIZE_SETS = [(28, 14), (14, 28), (24, 12)]
    BEFORE = [None, ("pts", 1200), ("pct", 50000)]
    AFTER = [None, ("pts", 1200), ("pct", 50000)]
    LNSPC = [None]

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
<p:txBody><a:bodyPr wrap="none" lIns="91440" tIns="{tins}" rIns="91440" bIns="0" anchor="t"/><a:lstStyle/>{paras}</p:txBody></p:sp>
"""
PARA = '<a:p><a:pPr>{inner}</a:pPr><a:r><a:rPr lang="en-US" sz="{sz}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>HEIL</a:t></a:r></a:p>'


def spacing_xml(tag, spec):
    if spec is None:
        return ""
    kind, val = spec
    child = "spcPts" if kind == "pts" else "spcPct"
    return f'<a:{tag}><a:{child} val="{val}"/></a:{tag}>'


def spec_str(spec):
    return "none" if spec is None else f"{spec[0]}:{spec[1]}"


def build(key, face):
    src = zipfile.ZipFile(TEMPLATE)
    slides = [(sizes, ln, b, a) for sizes in SIZE_SETS for ln in LNSPC for b in BEFORE for a in AFTER]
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
        for i, (sizes, ln, b, a) in enumerate(slides):
            inner = (f'<a:lnSpc><a:spcPct val="{ln}"/></a:lnSpc>' if ln else "") + spacing_xml("spcBef", b) + spacing_xml("spcAft", a)
            paras = "".join(PARA.format(inner=inner, sz=sizes[k % len(sizes)] * 100, face=face) for k in range(PARAS))
            shapes = ""
            for j, phase in enumerate(PHASES_PX):
                tins = 45720 + round(phase * EMU_PER_PX)
                shapes += SHAPE.format(id=2 + j, x=457200 + j * 2950000, tins=tins, paras=paras)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"para_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path, slides


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,slide,sizes,lnspc,before,after\n")
    for key, face in STYLES:
        path, slides = build(key, face)
        print(path, len(slides), "slides")
        for i, (sizes, ln, b, a) in enumerate(slides):
            f.write(f"{key},{face},{i + 1},{'/'.join(str(s) for s in sizes)},{ln or 100000},{spec_str(b)},{spec_str(a)}\n")
