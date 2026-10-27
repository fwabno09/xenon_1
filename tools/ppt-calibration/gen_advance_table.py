"""The advance widths of an authored face on the glyph ids of the bundled face that stands in for it: crates/xenon-core/src/advance_tables.rs.

usage: python -I gen_advance_table.py OUT.rs [TABLE ...]      (default: every table below; needs the real faces in C:\\Windows\\Fonts: analysis only, nothing of them is copied)

A substitute that is not metric-compatible is set at a uniform width ratio (`fonts::typeface_width_scale_pct1000`), which puts a line's total
width back and every glyph in the wrong place: DejaVu Sans against Lucida Sans Unicode scatters by 5 to 12% per glyph (`e` and `a` 6 to 7% too wide,
`i`, `l` and `f` 8% too narrow), 3 px of pen error on average at 24 px, 5 px at the end of a line. For every codepoint both faces have, the real
face's advance is recorded under the SUBSTITUTE's glyph id; the engine then sets the substitute with those advances (`fonts::with_advances`), so
the pen lands where the authored face's pen does. Units are the substitute's own (the real advance scaled by the two faces' units per em); a glyph id
appears once, the first (lowest) codepoint's advance, and the gids ascend.
"""
import os
import sys

from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "..", "..", "crates", "xenon-core", "assets", "fonts")
WIN = r"C:\Windows\Fonts"

# static name, doc line, real face, substitute face. Lucida Sans Unicode has no italic: PowerPoint shears the regular (fonts::typeface_italic_correction)
# and keeps its advances, so the slanted runs are this same stand-in and no second table is needed.
TABLES = {
    "LUCIDA_ON_DEJAVU": (
        "Lucida Sans Unicode's advance widths on DejaVu Sans Regular's glyph ids",
        os.path.join(WIN, "l_10646.ttf"),
        os.path.join(ASSETS, "dejavu-sans", "DejaVuSans.ttf"),
    ),
    "PALATINO_ON_TINOS": (
        "Palatino Linotype Regular's advance widths on Tinos Regular's glyph ids",
        os.path.join(WIN, "pala.ttf"),
        os.path.join(ASSETS, "tinos", "Tinos-Regular.ttf"),
    ),
    "PALATINO_BOLD_ON_TINOS_BOLD": (
        "Palatino Linotype Bold's advance widths on Tinos Bold's glyph ids",
        os.path.join(WIN, "palab.ttf"),
        os.path.join(ASSETS, "tinos", "Tinos-Bold.ttf"),
    ),
    "PALATINO_ITALIC_ON_TINOS_ITALIC": (
        "Palatino Linotype Italic's advance widths on Tinos Italic's glyph ids",
        os.path.join(WIN, "palai.ttf"),
        os.path.join(ASSETS, "tinos", "Tinos-Italic.ttf"),
    ),
    "PALATINO_BOLD_ITALIC_ON_TINOS_BOLD_ITALIC": (
        "Palatino Linotype Bold Italic's advance widths on Tinos Bold Italic's glyph ids",
        os.path.join(WIN, "palabi.ttf"),
        os.path.join(ASSETS, "tinos", "Tinos-BoldItalic.ttf"),
    ),
    "CAMBRIA_ON_CALADEA": (
        "Cambria Regular's advance widths on Caladea Regular's glyph ids",
        os.path.join(WIN, "cambria.ttc"),
        os.path.join(ASSETS, "caladea", "Caladea-Regular.ttf"),
    ),
    "CAMBRIA_BOLD_ON_CALADEA_BOLD": (
        "Cambria Bold's advance widths on Caladea Bold's glyph ids",
        os.path.join(WIN, "cambriab.ttf"),
        os.path.join(ASSETS, "caladea", "Caladea-Bold.ttf"),
    ),
    "CAMBRIA_ITALIC_ON_CALADEA_ITALIC": (
        "Cambria Italic's advance widths on Caladea Italic's glyph ids",
        os.path.join(WIN, "cambriai.ttf"),
        os.path.join(ASSETS, "caladea", "Caladea-Italic.ttf"),
    ),
    "CAMBRIA_BOLD_ITALIC_ON_CALADEA_BOLD_ITALIC": (
        "Cambria Bold Italic's advance widths on Caladea Bold Italic's glyph ids",
        os.path.join(WIN, "cambriaz.ttf"),
        os.path.join(ASSETS, "caladea", "Caladea-BoldItalic.ttf"),
    ),
    "CENTURY_GOTHIC_ON_LIBERATION_SANS": (
        "Century Gothic Regular's advance widths on Liberation Sans Regular's glyph ids",
        os.path.join(WIN, "GOTHIC.TTF"),
        os.path.join(ASSETS, "liberation-sans", "LiberationSans-Regular.ttf"),
    ),
    "CENTURY_GOTHIC_BOLD_ON_LIBERATION_SANS_BOLD": (
        "Century Gothic Bold's advance widths on Liberation Sans Bold's glyph ids",
        os.path.join(WIN, "GOTHICB.TTF"),
        os.path.join(ASSETS, "liberation-sans", "LiberationSans-Bold.ttf"),
    ),
    "CENTURY_GOTHIC_ITALIC_ON_LIBERATION_SANS_ITALIC": (
        "Century Gothic Italic's advance widths on Liberation Sans Italic's glyph ids",
        os.path.join(WIN, "GOTHICI.TTF"),
        os.path.join(ASSETS, "liberation-sans", "LiberationSans-Italic.ttf"),
    ),
    "CENTURY_GOTHIC_BOLD_ITALIC_ON_LIBERATION_SANS_BOLD_ITALIC": (
        "Century Gothic Bold Italic's advance widths on Liberation Sans Bold Italic's glyph ids",
        os.path.join(WIN, "GOTHICBI.TTF"),
        os.path.join(ASSETS, "liberation-sans", "LiberationSans-BoldItalic.ttf"),
    ),
}


def pairs(real_path, sub_path):
    # a collection (`cambria.ttc`) is read at its first face; the advances are scaled to the substitute's own units per em (Caladea has 1000)
    real, sub = TTFont(real_path, fontNumber=0), TTFont(sub_path)
    scale = sub["head"].unitsPerEm / real["head"].unitsPerEm
    real_cmap, sub_cmap = real.getBestCmap(), sub.getBestCmap()
    order = sub.getGlyphOrder()
    n_metrics = sub["hhea"].numberOfHMetrics
    out = {}
    for cp in sorted(sub_cmap):
        real_glyph = real_cmap.get(cp)
        if real_glyph is None:
            continue
        gid = order.index(sub_cmap[cp])
        assert gid < n_metrics, f"glyph {gid} has no hmtx entry of its own"
        out.setdefault(gid, round(real["hmtx"][real_glyph][0] * scale))
    return sorted(out.items())


def main():
    out = sys.argv[1]
    wanted = sys.argv[2:] or list(TABLES)
    parts = [
        "//! GENERATED by `tools/ppt-calibration/gen_advance_table.py` -- do not edit by hand.",
        "//!",
        "//! The advance width of every glyph an authored face shares (by codepoint) with the bundled face standing in for it, keyed by the",
        "//! SUBSTITUTE's glyph id, ascending, in the substitute's own font units (see the generator for why). The real face was read for its horizontal metrics",
        "//! only; nothing of it is copied or shipped.",
        "",
    ]
    for name in wanted:
        doc, real, sub = TABLES[name]
        rows = pairs(real, sub)
        parts.append(f"/// {doc} ({len(rows)} glyphs): `(glyph id, advance)`.")
        parts.append("#[rustfmt::skip]")
        parts.append(f"pub static {name}: &[(u16, u16)] = &[")
        for i in range(0, len(rows), 6):
            parts.append("    " + " ".join(f"({g}, {a})," for g, a in rows[i:i + 6]))
        parts.append("];")
        parts.append("")
        print(name, len(rows), "glyphs", flush=True)
    with open(out, "w", encoding="ascii", newline="\n") as fh:
        fh.write("\n".join(parts))


if __name__ == "__main__":
    main()
