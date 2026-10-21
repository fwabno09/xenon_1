"""Edge coverage of the filled rectangles of gen_rect_edge_decks.py, in the export and in this engine's render: for every box the left,
right, top and bottom edge as the first partially covered column/row along the box's middle reads it, next to the exact EDGE the deck
wrote. The result (every shape FILL edge in the export lands on a whole pixel, exactly where this engine's whole-pixel quads put it)
is why fills are not drawn from the exact quad.

usage: python -I report_rect_edges.py EXPORT_DIR OURS_DIR     (each holding rect_edges/slide<N>.png)
"""
import os
import sys
import numpy as np
from PIL import Image
EMU = 9525
EMU_PER_PX = 9525
def geometry(slide, j):
    col, row = j % 4, j // 4
    left_phase = (j + slide * 3) % 8 / 8.0
    top_phase = (j * 3 + slide) % 8 / 8.0
    w_extra = (j * 5 + slide * 2) % 8 / 8.0
    h_extra = (j * 7 + slide * 5) % 8 / 8.0
    x = round((40 + col * 220 + left_phase) * EMU_PER_PX); y = round((40 + row * 250 + top_phase) * EMU_PER_PX)
    cx = round((100 + w_extra) * EMU_PER_PX); cy = round((120 + h_extra) * EMU_PER_PX)
    return x / EMU, y / EMU, cx / EMU, cy / EMU
def edges(img, x, y, w, h):
    """coverage-derived edge positions along the middle row/column: left, right, top, bottom"""
    cov = (255 - img) / 255.0
    cy = int(y + h / 2); cx = int(x + w / 2)
    row = cov[cy, int(x) - 3:int(x + w) + 4]; col = cov[int(y) - 3:int(y + h) + 4, cx]
    x0 = int(x) - 3; y0 = int(y) - 3
    # left edge = first index where cov>0.001 ; position = i + (1 - cov[i])  (when cov[i] < 1)
    il = int(np.argmax(row > 0.004)); ir = len(row) - 1 - int(np.argmax(row[::-1] > 0.004))
    it = int(np.argmax(col > 0.004)); ib = len(col) - 1 - int(np.argmax(col[::-1] > 0.004))
    left = x0 + il + (1 - row[il]); right = x0 + ir + row[ir]
    top = y0 + it + (1 - col[it]); bottom = y0 + ib + col[ib]
    return left, right, top, bottom
for slide in range(4):
    gt = np.asarray(Image.open(os.path.join(sys.argv[1], "rect_edges", f"slide{slide + 1}.png")).convert("L"), dtype=float)
    me = np.asarray(Image.open(os.path.join(sys.argv[2], "rect_edges", f"slide{slide + 1}.png")).convert("L"), dtype=float)
    print(f"== slide {slide+1}")
    for j in range(8):
        x, y, w, h = geometry(slide, j)
        eg = edges(gt, x, y, w, h); eo = edges(me, x, y, w, h)
        print(f" box {j}: exact L {x:8.3f} R {x+w:8.3f} T {y:8.3f} B {y+h:8.3f} | GT L {eg[0]:8.3f} R {eg[1]:8.3f} T {eg[2]:8.3f} B {eg[3]:8.3f} | ours L {eo[0]:8.3f} R {eo[1]:8.3f} T {eo[2]:8.3f} B {eo[3]:8.3f}")
