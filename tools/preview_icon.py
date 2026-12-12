#!/usr/bin/env python3
"""Draw Xenon's icon for Windows: tools/preview-package/xenon.ico.

The mark is the page's own tab icon (`FAVICON_SVG` in
crates/xenon-ui/src/lib.rs): a violet tile with two white chevrons. Windows
wants an .ico that holds a picture for each size it shows an icon at, so
the mark is drawn here from the same numbers, once for each size. The
installer carries the file for its own icon and for the shortcuts it makes
(tools/preview-package/xenon-setup.iss).

The .ico is committed. This tool is run by hand, on a computer that has
Pillow, when the mark changes:

    python tools/preview_icon.py

tools/test_preview_icon.py reads the committed file without Pillow, and
holds this tool's numbers against the tab icon's.
"""
import io
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import protected_files  # noqa: E402

OUT = "tools/preview-package/xenon.ico"
# The numbers of FAVICON_SVG, in its 64-unit square.
BOX = 64
CORNER = 15
FROM, TO = "#7c3aed", "#c084fc"
CHEVRONS = "M17 18 L29 32 L17 46 M47 18 L35 32 L47 46"
STROKE = 7
SIZES = (16, 20, 24, 32, 40, 48, 64, 256)
AS_PNG = 256  # Windows reads a PNG inside an .ico at this size; smaller ones are bitmaps
FINER = 4  # drawn this many times larger, then reduced, for smooth edges


def rgb(colour):
    return tuple(int(colour[i:i + 2], 16) for i in (1, 3, 5))


def lines(path):
    """The polylines of an SVG path that has only `M x y` and `L x y`."""
    found = []
    for part in path.split("M")[1:]:
        numbers = [float(word) for word in part.replace("L", " ").split()]
        found.append(list(zip(numbers[0::2], numbers[1::2])))
    return found


def drawn(size):
    """The mark, `size` pixels square, as a Pillow RGBA image."""
    from PIL import Image, ImageDraw
    side = size * FINER
    unit = side / BOX
    start, end = rgb(FROM), rgb(TO)
    # The gradient runs corner to corner; a point's place on it is (x + y).
    ramp = [tuple(round(a + (b - a) * step / (2 * side - 2)) for a, b in zip(start, end))
            for step in range(2 * side - 1)]
    colour = Image.new("RGB", (side, side))
    colour.putdata([ramp[x + y] for y in range(side) for x in range(side)])
    pen = ImageDraw.Draw(colour)
    width = STROKE * unit
    for line in lines(CHEVRONS):
        points = [(x * unit, y * unit) for x, y in line]
        pen.line(points, fill=(255, 255, 255), width=round(width), joint="curve")
        for x, y in points:  # round ends and round corners
            pen.ellipse([x - width / 2, y - width / 2, x + width / 2, y + width / 2], fill=(255, 255, 255))
    tile = Image.new("L", (side, side), 0)
    ImageDraw.Draw(tile).rounded_rectangle([0, 0, side - 1, side - 1], radius=CORNER * unit, fill=255)
    # Colour and coverage are reduced apart, so that no dark edge comes in
    # from outside the tile.
    small = colour.resize((size, size), Image.Resampling.LANCZOS)
    small.putalpha(tile.resize((size, size), Image.Resampling.LANCZOS))
    return small


def as_bitmap(image):
    """A picture as an .ico stores a bitmap: a header, the rows from the
    bottom up as B, G, R, A, then a one-bit mask of what is see-through."""
    side = image.width
    raw = image.tobytes("raw", "BGRA")
    rows = [raw[y * side * 4:(y + 1) * side * 4] for y in range(side)]
    mask = []
    for row in rows:
        bits = bytearray(((side + 31) // 32) * 4)
        for x in range(side):
            if row[x * 4 + 3] == 0:
                bits[x // 8] |= 0x80 >> (x % 8)
        mask.append(bytes(bits))
    header = struct.pack("<IiiHHIIiiII", 40, side, side * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    return header + b"".join(reversed(rows)) + b"".join(reversed(mask))


def as_png(image):
    out = io.BytesIO()
    image.save(out, format="PNG", optimize=True)
    return out.getvalue()


def ico(frames):
    """An .ico file of `(size, bytes)` frames."""
    head = struct.pack("<HHH", 0, 1, len(frames))
    at = len(head) + 16 * len(frames)
    entries, bodies = [], []
    for size, body in frames:
        entries.append(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(body), at))
        bodies.append(body)
        at += len(body)
    return head + b"".join(entries) + b"".join(bodies)


def main(root=protected_files.ROOT):
    frames = []
    for size in SIZES:
        image = drawn(size)
        frames.append((size, as_png(image) if size >= AS_PNG else as_bitmap(image)))
    out = os.path.join(str(root), *OUT.split("/"))
    with open(out, "wb") as f:
        f.write(ico(frames))
    print("%s: %d pictures, %d bytes" % (OUT, len(frames), os.path.getsize(out)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
