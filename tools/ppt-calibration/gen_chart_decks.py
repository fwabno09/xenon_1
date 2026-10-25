"""Synthetic chart decks for the chart-layout oracle: one slide per case, one generated chart part per slide (cached data only, no workbook).

usage: python -I gen_chart_decks.py OUT_DIR CASES.json   (CASES.json: {"name": "...", "cases": [ {label, kind, w, h, ...}, ... ]}; <= 60 cases per deck)
Writes OUT_DIR/<name>.pptx and OUT_DIR/<name>_in.csv (deck,slide,label) for chart_oracle.ps1.

A case (all optional but kind, w, h):
  kind: col | bar | line | pie | scatter      w, h: the graphic frame in points
  title: text | null (no title element) ; title_sz, title_bold (run properties of a c:rich title; absent = auto title formatting)
  auto_title: true -> a c:title with no c:tx (PowerPoint's own series-name / "Chart Title" fallback)
  legend: null | r | l | t | b | tr ; legend_sz, legend_bold
  base_sz: the chartSpace c:txPr size in 1/100 pt (default 1800 as the POI samples)
  cat_sz, val_sz, cat_bold, val_bold: c:catAx / c:valAx c:txPr
  cats: [str], series: [[name, [values]]], min, max, major: value-axis scaling
  gap, overlap, labels (data labels showVal 0/1), dl_sz
"""
import io
import json
import os
import re
import sys
import zipfile
from xml.sax.saxutils import escape

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.environ.get("XENON_CHART_TEMPLATE", os.path.join(HERE, "..", "..", "Test_Examples", "pptx", "poi_bar-chart.pptx"))
EMU_PT = 12700


def rpr(sz=None, bold=None, extra=""):
    a = ""
    if sz is not None:
        a += f' sz="{int(round(sz * 100))}"'
    if bold is not None:
        a += f' b="{1 if bold else 0}"'
    return a


def txpr(sz=None, bold=None):
    if sz is None and bold is None:
        return ""
    return f'<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr{rpr(sz, bold)}/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>'


def str_cache(vals):
    pts = "".join(f'<c:pt idx="{i}"><c:v>{escape(str(v))}</c:v></c:pt>' for i, v in enumerate(vals))
    return f'<c:strLit><c:ptCount val="{len(vals)}"/>{pts}</c:strLit>'


def num_cache(vals):
    pts = "".join(f'<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>' for i, v in enumerate(vals))
    return f'<c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{len(vals)}"/>{pts}</c:numLit>'


def chart_xml(c):
    kind = c["kind"]
    cats = c.get("cats") or ["1st Qtr", "2nd Qtr", "3rd Qtr", "4th Qtr"]
    series = c.get("series") or [["Sales", [8.2, 3.2, 1.4, 1.2]]]
    sers = ""
    for i, (name, vals) in enumerate(series):
        dl = ""
        if c.get("labels"):
            dl = f'<c:dLbls>{txpr(c.get("dl_sz"), None)}<c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>'
        if kind == "scatter":
            xs = c.get("xs") or list(range(1, len(vals) + 1))
            sers += (f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>{escape(name)}</c:v></c:tx>{dl}'
                     f'<c:xVal>{num_cache(xs)}</c:xVal><c:yVal>{num_cache(vals)}</c:yVal><c:smooth val="0"/></c:ser>')
        else:
            inv = '<c:invertIfNegative val="0"/>' if kind in ("col", "bar") else ""
            mk = '<c:marker><c:symbol val="none"/></c:marker>' if kind == "line" and c.get("no_marker") else ""
            sm = '<c:smooth val="0"/>' if kind == "line" else ""
            sers += (f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>{escape(name)}</c:v></c:tx>{inv}{mk}{dl}'
                     f'<c:cat>{str_cache(cats)}</c:cat><c:val>{num_cache(vals)}</c:val>{sm}</c:ser>')
    ax_cat, ax_val = "111111111", "222222222"
    tick = c.get("ticks", "out")
    scaling = '<c:scaling><c:orientation val="minMax"/>'
    if c.get("max") is not None:
        scaling += f'<c:max val="{c["max"]}"/>'
    if c.get("min") is not None:
        scaling += f'<c:min val="{c["min"]}"/>'
    scaling += "</c:scaling>"
    major = f'<c:majorUnit val="{c["major"]}"/>' if c.get("major") is not None else ""
    if kind in ("col", "bar"):
        bar_dir = "col" if kind == "col" else "bar"
        gap = f'<c:gapWidth val="{c["gap"]}"/>' if c.get("gap") is not None else '<c:gapWidth val="150"/>'
        overlap = f'<c:overlap val="{c["overlap"]}"/>' if c.get("overlap") is not None else ""
        plot = (f'<c:barChart><c:barDir val="{bar_dir}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{sers}'
                f'{gap}{overlap}<c:axId val="{ax_cat}"/><c:axId val="{ax_val}"/></c:barChart>')
        cat_pos, val_pos = ("l", "b") if kind == "bar" else ("b", "l")
    elif kind == "line":
        plot = (f'<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{sers}<c:marker val="1"/>'
                f'<c:axId val="{ax_cat}"/><c:axId val="{ax_val}"/></c:lineChart>')
        cat_pos, val_pos = "b", "l"
    elif kind == "pie":
        plot = f'<c:pieChart><c:varyColors val="1"/>{sers}<c:firstSliceAng val="0"/></c:pieChart>'
        cat_pos = val_pos = None
    elif kind == "scatter":
        plot = (f'<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>{sers}'
                f'<c:axId val="{ax_cat}"/><c:axId val="{ax_val}"/></c:scatterChart>')
        cat_pos, val_pos = "b", "l"
    else:
        raise SystemExit("unknown kind " + kind)
    axes = ""
    if cat_pos:
        grid = "<c:majorGridlines/>" if c.get("grid", True) else ""
        cat_tag = "c:valAx" if kind == "scatter" else "c:catAx"
        cat_extra = ('<c:crossBetween val="midCat"/>' if kind == "scatter" else
                     '<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/>')
        axes += (f'<{cat_tag}><c:axId val="{ax_cat}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{cat_pos}"/>'
                 f'<c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="{tick}"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>'
                 f'{txpr(c.get("cat_sz"), c.get("cat_bold"))}<c:crossAx val="{ax_val}"/>{cat_extra}</{cat_tag}>')
        axes += (f'<c:valAx><c:axId val="{ax_val}"/>{scaling}<c:delete val="0"/><c:axPos val="{val_pos}"/>{grid}<c:numFmt formatCode="General" sourceLinked="1"/>'
                 f'<c:majorTickMark val="{tick}"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>{txpr(c.get("val_sz"), c.get("val_bold"))}'
                 f'<c:crossAx val="{ax_cat}"/><c:crossBetween val="between"/>{major}</c:valAx>')
    title = ""
    atd = '<c:autoTitleDeleted val="1"/>'
    if c.get("title") is not None:
        r = f'<a:rPr lang="en-US"{rpr(c.get("title_sz"), c.get("title_bold"))}/>'
        title = (f'<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr><a:r>{r}<a:t>{escape(c["title"])}</a:t></a:r></a:p></c:rich></c:tx>'
                 f'<c:layout/><c:overlay val="0"/></c:title>')
        atd = '<c:autoTitleDeleted val="0"/>'
    elif c.get("auto_title"):
        title = '<c:title><c:layout/><c:overlay val="0"/></c:title>'
        atd = '<c:autoTitleDeleted val="0"/>'
    legend = ""
    if c.get("legend"):
        legend = (f'<c:legend><c:legendPos val="{c["legend"]}"/><c:layout/><c:overlay val="0"/>'
                  f'{txpr(c.get("legend_sz"), c.get("legend_bold"))}</c:legend>')
    base = c.get("base_sz", 1800)
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
            '<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
            'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:date1904 val="0"/><c:lang val="en-US"/><c:roundedCorners val="0"/>'
            f'<c:chart>{title}{atd}<c:plotArea><c:layout/>{plot}{axes}</c:plotArea>{legend}<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>'
            f'<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{base}"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:chartSpace>')


SLIDE = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
         '<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
         'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
         '<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Chart 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>'
         '<p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">'
         '<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId2"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld>'
         '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')


def build(out_dir, spec):
    name, cases = spec["name"], spec["cases"]
    assert len(cases) <= 60
    src = zipfile.ZipFile(TEMPLATE)
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
        for info in src.infolist():
            n = info.filename
            if n.startswith(("ppt/slides/", "ppt/charts/", "ppt/embeddings/")) or n in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels", "docProps/thumbnail.jpeg"):
                continue
            if n == "_rels/.rels":
                data = src.read(n).decode("utf-8")
                data = re.sub(r"<Relationship [^>]*thumbnail[^>]*/>", "", data)
                out.writestr(n, data)
                continue
            out.writestr(n, src.read(n))
        ct = src.read("[Content_Types].xml").decode("utf-8")
        ct = re.sub(r"<Override PartName=\"/ppt/(slides|charts)/[^>]*/>", "", ct)
        ct = re.sub(r"<Default Extension=\"(xlsx|jpeg)\"[^>]*/>", "", ct)
        add = ""
        for i in range(len(cases)):
            add += f'<Override PartName="/ppt/slides/slide{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>'
            add += f'<Override PartName="/ppt/charts/chart{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>'
        ct = ct.replace("</Types>", add + "</Types>")
        out.writestr("[Content_Types].xml", ct)
        pres = src.read("ppt/presentation.xml").decode("utf-8")
        ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{100 + i}"/>' for i in range(len(cases)))
        if "<p:sldIdLst>" in pres:
            a, b = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
            pres = pres[:a] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b:]
        else:
            pres = pres.replace("</p:sldMasterIdLst>", "</p:sldMasterIdLst><p:sldIdLst>" + ids + "</p:sldIdLst>")
        out.writestr("ppt/presentation.xml", pres)
        rels = src.read("ppt/_rels/presentation.xml.rels").decode("utf-8")
        rels = re.sub(r"<Relationship [^>]*Target=\"slides/[^>]*/>", "", rels)
        add = "".join(f'<Relationship Id="rId{100 + i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>' for i in range(len(cases)))
        rels = rels.replace("</Relationships>", add + "</Relationships>")
        out.writestr("ppt/_rels/presentation.xml.rels", rels)
        # the slide's layout: the template's slide1 rels point at one
        srel = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
        layout = re.search(r'Target="(\.\./slideLayouts/[^"]+)"', srel).group(1)
        for i, c in enumerate(cases):
            x = int(c.get("x", 20) * EMU_PT)
            y = int(c.get("y", 20) * EMU_PT)
            out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(x=x, y=y, cx=int(c["w"] * EMU_PT), cy=int(c["h"] * EMU_PT)))
            out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels",
                         '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                         f'<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="{layout}"/>'
                         f'<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart{i + 1}.xml"/></Relationships>')
            out.writestr(f"ppt/charts/chart{i + 1}.xml", chart_xml(c))
    os.makedirs(out_dir, exist_ok=True)
    path = os.path.abspath(os.path.join(out_dir, name + ".pptx"))
    open(path, "wb").write(buf.getvalue())
    with open(os.path.join(out_dir, name + "_in.csv"), "w", newline="", encoding="utf-8") as fh:
        fh.write("deck,slide,label\n")
        for i, c in enumerate(cases):
            fh.write(f'{path},{i + 1},{c["label"]}\n')
    return path


if __name__ == "__main__":
    out_dir, spec_path = sys.argv[1:3]
    print(build(out_dir, json.load(open(spec_path, encoding="utf-8"))))
