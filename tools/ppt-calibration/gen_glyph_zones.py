"""Generate crates/xenon-core/src/glyph_zones.rs from the probe outputs (hinted_<face>.csv, the 2048-ppem ratio table).

The tables are DATA read once from the real faces installed on the measurement machine; nothing of the fonts is copied or
shipped. Each table is the whole-pixel height PowerPoint's grid-fitted text reaches for the four vertical zones at every
integer em size from 8 to 135 px, stored as the difference from floor(units * ppem / 2048), one character per size
('0'..'6' = -3..+3).
"""
import math
import os
import sys

D = os.path.dirname(os.path.abspath(__file__))
OUT = os.environ.get("XENON_ZONES_OUT", os.path.join(D, "glyph_zones.rs"))

# units (1/2048 em) of the flat zone glyphs H, x, l, p, from the unhinted outlines at 2048 ppem
RATIOS = {
    "calibri": (0.634766, 0.466797, 0.680176, 0.177734),
    "calibrib": (0.634766, 0.471680, 0.679688, 0.177246),
    "calibril": (0.634766, 0.464355, 0.680664, 0.178223),
    "arial": (0.715820, 0.518555, 0.715820, 0.198730),
    "arialbd": (0.715820, 0.518555, 0.715820, 0.197266),
    "arialbi": (0.715820, 0.518555, 0.715820, 0.197754),
    "times": (0.662109, 0.447266, 0.694336, 0.213867),
    "timesbd": (0.662109, 0.456543, 0.662109, 0.213867),
    "timesi": (0.662109, 0.441895, 0.694336, 0.213867),
    "timesbi": (0.662109, 0.452637, 0.677246, 0.213867),
    "cour": (0.571289, 0.422852, 0.612793, 0.188477),
    "courbd": (0.592285, 0.443359, 0.633301, 0.208984),
    "cambria": (0.666504, 0.466797, 0.698730, 0.209961),
    "cambriab": (0.666504, 0.484375, 0.699219, 0.209961),
}

# (Rust name, face key, doc line)
TABLES = [
    ("CALIBRI", "calibri", "Calibri regular and italic"),
    ("CALIBRI_BOLD", "calibrib", "Calibri bold and bold italic"),
    ("CALIBRI_LIGHT", "calibril", "Calibri Light and Light Italic"),
    ("ARIAL", "arial", "Arial regular and italic"),
    ("ARIAL_BOLD", "arialbd", "Arial bold"),
    ("ARIAL_BOLD_ITALIC", "arialbi", "Arial bold italic"),
    ("TIMES_NEW_ROMAN", "times", "Times New Roman regular"),
    ("TIMES_NEW_ROMAN_BOLD", "timesbd", "Times New Roman bold"),
    ("TIMES_NEW_ROMAN_ITALIC", "timesi", "Times New Roman italic"),
    ("TIMES_NEW_ROMAN_BOLD_ITALIC", "timesbi", "Times New Roman bold italic"),
    ("COURIER_NEW", "cour", "Courier New regular and italic"),
    ("COURIER_NEW_BOLD", "courbd", "Courier New bold and bold italic"),
    ("CAMBRIA", "cambria", "Cambria regular and italic"),
    ("CAMBRIA_BOLD", "cambriab", "Cambria bold and bold italic"),
]
ZONES = ["cap height `H`", "x-height `x`", "ascender `l`", "descender `p`"]
FIRST, COUNT = 8, 128


def hinted(face):
    rows = {}
    for line in open(os.path.join(D, f"hinted_{face}.csv"), encoding="utf-8"):
        t = line.split()
        if len(t) == 5 and t[0].isdigit():
            rows[int(t[0])] = [float(x) for x in t[1:]]
    return rows


def table(face):
    units = [round(r * 2048) for r in RATIOS[face]]
    for u, r in zip(units, RATIOS[face]):
        assert abs(u - r * 2048) < 0.2, (face, u, r)
    rows = hinted(face)
    strings = []
    for z in range(4):
        chars = []
        for ppem in range(FIRST, FIRST + COUNT):
            h = int(math.floor(rows[ppem][z] + 0.5))
            delta = h - (units[z] * ppem // 2048)
            assert -3 <= delta <= 3, (face, z, ppem, delta)
            chars.append(chr(ord("3") + delta))
        strings.append("".join(chars))
    return units, strings


out = []
w = out.append
w("""//! The **hinted vertical zones** of the typefaces PowerPoint draws, as measured data
//! (`xenon_raster::backend::GlyphZones`), and the table that says which authored
//! typeface has one.
//!
//! PowerPoint's exported text is grid-fitted: at an integer em size in pixels `p`, a
//! flat-topped capital is a whole number of rows tall, so is a lower-case `x`, an
//! ascender stem and a descender tail, each with a crisp edge, and the baseline sits on
//! a pixel row. A substitute face drawn unhinted (this engine's Carlito for Calibri,
//! Liberation Sans for Arial, ...) has the same advance widths but heights a few percent
//! off, and soft edges. `xenon_raster` maps the substitute's own heights onto the ones
//! recorded here (`xenon_raster::glyph::vertical_fit`) and puts the baseline on a whole
//! pixel; this module is where those heights come from.
//!
//! **Where the numbers come from.** The real faces installed on the measurement machine
//! (Calibri 6.27, Arial 7.06, Times New Roman 7.12, Courier New 6.95, Cambria 6.99), read
//! through `skrifa` 0.45.1's TrueType interpreter with the settings that reproduce the
//! export: a smooth target, symmetric rendering, `preserve_linear_metrics` (vertical
//! hinting only; advances and x positions are not touched). Each table is the
//! height the hinted outline of `H`, `x`, `l` and `p` reaches at every integer em size
//! from 8 to 135 px -- below 8 px the fonts' own hinting switches off and the heights
//! are fractional, so no fit is made there. The fonts were read only to derive these
//! numbers; nothing is copied, embedded or shipped, the same measure-once-and-record
//! pattern `fonts::typeface_width_scale_pct1000` already uses.
//!
//! **Why the interpreter's answer is the right one.** `gslides_002_text_heavy_4sl`
//! slide 1's 18 pt Calibri line is 24 px per em; PowerPoint's export draws its `L` exactly
//! 15 rows tall with a crisp top and bottom (this engine's Carlito drew it 15.5 and
//! soft) and its lower-case stems 11 rows, its ascenders 16 -- and `skrifa` run on the
//! real `calibri.ttf` at 24 px says cap 15, x-height 11, ascender 16. Plain rounding of
//! the unhinted height (`0.6348 * 24 = 15.2`, `0.4668 * 24 = 11.2`) agrees with the
//! interpreter on only 69 to 83% of the (size, zone) cells from 8 to 72 px over these
//! faces, and the corpus agrees with the interpreter: in a Calibri-only prototype over a
//! 664-slide subset, fitting to the interpreter's heights scored -20.8 against -15.1 for
//! fitting to rounded ones.
//!
//! **Encoding.** A table stores, for each zone, the real face's own height in
//! `1/2048` em (`units`, exact -- every one of these faces is a 2048-unit face) and, for
//! each integer size from 8 to 135, the difference between the hinted whole-pixel height
//! and `floor(units * size / 2048)`, one character per size: `'0'`..`'6'` mean `-3`..`+3`
//! (`'3'` is "the floor", `'4'` "one row more"). Outside 8..=135 the height is the
//! rounded unhinted one. Rust has no per-size literal that reads better, and a string
//! diffs, greps and reviews where an array of 512 integers does not.
//!
//! An italic shares its upright face's table where the interpreter's heights differ in
//! at most 8 of the 512 (size, zone) cells -- Calibri and Cambria none, Arial regular
//! one, Courier New none and eight. Arial bold italic (74 cells), Times New Roman italic
//! (67) and Times New Roman bold italic (202) have tables of their own.
use xenon_raster::backend::GlyphZones;
""")
for name, face, doc in TABLES:
    units, strings = table(face)
    w(f"\n/// {doc}.\n")
    w(f"pub static {name}: GlyphZones = GlyphZones {{\n")
    w(f"    units: [{units[0]}, {units[1]}, {units[2]}, {units[3]}],\n")
    w("    deltas: [\n")
    for z, st in enumerate(strings):
        w(f'        // {ZONES[z]}\n        "{st}",\n')
    w("    ],\n};\n")

w('''
/// The hinted zones of the typeface a run is authored in, or `None` when none were
/// measured (every other typeface, which keeps drawing exactly as before).
///
/// `typeface` is the run's resolved `a:latin` name, matched ignoring ASCII case and
/// surrounding space and **exactly** -- `Arial Narrow`, `Arial Black` and `Calibri Light`
/// are different faces with different zones, and `Cambria Math` is not Cambria.
#[must_use]
pub fn typeface_glyph_zones(typeface: &str, bold: bool, italic: bool) -> Option<&'static GlyphZones> {
    let t = typeface.trim_ascii();
    let is = |name: &str| t.eq_ignore_ascii_case(name);
    Some(if is("Calibri") {
        if bold { &CALIBRI_BOLD } else { &CALIBRI }
    } else if is("Calibri Light") {
        &CALIBRI_LIGHT
    } else if is("Arial") {
        match (bold, italic) {
            (false, _) => &ARIAL,
            (true, false) => &ARIAL_BOLD,
            (true, true) => &ARIAL_BOLD_ITALIC,
        }
    } else if is("Times New Roman") {
        match (bold, italic) {
            (false, false) => &TIMES_NEW_ROMAN,
            (true, false) => &TIMES_NEW_ROMAN_BOLD,
            (false, true) => &TIMES_NEW_ROMAN_ITALIC,
            (true, true) => &TIMES_NEW_ROMAN_BOLD_ITALIC,
        }
    } else if is("Courier New") {
        if bold { &COURIER_NEW_BOLD } else { &COURIER_NEW }
    } else if is("Cambria") {
        if bold { &CAMBRIA_BOLD } else { &CAMBRIA }
    } else {
        return None;
    })
}
''')
open(OUT, "w", encoding="utf-8", newline="\n").write("".join(out))
print("wrote", OUT, sum(len(x) for x in out), "bytes")
