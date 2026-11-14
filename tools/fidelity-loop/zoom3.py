"""PowerPoint / engine / LibreOffice crops stacked, magnified.  usage: python -I zoom3.py NAME ENGINE_DIR LO_DIR OUT.png x0 y0 x1 y1 [scale]"""
import os, sys
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fid2
name, edir, ldir, out = sys.argv[1:5]
x0, y0, x1, y1 = [int(v) for v in sys.argv[5:9]]
sc = int(sys.argv[9]) if len(sys.argv) > 9 else 4
ims = [Image.open(fid2.find_gt(name)).convert("RGB"), Image.open(os.path.join(edir, name + ".png")).convert("RGB")]
if ldir != "-":
    ims.append(Image.open(os.path.join(ldir, name + ".png")).convert("RGB"))
crops = [im.crop((x0, y0, x1, y1)).resize(((x1 - x0) * sc, (y1 - y0) * sc), Image.NEAREST) for im in ims]
w, h = crops[0].size
c = Image.new("RGB", (w, h * len(crops) + 6 * (len(crops) - 1)), (255, 0, 255))
for k, im in enumerate(crops):
    c.paste(im, (0, k * (h + 6)))
c.save(out)
print(out, c.size)
