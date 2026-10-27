"""Lab decks for the SYNTHETIC BOLD of a CHART label in a face with one weight (Lucida Sans Unicode): copies of the aascu deck whose slide 5 chart
(`ppt/charts/chart1.xml`: a 3-D column chart, bold 14 pt data labels, bold category labels that PowerPoint turns 45 degrees) has the size and weight of its
data labels or of its category labels replaced, so PowerPoint's own regular and bold exports of the same labels can be read against each other
(`report_chart_bold.py`).

usage: python gen_chart_bold_decks.py OUT_DIR [--labels data|cat] [--sizes 1000,1400,...] [--keep N] [--rot 60000THS] [--deck PATH]

  --labels  which labels change: `data` (the data labels; the category axis keeps its `b="1"`) or `cat` (the category axis; the data labels become regular 10 pt)
  --sizes   label sizes in hundredths of a point (default 1000,1400,2000,2800); every size is written at b=0 and b=1
  --keep    keep only the first N categories (default all 21: the labels then overlap above 20 pt; with 5 nothing does, and the category labels stay flat)
  --rot     with `--labels cat`: force the category labels' `bodyPr@rot` (-2700000 = 45 degrees up, -5400000 = 90)
Writes OUT_DIR/{data|cat}{_k<N>}{_r<ROT>}_<size>_b<0|1>.pptx. Export them with export_slides.ps1 (34 slides each; slide 5 is the chart).
"""
import argparse
import os
import re
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
DECK = os.path.join(HERE, "..", "..", "Test_Examples", "pptx", "poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx")
DATA_LABELS = '<a:defRPr sz="1400" b="1"/>'
CAT_AXIS = '<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr b="1"/></a:pPr>'


def keep_first(block, keep):
    block = block.replace('<c:ptCount val="21"/>', f'<c:ptCount val="{keep}"/>')
    return re.sub(r'<c:pt idx="(\d+)"><c:v>[^<]*</c:v></c:pt>', lambda m: m.group(0) if int(m.group(1)) < keep else "", block)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out_dir")
    ap.add_argument("--labels", choices=["data", "cat"], default="data")
    ap.add_argument("--sizes", default="1000,1400,2000,2800")
    ap.add_argument("--keep", type=int, default=21)
    ap.add_argument("--rot", default=None)
    ap.add_argument("--deck", default=DECK)
    args = ap.parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    # Every entry is read up front: `writestr(ZipInfo)` rewrites the info's header offset, which would corrupt later reads of the same infos.
    with zipfile.ZipFile(args.deck) as zin:
        entries = [(item.filename, zin.read(item.filename)) for item in zin.infolist()]
    chart = dict(entries)["ppt/charts/chart1.xml"].decode("utf8")
    assert chart.count(DATA_LABELS) == 1 and chart.count(CAT_AXIS) == 1, "slide 5's chart is not the one this script was written against"
    if args.keep != 21:
        chart = re.sub(r"<c:cat>.*?</c:cat>", lambda m: keep_first(m.group(0), args.keep), chart, flags=re.S)
        chart = re.sub(r"<c:val>.*?</c:val>", lambda m: keep_first(m.group(0), args.keep), chart, flags=re.S)
    if args.labels == "cat":
        chart = chart.replace(DATA_LABELS, '<a:defRPr sz="1000" b="0"/>')
    tag = args.labels + (f"_k{args.keep}" if args.keep != 21 else "") + (f"_r{args.rot}" if args.rot else "")
    for sz in (int(v) for v in args.sizes.split(",")):
        for b in (0, 1):
            if args.labels == "data":
                new_chart = chart.replace(DATA_LABELS, f'<a:defRPr sz="{sz}" b="{b}"/>')
            else:
                body = f'<a:bodyPr rot="{args.rot}" vert="horz"/>' if args.rot else "<a:bodyPr/>"
                new_chart = chart.replace(CAT_AXIS, f'<c:txPr>{body}<a:lstStyle/><a:p><a:pPr><a:defRPr sz="{sz}" b="{b}"/></a:pPr>')
            dst = os.path.join(args.out_dir, f"{tag}_{sz}_b{b}.pptx")
            with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as zout:
                for name, data in entries:
                    zout.writestr(name, new_chart.encode("utf8") if name == "ppt/charts/chart1.xml" else data)
            print(dst)


if __name__ == "__main__":
    main()
