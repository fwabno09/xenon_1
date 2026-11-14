"""A dense scan of the edge offset PowerPoint adds on a slide whose size is not a whole number of pixels (see `gen_odd_size_decks.py`: at 8,640,763 x 5,759,450 EMU a
rect's top lands at the nearest whole pixel plus 0.25 px near the top of the slide and plus 0.50 px near the bottom, its left on a whole pixel, its size exact).

Two slides at that size, exported at 907 x 605. Slide 1: one column of 40 x 8 px black rects at left = 20 px, tops 5 px apart ... no: 58 rects, top = 5 + 10 * k px, every edge
on a WHOLE pixel in the file, so the export's fractional edge is the offset itself. Slide 2: one row of 40 x 40 px rects at top = 20 px, lefts 5 + 15 * k px, k = 0..58.
`report_odd_scan.py` prints each rect's measured top / left edge less its exact position.

usage: python -I gen_odd_scan_decks.py OUT_DIR
"""
import io
import os
import sys
import zipfile

sys.argv = sys.argv[:1] + ([sys.argv[1]] if len(sys.argv) > 1 else ["."])
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_odd_size_decks as base  # noqa: E402

EMU = 9525
OUT = sys.argv[1]
SLIDE_W = int(os.environ.get("XENON_ODD_W", base.SLIDE_W))
SLIDE_H = int(os.environ.get("XENON_ODD_H", base.SLIDE_H))
COL_N = int(os.environ.get("XENON_ODD_COL_N", 58))
ROW_N = int(os.environ.get("XENON_ODD_ROW_N", 59))
ROW_PITCH = int(os.environ.get("XENON_ODD_ROW_PITCH", 15))


def col_slide():
    shapes = ""
    for k in range(COL_N):
        shapes += base.SHAPE.format(id=2 + k, x=20 * EMU, y=(5 + 10 * k) * EMU, cx=40 * EMU, cy=8 * EMU, prst="rect")
    return base.SLIDE.format(shapes=shapes)


def row_slide():
    shapes = ""
    for k in range(ROW_N):
        shapes += base.SHAPE.format(id=2 + k, x=(5 + ROW_PITCH * k) * EMU, y=20 * EMU, cx=8 * EMU, cy=40 * EMU, prst="rect")
    return base.SLIDE.format(shapes=shapes)


def build():
    src = zipfile.ZipFile(base.TEMPLATE)
    slides = [col_slide(), row_slide()]
    n = len(slides)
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
            for i in range(n)) + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(n))
        a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
        pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
        pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', f'<p:sldSz cx="{SLIDE_W}" cy="{SLIDE_H}"/>')
        out.writestr("ppt/presentation.xml", pres)
        rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
                '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
        for i in range(n):
            rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
        rels.append("</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
        slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        for i, xml in enumerate(slides):
            out.writestr(f"ppt/slides/slide{i + 1}.xml", xml)
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
    path = os.path.join(OUT, os.environ.get("XENON_ODD_NAME", "odd_scan") + ".pptx")
    open(path, "wb").write(buf.getvalue())
    return path


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    print(build())
