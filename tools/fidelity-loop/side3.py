"""PowerPoint | engine | difference for one corpus point.  usage: python -I side3.py NAME RENDER_DIR OUT.png [x0 y0 x1 y1]"""
import os, sys
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2
name, d, out = sys.argv[1:4]
crop = [int(v) for v in sys.argv[4:8]] if len(sys.argv) >= 8 else None
gt = Image.open(fid2.find_gt(name)).convert("RGB")
e = Image.open(os.path.join(d, name + ".png")).convert("RGB")
df = Image.fromarray(255 - np.clip(np.abs(np.asarray(gt, float) - np.asarray(e, float)) * 2.0, 0, 255).astype(np.uint8))
ims = [gt, e, df]
if crop:
    ims = [im.crop(tuple(crop)) for im in ims]
w, h = ims[0].size
c = Image.new("RGB", (w * 3 + 16, h), (235, 235, 235))
for k, im in enumerate(ims):
    c.paste(im, (k * (w + 8), 0))
c.save(out)
print(out, c.size)
