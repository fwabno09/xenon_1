"""The corpus's measurement points: one per slide PowerPoint exported, as (name, deck path, slide number).

The export tree (XENON_GT_ROOT, default C:\\Code\\Xenon\\PPTX_PNG's) holds one directory per deck and one `slideN.png` per exported slide; the decks are
under Test_Examples (XENON_DECK_ROOT). A point's name is the directory name for slide 1 and `<directory>_s<N>` for the rest. The exporter
sanitises `=` to `_` in a directory name, so a directory is matched to its deck through both spellings.
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
GT_ROOT = os.environ.get("XENON_GT_ROOT", r"C:\Code\Xenon\PPTX_PNG's")
DECK_ROOT = os.environ.get("XENON_DECK_ROOT", os.path.join(HERE, "..", "..", "Test_Examples"))
KNOWN_EXTS = (".pptx", ".pptm", ".ppt", ".potx", ".ppsx", ".key", ".png")


def to_stem(path):
    """A deck's stem; only a known extension is stripped (four corpus decks carry dots in their names)."""
    base = os.path.basename(path.strip())
    for ext in KNOWN_EXTS:
        if base.lower().endswith(ext):
            return base[: -len(ext)]
    return base


def deck_index():
    idx = {}
    for root, _dirs, files in os.walk(DECK_ROOT):
        for f in files:
            if f.lower().endswith((".pptx", ".pptm", ".potx", ".ppsx")):
                stem = to_stem(f)
                idx.setdefault(stem, os.path.join(root, f))
                idx.setdefault(re.sub(r"[=]", "_", stem), os.path.join(root, f))
    return idx


def points():
    idx = deck_index()
    out = []
    for d in sorted(os.listdir(GT_ROOT)):
        gd = os.path.join(GT_ROOT, d)
        src = idx.get(d)
        if not os.path.isdir(gd) or src is None:
            continue
        for f in sorted(os.listdir(gd)):
            m = re.match(r"^slide(\d+)\.png$", f)
            if m:
                n = int(m.group(1))
                out.append((d if n == 1 else f"{d}_s{n}", src, n))
    return out
