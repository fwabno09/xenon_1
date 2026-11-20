"""PowerPoint | LibreOffice | engine for corpus points, side by side, each panel labelled with its blur against PowerPoint's own export.

usage: python -X utf8 -I side_lo.py ENGINE_DIR LO_DIR OUT.png NAME [NAME ...] [--crop x0 y0 x1 y1] [--diff]

ENGINE_DIR holds the engine's renders (`<name>.png`, as `ab_fast.sh` leaves them in `all_NAME`); LO_DIR is `lo_run.py`'s output directory (its `png/<name>.png`; a name it has no
picture for is rendered first with `lo_run.py LO_DIR 1 NAME`). One row per NAME; `--diff` adds the engine's difference image as a fourth panel (255 - 2 x |engine - PowerPoint|).
The figures are `fid2.analyze`'s `blur_abs` (a sigma-2 blurred mean absolute difference against the export: lower is better), so the panel titles say who is closer.
"""
import os
import subprocess
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import fid2  # noqa: E402


def font(size):
    for cand in (r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\arial.ttf"):
        if os.path.exists(cand):
            return ImageFont.truetype(cand, size)
    return ImageFont.load_default()


def lo_png(lo_dir, name):
    path = os.path.join(lo_dir, "png", name + ".png")
    if not os.path.exists(path):
        subprocess.run([sys.executable, "-X", "utf8", "-I", os.path.join(HERE, "lo_run.py"), lo_dir, "1", name], capture_output=True)
    return path if os.path.exists(path) else None


def blur_of(image_path, gt_name):
    """fid2's blur_abs for one render of `gt_name`, wherever the PNG lives."""
    import shutil
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        shutil.copy(image_path, os.path.join(td, gt_name + ".png"))
        result = fid2.analyze(gt_name, td)
    return result["blur_abs"] if result else float("nan")


def main():
    args = sys.argv[1:]
    diff = "--diff" in args
    args = [a for a in args if a != "--diff"]
    crop = None
    if "--crop" in args:
        i = args.index("--crop")
        crop = tuple(int(v) for v in args[i + 1:i + 5])
        del args[i:i + 5]
    engine_dir, lo_dir, out = args[:3]
    names = args[3:]
    head, gap = 40, 10
    rows = []
    for name in names:
        gt = Image.open(fid2.find_gt(name)).convert("RGB")
        en_path = os.path.join(engine_dir, name + ".png")
        engine = Image.open(en_path).convert("RGB")
        lo_path = lo_png(lo_dir, name)
        lo = Image.open(lo_path).convert("RGB") if lo_path else Image.new("RGB", gt.size, (210, 210, 210))
        panels = [("PowerPoint's own export", gt, None),
                  ("LibreOffice", lo, blur_of(lo_path, name) if lo_path else None),
                  ("engine", engine, blur_of(en_path, name))]
        if diff:
            d = 255 - np.clip(np.abs(np.asarray(gt, float) - np.asarray(engine, float)) * 2.0, 0, 255).astype(np.uint8)
            panels.append(("engine minus PowerPoint", Image.fromarray(d), None))
        rows.append((name, panels))
    f_big, f_small = font(24), font(18)
    tiles = []
    for name, panels in rows:
        w, h = panels[0][1].size
        if crop:
            w, h = crop[2] - crop[0], crop[3] - crop[1]
        tile = Image.new("RGB", (len(panels) * w + (len(panels) - 1) * gap, h + head), (245, 245, 245))
        d = ImageDraw.Draw(tile)
        for k, (title, im, blur) in enumerate(panels):
            x = k * (w + gap)
            tile.paste(im.crop(crop) if crop else im, (x, head))
            label = title if blur is None else f"{title}  (blur {blur:.2f})"
            d.text((x + 8, 6), label, fill=(25, 25, 25), font=f_big)
        d.text((tile.width - 8 - d.textlength(name, font=f_small), head - 22), name, fill=(110, 110, 110), font=f_small)
        tiles.append(tile)
    canvas = Image.new("RGB", (max(t.width for t in tiles), sum(t.height for t in tiles) + gap * (len(tiles) - 1)), (255, 255, 255))
    y = 0
    for t in tiles:
        canvas.paste(t, (0, y))
        y += t.height + gap
    canvas.save(out)
    print(out, canvas.size)


if __name__ == "__main__":
    main()
