"""How does PowerPoint paint the `a:reflection` of TEXT (a run's `a:effectLst`, as in the Treck theme's title style)?

Four decks, each slide eight boxes of bold black "I" over white at whole-pixel offsets (the ink is identical from box to box, so any difference is the effect):

* `trefl_a`: sizes 28, 48 and 72 pt; box 0 has no reflection (the reference), boxes 1-7 step the fade (start alpha, end alpha, start/end position), the distance and the vertical scale through a table;
* `trefl_c`: the same sizes; boxes step the blur radius and carry the Treck theme's own setting (blurRad 12700, stA 48000, endA 300, endPos 55000, sy -90000);
* `trefl_d`: the same sizes; boxes step the distance (2, 4, 8, 16 pt), the pad beyond `endPos` (an `endA` above 0), a two-sided ramp and a distance with a scaled mirror;
* `trefl_b`: 48 and 72 pt; the Treck setting on different CONTENT: an "I" with a descender neighbour ("Ig"), two lines, a bottom-anchored box in a taller frame, the effect on the shape
  (`a:spPr/a:effectLst` of a no-fill text box) instead of the run.

`report_text_reflection.py` reads the exports: where the mirror image starts and ends below the ink, the alpha at every row, the blur.

usage: python -I gen_text_reflection_decks.py OUT_DIR      (export at 960 x 720, the slide's own size: `export_slides.ps1`)
Environment: XENON_TREFL_FACE (default Arial), XENON_TREFL_COLOR (default 000000), XENON_TREFL_BOLD (1 or 0).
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
COLOR = os.environ.get("XENON_TREFL_COLOR", "000000")
FACE = os.environ.get("XENON_TREFL_FACE", "Arial")
BOLD = os.environ.get("XENON_TREFL_BOLD", "1")
COL_STEP, ROW_STEP, X0, Y0 = 2286000, 3143250, 285750, 285750  # 240 px, 330 px, 30 px, 30 px: whole-pixel boxes
BOX_W, BOX_H = 1905000, 1524000  # 200 x 160 px
THEME = dict(blur=12700, stA=48000, endA=300, stPos=0, endPos=55000, dist=0, sy=-90000)


def refl(**kw):
    """A reflection setting: the schema defaults except where given (dir/sy are NOT defaults of the Treck theme's own element, so they are always written)."""
    d = dict(blur=0, stA=100000, endA=0, stPos=0, endPos=100000, dist=0, sy=-100000)
    d.update(kw)
    return d


# family A: the fade, the distance, the scale (blur 0, so the profile of the stem is the alpha ramp itself)
SET_A = [None, refl(), refl(stA=50000), refl(endPos=50000), refl(stPos=30000), refl(endA=50000), refl(dist=127000), refl(sy=-50000)]
# family C: blur and the theme setting
SET_C = [None, dict(THEME), refl(blur=25400), refl(blur=6350), refl(blur=12700), refl(blur=38100), refl(stA=48000, endA=300, endPos=55000, sy=-90000), refl(endPos=55000, stA=48000)]
# family D: the distance (2, 4, 8, 16 pt), the pad beyond endPos (endA > 0), a two-sided ramp, distance with a scaled mirror
SET_D = [None, refl(dist=25400), refl(dist=50800), refl(dist=101600), refl(dist=203200), refl(endA=50000, endPos=50000),
         refl(stA=80000, endA=20000, stPos=20000, endPos=80000), refl(dist=50800, sy=-50000)]
SIZES = [2800, 4800, 7200]


def box(text_lines, sz, eff, place="rpr", anchor="t", h=BOX_H):
    return dict(lines=text_lines, sz=sz, eff=eff, place=place, anchor=anchor, h=h)


def family(settings, sizes):
    slides = []
    for sz in sizes:
        slides.append([box(["I"], sz, e) for e in settings])
    return slides


def family_b(sz):
    return [
        box(["I"], sz, None),
        box(["I"], sz, THEME),
        box(["Ig"], sz, THEME),
        box(["I", "I"], sz, THEME, h=BOX_H + 762000),
        box(["I"], sz, THEME, anchor="b", h=BOX_H + 762000),
        box(["I"], sz, THEME, place="sppr"),
        box(["Ig"], sz, None),
        box(["I", "I"], sz, None, h=BOX_H + 762000),
    ]


DECKS = {
    "trefl_a": family(SET_A, SIZES),
    "trefl_c": family(SET_C, SIZES),
    "trefl_d": family(SET_D, SIZES),
    "trefl_b": [family_b(4800), family_b(7200)],
}

SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
{shapes}  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""
REFL = ('<a:effectLst><a:reflection blurRad="{blur}" stA="{stA}" stPos="{stPos}" endA="{endA}" endPos="{endPos}" dist="{dist}" dir="5400000" fadeDir="5400000" '
        'sx="100000" sy="{sy}" kx="0" ky="0" algn="bl" rotWithShape="0"/></a:effectLst>')
TEXT = """    <p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{sp_eff}</p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="190500" tIns="190500" rIns="45720" bIns="45720" anchor="{anchor}"/>{paras}</p:txBody></p:sp>
"""
PARA = ('<a:p><a:r><a:rPr lang="en-US" sz="{sz}" b="{bold}"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill>{eff}<a:latin typeface="{face}"/></a:rPr>'
        '<a:t>{text}</a:t></a:r></a:p>')


def build(name, slides):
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
        for i, boxes in enumerate(slides):
            shapes = ""
            for j, b in enumerate(boxes):
                col, row = j % 4, j // 4
                eff = "" if b["eff"] is None else REFL.format(**b["eff"])
                paras = "".join(PARA.format(sz=b["sz"], bold=BOLD, color=COLOR, face=FACE, text=t, eff=(eff if b["place"] == "rpr" else "")) for t in b["lines"])
                sp_eff = ("<a:noFill/><a:ln><a:noFill/></a:ln>" + eff) if b["place"] == "sppr" else ""
                shapes += TEXT.format(id=2 + j, x=X0 + col * COL_STEP, y=Y0 + row * ROW_STEP, w=BOX_W, h=b["h"], sp_eff=sp_eff, anchor=b["anchor"], paras=paras)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(shapes=shapes))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, name + ".pptx")
    open(path, "wb").write(buf.getvalue())
    return path


for deck_name, deck_slides in DECKS.items():
    print(build(deck_name, deck_slides))
