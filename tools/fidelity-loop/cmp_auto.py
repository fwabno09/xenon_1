"""Auto-cropped PowerPoint | engine | LibreOffice | diff engine | diff LO.  usage: python -I cmp_auto.py NAME ENGINE_DIR LO_DIR OUT.png [pad] [maxw]"""
import os, sys
import numpy as np
from PIL import Image, ImageDraw
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2
name, edir, ldir, out = sys.argv[1:5]
pad_c = int(sys.argv[5]) if len(sys.argv) > 5 else 16
maxw = int(sys.argv[6]) if len(sys.argv) > 6 else 640
gt = Image.open(fid2.find_gt(name)).convert("RGB")
e = Image.open(os.path.join(edir, name + ".png")).convert("RGB")
l = Image.open(os.path.join(ldir, name + ".png")).convert("RGB")
G = np.asarray(gt, float)
dE = np.abs(G - np.asarray(e, float)).sum(axis=2)
dL = np.abs(G - np.asarray(l, float)).sum(axis=2)
m = (dE > 60) | (dL > 60)
ys, xs = np.nonzero(m)
if len(ys) == 0:
    x0, y0, x1, y1 = 0, 0, gt.size[0], gt.size[1]
else:
    x0, y0, x1, y1 = max(xs.min() - pad_c, 0), max(ys.min() - pad_c, 0), min(xs.max() + pad_c, gt.size[0]), min(ys.max() + pad_c, gt.size[1])
def diff(x):
    d = np.clip(np.abs(G - np.asarray(x, float)) * 2.0, 0, 255).astype(np.uint8)
    return Image.fromarray(255 - d)
panels = [("PowerPoint", gt), ("engine", e), ("LibreOffice", l), ("diff engine", diff(e)), ("diff LO", diff(l))]
panels = [(t, im.crop((x0, y0, x1, y1))) for t, im in panels]
w, h = panels[0][1].size
sc = min(1.0, maxw / w)
if sc < 1.0:
    panels = [(t, im.resize((max(1, int(w * sc)), max(1, int(h * sc))), Image.LANCZOS)) for t, im in panels]
    w, h = panels[0][1].size
pad, head = 6, 18
canvas = Image.new("RGB", (w * 3 + pad * 2, (h + head) * 2 + pad), (235, 235, 235))
d = ImageDraw.Draw(canvas)
pos = [(0, 0), (1, 0), (2, 0), (1, 1), (2, 1)]
for (t, im), (cx, cy) in zip(panels, pos):
    x = cx * (w + pad); y = cy * (h + head + pad)
    d.text((x + 4, y + 3), t, fill=(20, 20, 20))
    canvas.paste(im, (x, y + head))
canvas.save(out)
print(out, canvas.size, "crop", (x0, y0, x1, y1), "scale %.2f" % sc)
