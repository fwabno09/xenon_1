"""Oracle decks for the paragraph-level margin when no text style defines it (a LibreOffice-style package: no p:defaultTextStyle, no master txStyles).

usage: python -I gen_level_decks.py OUT_DIR
Built on the corpus's poi_ececapstonespring2012.pptx (its plain `CustomShape` text boxes, wrap none, zero insets). Per deck three slides, one text box each with nine
paragraphs at lvl 0..8 in Arial 18 pt: A no bullet authored, B an `a:buChar` bullet, C `a:buNone`. Deck variants:
  nods       the package as it is (no default text style anywhere)
  dts_lvl1   a p:defaultTextStyle that defines lvl1pPr only
  dts_std    a p:defaultTextStyle with the standard lvl1..9 (marL = 457200 x level)
  dts_100k   a p:defaultTextStyle whose lvl2pPr says marL=100000 (an authored value, as a control)
Then read each slide's line lefts with pp_lines_batch.ps1.
"""
import io
import os
import re
import sys
import zipfile

SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "Test_Examples", "pptx", "poi_ececapstonespring2012.pptx")
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
zin = zipfile.ZipFile(SRC)
pres = zin.read("ppt/presentation.xml").decode("utf-8")
rels = zin.read("ppt/_rels/presentation.xml.rels").decode("utf-8")
rid_of = {}
for m in re.finditer(r"<Relationship ([^>]*)/>", rels):
    a = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
    rid_of[a["Target"]] = a["Id"]
SLIDES = ["slides/slide10.xml", "slides/slide11.xml", "slides/slide12.xml"]
sld_ids = []
for t in SLIDES:
    sld_ids.append(re.search(r'<p:sldId [^>]*r:id="%s"[^>]*/>' % rid_of[t], pres).group(0))
pres_base = re.sub(r"<p:sldIdLst>.*?</p:sldIdLst>", "<p:sldIdLst>" + "".join(sld_ids) + "</p:sldIdLst>", pres, flags=re.S)

HEAD = zin.read("ppt/slides/slide10.xml").decode("utf-8")
HEAD = HEAD[: HEAD.index("<p:sp>")]
TAIL = "</p:spTree></p:cSld></p:sld>"


def para(lvl, text, bullet):
    ppr = '<a:pPr lvl="%d">' % lvl if lvl else "<a:pPr>"
    if bullet == "char":
        ppr += '<a:buFont typeface="Arial"/><a:buChar char="&#8226;"/>'
    elif bullet == "none":
        ppr += "<a:buNone/>"
    ppr += "</a:pPr>"
    return ('<a:p>%s<a:r><a:rPr lang="en-US" sz="1800"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="Arial"/></a:rPr>'
            "<a:t>%s</a:t></a:r><a:endParaRPr/></a:p>" % (ppr, text))


def slide(bullet):
    body = "".join(para(k, "Level %d text" % k, bullet) for k in range(9))
    sp = ('<p:sp><p:nvSpPr><p:cNvPr id="87" name="CustomShape 2"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="504000" y="504000"/>'
          '<a:ext cx="9070560" cy="4898520"/></a:xfrm><a:prstGeom prst="rect"><a:avLst></a:avLst></a:prstGeom></p:spPr>'
          '<p:txBody><a:bodyPr bIns="0" lIns="0" rIns="0" tIns="0" wrap="none"/>%s</p:txBody></p:sp>' % body)
    return HEAD + sp + TAIL


def lvl_ppr(k, marl=None):
    m = 457200 * (k - 1) if marl is None else marl
    return '<a:lvl%dpPr marL="%d" indent="0"><a:defRPr sz="1800"/></a:lvl%dpPr>' % (k, m, k)


DTS = {
    "nods": None,
    "dts_lvl1": "<p:defaultTextStyle>" + lvl_ppr(1) + "</p:defaultTextStyle>",
    "dts_std": "<p:defaultTextStyle>" + "".join(lvl_ppr(k) for k in range(1, 10)) + "</p:defaultTextStyle>",
    "dts_100k": "<p:defaultTextStyle>" + lvl_ppr(1) + lvl_ppr(2, 100000) + "</p:defaultTextStyle>",
}
for name, dts in DTS.items():
    p = pres_base
    if dts:
        p = p.replace("</p:presentation>", dts + "</p:presentation>")
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for it in zin.infolist():
            data = zin.read(it.filename)
            if it.filename == "ppt/presentation.xml":
                data = p.encode("utf-8")
            elif it.filename == "ppt/slides/slide10.xml":
                data = slide("none_authored").encode("utf-8")
            elif it.filename == "ppt/slides/slide11.xml":
                data = slide("char").encode("utf-8")
            elif it.filename == "ppt/slides/slide12.xml":
                data = slide("none").encode("utf-8")
            out.writestr(it.filename, data)
    open(os.path.join(OUT, "lvl_%s.pptx" % name), "wb").write(buf.getvalue())
    print("lvl_%s.pptx" % name)
