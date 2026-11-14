"""PowerPoint | engine | LibreOffice | engine diff | LO diff for one corpus point.
usage: python -I cmp_lo.py NAME ENGINE_DIR LO_DIR OUT.png [x0 y0 x1 y1]"""
import os, sys
import numpy as np
from PIL import Image, ImageDraw
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2
name, edir, ldir, out = sys.argv[1:5]
crop = [int(v) for v in sys.argv[5:9]] if len(sys.argv) >= 9 else None
gt = Image.open(fid2.find_gt(name)).convert("RGB")
e = Image.open(os.path.join(edir, name + ".png")).convert("RGB")
l = Image.open(os.path.join(ldir, name + ".png")).convert("RGB")
def diff(x):
    d = np.clip(np.abs(np.asarray(gt, float) - np.asarray(x, float)) * 2.0, 0, 255).astype(np.uint8)
    return Image.fromarray(255 - d)
panels = [("PowerPoint", gt), ("engine", e), ("LibreOffice", l), ("diff engine", diff(e)), ("diff LibreOffice", diff(l))]
if crop:
    panels = [(t, im.crop(tuple(crop))) for t, im in panels]
w, h = panels[0][1].size
pad, head = 8, 22
canvas = Image.new("RGB", (w * 3 + pad * 2, (h + head) * 2 + pad), (235, 235, 235))
d = ImageDraw.Draw(canvas)
pos = [(0, 0), (1, 0), (2, 0), (1, 1), (2, 1)]
for (t, im), (cx, cy) in zip(panels, pos):
    x = cx * (w + pad); y = cy * (h + head + pad)
    d.text((x + 4, y + 4), t, fill=(20, 20, 20))
    canvas.paste(im, (x, y + head))
canvas.save(out)
print(out, canvas.size)
