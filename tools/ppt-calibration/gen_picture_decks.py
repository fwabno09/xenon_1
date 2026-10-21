"""How does PowerPoint resample a picture? One 512 x 384 test image (band A: a vertical black/white step edge and a horizontal one; band B: a horizontal frequency chirp from 0 to 0.5 cycles per
pixel; band C: 1-pixel noise) drawn once per slide at a scale factor (XENON_PIC_SCALES, default 1, 0.75, 0.5, 0.3333, 0.25, 0.2, 1.25, 1.5) with its top-left on a whole pixel and, for the odd
scales, a fractional size. fit_picture_kernel.py resamples the same source with candidate kernels (box / area, triangle, Catmull-Rom, Mitchell, cubic B-spline, Lanczos 2 and 3, nearest; each with and
without the minification pre-filter) and reports which one the export agrees with, per band and scale.

usage: python -I gen_picture_decks.py OUT_DIR       (writes OUT_DIR/pictures.pptx and OUT_DIR/source.png)
Environment: XENON_PIC_SCALES (comma-separated), XENON_PIC_CROP (srcRect l,t,r,b in thousandths of a percent), XENON_PIC_SRGB (tag the image with an sRGB chunk), XENON_PIC_FILE (a real PNG instead of the test pattern), XENON_PIC_SIZE (image size, default 512,384), XENON_PIC_XOFF (a fractional pixel offset added to the picture's left edge, default 0), XENON_PIC_NAME (default pictures).
"""
import io
import os
import sys
import zipfile

import numpy as np
from PIL import Image, PngImagePlugin

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.environ.get(
    "XENON_CALIB_TEMPLATE",
    os.path.join(HERE, "..", "..", "Test_Examples", "google_slides", "gslides_002_text_heavy_4sl.pptx"),
)
OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
SCALES = [float(v) for v in os.environ.get("XENON_PIC_SCALES", "1,0.75,0.5,0.3333,0.25,0.2,1.25,1.5").split(",")]
XOFF = float(os.environ.get("XENON_PIC_XOFF", "0"))
NAME = os.environ.get("XENON_PIC_NAME", "pictures")
CROP = [int(v) for v in os.environ["XENON_PIC_CROP"].split(",")] if os.environ.get("XENON_PIC_CROP") else None  # srcRect l,t,r,b in thousandths of a percent (1/1000 %)
EMU = 9525
W, H = [int(v) for v in os.environ.get("XENON_PIC_SIZE", "512,384").split(",")]  # the test image's size in pixels (bands are thirds of its height)


def make_source():
    img = np.zeros((H, W), dtype=np.uint8)
    # band A (rows 0-127): left half black, right half white (vertical edge at x = 256); rows 64-127: top black, bottom white split at y = 96 on the left quarter (horizontal edge)
    t3 = H // 3
    img[0:t3, W // 2:] = 255
    img[t3 * 3 // 4:t3, 0:W // 4] = 255
    img[t3 // 2:t3 * 3 // 4, 0:W // 4] = 0
    # band B (rows 128-255): chirp, phase(x) = 2 pi * 0.25 * x^2 / W  -> local frequency 0.5 * x / W cycles per pixel (Nyquist at the right edge)
    x = np.arange(W)
    chirp = 127.5 + 127.5 * np.sin(2 * np.pi * 0.25 * x.astype(float) ** 2 / W)
    img[t3:2 * t3, :] = np.round(chirp).astype(np.uint8)[None, :]
    # band C (rows 256-383): deterministic 1-px noise
    rng = np.random.default_rng(20261021)
    img[2 * t3:3 * t3, :] = (rng.random((t3, W)) > 0.5).astype(np.uint8) * 255
    return Image.fromarray(img, "L").convert("RGB")


SLIDE = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    <p:pic><p:nvPicPr><p:cNvPr id="2" name="Picture 2"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>
<p:blipFill><a:blip r:embed="rId50"/>{src_rect}<a:stretch><a:fillRect/></a:stretch></p:blipFill>
<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>
  </p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"""

PNG_INFO = None
if os.environ.get("XENON_PIC_SRGB"):  # tag the image with an sRGB chunk (rendering intent 0), like a screenshot saved by a colour-managed tool
    PNG_INFO = PngImagePlugin.PngInfo()
    PNG_INFO.add(b"sRGB", bytes([0]))
src_png = io.BytesIO()
if os.environ.get("XENON_PIC_FILE"):  # use a real image file as the picture instead of the test pattern
    raw = open(os.environ["XENON_PIC_FILE"], "rb").read()
    src_png.write(raw)
    open(os.path.join(OUT, "source.png"), "wb").write(raw)
    W, H = Image.open(io.BytesIO(raw)).size
else:
    make_source().save(src_png, "PNG", pnginfo=PNG_INFO)
    make_source().save(os.path.join(OUT, "source.png"), pnginfo=PNG_INFO)
src = zipfile.ZipFile(TEMPLATE)
buf = io.BytesIO()
with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as out:
    for info in src.infolist():
        name = info.filename
        if name.startswith("ppt/slides/") or name in ("[Content_Types].xml", "ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"):
            continue
        out.writestr(name, src.read(name))
    out.writestr("ppt/media/pictest.png", src_png.getvalue())
    ct = src.read("[Content_Types].xml").decode("utf-8")
    ct = "\n".join(l for l in ct.splitlines() if "/ppt/slides/slide" not in l)
    if 'Extension="png"' not in ct:
        ct = ct.replace("<Override", '<Default Extension="png" ContentType="image/png"/><Override', 1)
    ct = ct.replace("</Types>", "".join(
        f'  <Override PartName="/ppt/slides/slide{i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>\n'
        for i in range(len(SCALES))) + "</Types>")
    out.writestr("[Content_Types].xml", ct)
    pres = src.read("ppt/presentation.xml").decode("utf-8")
    ids = "".join(f'<p:sldId id="{256 + i}" r:id="rId{i + 2}"/>' for i in range(len(SCALES)))
    a_, b_ = pres.index("<p:sldIdLst>"), pres.index("</p:sldIdLst>") + len("</p:sldIdLst>")
    pres = pres[:a_] + "<p:sldIdLst>" + ids + "</p:sldIdLst>" + pres[b_:]
    pres = pres.replace('<p:sldSz cx="12192000" cy="6858000"/>', '<p:sldSz cx="9144000" cy="6858000"/>')
    out.writestr("ppt/presentation.xml", pres)
    rels = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">',
            '  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>']
    for i in range(len(SCALES)):
        rels.append(f'  <Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i + 1}.xml"/>')
    rels.append("</Relationships>")
    out.writestr("ppt/_rels/presentation.xml.rels", "\n".join(rels))
    slide_rels = src.read("ppt/slides/_rels/slide1.xml.rels").decode("utf-8")
    slide_rels = slide_rels.replace("</Relationships>", '  <Relationship Id="rId50" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/pictest.png"/>\n</Relationships>')
    for i, s in enumerate(SCALES):
        x_px, y_px = 40 + XOFF, 40
        keep_w, keep_h = (1 - (CROP[0] + CROP[2]) / 100000.0, 1 - (CROP[1] + CROP[3]) / 100000.0) if CROP else (1.0, 1.0)
        src_rect = f'<a:srcRect l="{CROP[0]}" t="{CROP[1]}" r="{CROP[2]}" b="{CROP[3]}"/>' if CROP else ""
        out.writestr(f"ppt/slides/slide{i + 1}.xml", SLIDE.format(x=int(round(x_px * EMU)), y=int(round(y_px * EMU)), cx=int(round(W * keep_w * s * EMU)), cy=int(round(H * keep_h * s * EMU)), src_rect=src_rect))
        out.writestr(f"ppt/slides/_rels/slide{i + 1}.xml.rels", slide_rels)
path = os.path.join(OUT, NAME + ".pptx")
open(path, "wb").write(buf.getvalue())
with open(os.path.join(OUT, "meta_pictures.csv"), "w", encoding="utf-8") as f:
    f.write("slide,scale,x_px,y_px,w_px,h_px\n")
    for i, s in enumerate(SCALES):
        f.write(f"{i + 1},{s},{40 + XOFF},40,{W * s},{H * s}\n")
print(path, "scales", SCALES)
