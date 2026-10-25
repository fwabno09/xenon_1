"""How wide does PowerPoint set a string -- kerning pairs, ligatures, spaces -- against this engine? One text box per string, left
aligned, `wrap="none"`, one deck per typeface style, one slide per size. report_widths.py reads the ink's left and right edges
(coverage >= 0.5, sub-pixel) in the export and in this engine's render and prints the width difference per string.

usage: python -I gen_width_decks.py OUT_DIR

The synthetic-style experiment (Lucida Sans Unicode: regular, bold, italic, bold italic at 24, 48 and 96 pt):
    XENON_WID_STYLES=lu_r,lu_b,lu_i,lu_bi XENON_WID_SIZES=24,48,96 XENON_WID_STRINGS="HIlxo mnrw|Euclid wrote|0123456789" python -I gen_width_decks.py decks
    powershell -File export_slides.ps1 -DeckDir <abs path>/decks -OutDir <abs path>/pp -Filter "wid_lu_*.pptx"      (ABSOLUTE paths: PowerPoint resolves them itself)
    python -I report_synth_style.py pp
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
STYLES = [("arial_r", "Arial", 0, 0), ("arial_bi", "Arial", 1, 1), ("calibri_r", "Calibri", 0, 0), ("times_r", "Times New Roman", 0, 0),
          # Lucida Sans Unicode has one weight and no italic: PowerPoint fakes the other three (report_synth_style.py reads them off)
          ("lu_r", "Lucida Sans Unicode", 0, 0), ("lu_b", "Lucida Sans Unicode", 1, 0), ("lu_i", "Lucida Sans Unicode", 0, 1), ("lu_bi", "Lucida Sans Unicode", 1, 1)]
SIZES_PT = [int(v) for v in os.environ["XENON_WID_SIZES"].split(",")] if os.environ.get("XENON_WID_SIZES") else [12, 20, 40]
STRINGS = (os.environ["XENON_WID_STRINGS"].split("|") if os.environ.get("XENON_WID_STRINGS") else
           ["AVATAR WAVE", "To Wave Type", "Summary of Lower-Level Identity", "office fifth affix", "Typography Yo.", "LTLTLT P. V. Y.",
            "the quick brown fox", "1234567890 $%&"])  # XENON_WID_STRINGS="a|b|c" and XENON_WID_SIZES="12,24" override (set the same for the report); XENON_WID_FACES="Arial,Verdana" any typefaces; XENON_WID_KERN=none|0|1200|... the run's kern attribute (default 1200)
KERN = "" if os.environ.get("XENON_WID_KERN") == "none" else ' kern="%s"' % os.environ.get("XENON_WID_KERN", "1200")  # the run's kern attribute; "none" leaves it out
if os.environ.get("XENON_WID_FACES"):  # e.g. "Arial,Verdana": one regular style per typeface name (the key is the lower-cased name)
    STYLES = [(f.strip().lower().replace(" ", "_"), f.strip(), 0, 0) for f in os.environ["XENON_WID_FACES"].split(",")]
if os.environ.get("XENON_WID_STYLES"):  # e.g. "arial_r,times_r"
    STYLES = [st for st in STYLES if st[0] in os.environ["XENON_WID_STYLES"].split(",")]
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
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="8000000" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"/><a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}" i="{i}"{kern}><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>
"""


def box_y(sz_pt, j):
    return 120000 + j * int(sz_pt * 12700 * 1.5) + (j % 2) * 3000


def build(key, face, bold, italic):
    src = zipfile.ZipFile(TEMPLATE)
    buf = io.BytesIO()
    slides = SIZES_PT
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
        for i, sz in enumerate(slides):
            shapes = ""
            for j, text in enumerate(STRINGS):
                shapes += SHAPE.format(id=2 + j, x=300000, y=box_y(sz, j), cy=int(sz * 12700 * 1.4), sz=sz * 100, b=bold, i=italic, face=face, text=escape(text), kern=KERN)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, f"wid_{key}.pptx")
    open(path, "wb").write(buf.getvalue())
    return path


with open(os.path.join(OUT, "meta.csv"), "w", encoding="utf-8") as f:
    f.write("key,face,bold,italic,slide,sz_pt\n")
    for key, face, bold, italic in STYLES:
        print(build(key, face, bold, italic))
        for i, sz in enumerate(SIZES_PT):
            f.write(f"{key},{face},{bold},{italic},{i + 1},{sz}\n")
