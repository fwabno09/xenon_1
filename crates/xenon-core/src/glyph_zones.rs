//! The **hinted vertical zones** of the typefaces PowerPoint draws, as measured data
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
//! **Decoration strokes.** Each table also carries its real face's underline and strikethrough strokes
//! (`GlyphZones::decoration`: `post.underlinePosition` and `underlineThickness`, OS/2 `yStrikeoutPosition` and
//! `yStrikeoutSize`, in `1/2048` em), because PowerPoint draws both as whole pixel rows from the authored face's own
//! numbers and the bundled substitutes' differ (Liberation Sans' underline is 0.033 em below the baseline against Arial's
//! 0.106; Carlito's is 0.095 em thick against Calibri's 0.065). Read from the same real faces by the same
//! measure-once-and-record rule; an italic has its upright face's strokes in all five families.
//!
//! An italic shares its upright face's table where the interpreter's heights differ in
//! at most 8 of the 512 (size, zone) cells -- Calibri and Cambria none, Arial regular
//! one, Courier New none and eight. Arial bold italic (74 cells), Times New Roman italic
//! (67) and Times New Roman bold italic (202) have tables of their own.
use xenon_raster::backend::GlyphZones;

/// Calibri regular and italic.
pub static CALIBRI: GlyphZones = GlyphZones {
    units: [1300, 956, 1393, 364],
    decoration: [232, 134, 512, 134],
    deltas: [
        // cap height `H`
        "34344343343343443433433434334334334343343343333433433434334334334343343343333433433433334334333333343343333433433333334334333333",
        // x-height `x`
        "43434343343434343434333343434343434333343434343433333343434343433333343434343333333343434343333333343434333333333343434333333333",
        // ascender `l`
        "33433443443443443343343343343343343344344334334334334334334334334433433433433433433433433433343343343343343343343343333333334334",
        // descender `p`
        "44443344433344433344433444333334333334333333333344444434444434444444444344444344444344443344443344433344433344433344333344333344",
    ],
    synthetic_bold: false,
};

/// Calibri bold and bold italic.
pub static CALIBRI_BOLD: GlyphZones = GlyphZones {
    units: [1300, 966, 1392, 363],
    decoration: [232, 134, 512, 186],
    deltas: [
        // cap height `H`
        "34344343343343443433433434334334334343343343333433433434334334334343343343333433433433334334333333343343333433433333334334333333",
        // x-height `x`
        "43434343333434343434343433334343434343434333343434343434333333334343434343333333343434343333333333434343433333333333343433333333",
        // ascender `l`
        "33433443443443443443343343343343343344344344334334334334334334334434433433433433433433433433443343343343343343343343343333334334",
        // descender `p`
        "44443344433344433344433444333334333334444444444444444444444434444434444334444334444334443334443334443334433334433334433334333444",
    ],
    synthetic_bold: false,
};

/// Calibri Light and Light Italic.
pub static CALIBRI_LIGHT: GlyphZones = GlyphZones {
    units: [1300, 951, 1394, 365],
    decoration: [261, 104, 512, 134],
    deltas: [
        // cap height `H`
        "34344343343343443433433434334334334343343343333433433434334334334343343343333433433433334334333333343343333433433333334334333333",
        // x-height `x`
        "43434344343434343434334343434343434434343434333333434343433333343434343333333343434333333334343433333333334343333333333434333333",
        // ascender `l`
        "33433443443443443343343343343343343344344334434434434434434434433443443443443443443443444344344344344344344444444434434434434434",
        // descender `p`
        "44443344433344433344433444333334333333333333333333333323333323344344444344444344443344443344433344433344433344333344333344333343",
    ],
    synthetic_bold: false,
};

/// Arial regular and italic.
pub static ARIAL: GlyphZones = GlyphZones {
    units: [1466, 1062, 1466, 407],
    decoration: [217, 150, 530, 102],
    deltas: [
        // cap height `H`
        "44344434434443443444344344434434443443444344344434434443444444344444434444443444444344434434443443444344344434434443443444344344",
        // x-height `x`
        "44344444444444454444434344434444444443445444444434443444444444344544444543444344444344544444444454444434344434444444443445444444",
        // ascender `l`
        "44344434434443443444344344434434443443444344344434434443444444344444434444443444444344434434443443444344344434434443443444344344",
        // descender `p`
        "44433444334443344433444334443344433444334443344433444334443344433444334443344433344333443334433344333443334433344333443334433344",
    ],
    synthetic_bold: false,
};

/// Arial bold.
pub static ARIAL_BOLD: GlyphZones = GlyphZones {
    units: [1466, 1062, 1466, 404],
    decoration: [217, 215, 530, 102],
    deltas: [
        // cap height `H`
        "44344434434443443444344344434434443443444344344434434443444444344444434444443444444344434434443443444344344434434443443444344344",
        // x-height `x`
        "44344444444544444544444344545444444443445444444434443444444444344544444543444344444344544444444454444434344434444444443445444444",
        // ascender `l`
        "44344434434443443444344344434434443443444344344434434443444444344444434444443444444344434434443443444344344434434443443444344344",
        // descender `p`
        "44433444334443344433444334443344433444334443344433444334443344433444434444344443344433444334443344433444334443344433444334443344",
    ],
    synthetic_bold: false,
};

/// Arial bold italic.
pub static ARIAL_BOLD_ITALIC: GlyphZones = GlyphZones {
    units: [1466, 1062, 1466, 405],
    decoration: [217, 215, 530, 102],
    deltas: [
        // cap height `H`
        "44344434434443443444344344434434443443444344344434434443444444344444434444443444444344434434443443444344344434434443443444344344",
        // x-height `x`
        "44344444444544444544444344545444444443445444444434443444444444344544444543444344444344544444444454444434344434444444443445444444",
        // ascender `l`
        "44344434434443443444344344434434443443444344344434434443444444344444434444443444444344434434443443444344344434434443443444344344",
        // descender `p`
        "44433444334443344433444334443344433444334443334434455444554445544455444554445544455544555445554455544555445554455544555445554566",
    ],
    synthetic_bold: false,
};

/// Times New Roman regular.
pub static TIMES_NEW_ROMAN: GlyphZones = GlyphZones {
    units: [1356, 916, 1422, 438],
    decoration: [223, 100, 530, 102],
    deltas: [
        // cap height `H`
        "45445444434334434434434434444444444445434334334334434434434434444454443343344344344344444444444444454343343343344344344344444444",
        // x-height `x`
        "44444444343444544443444434443454444444444444344434544444434544443444444443444345444434444444434444454444444443444344444444444444",
        // ascender `l`
        "44444344344344444434434434444443443444444344344344444434434434444443443443444344344344444434434434444443443443444344344344444434",
        // descender `p`
        "44334443344333443344433443334433444334433344334443344333443344433443334433444334433344334443344333443344433443334433444334433344",
    ],
    synthetic_bold: false,
};

/// Times New Roman bold.
pub static TIMES_NEW_ROMAN_BOLD: GlyphZones = GlyphZones {
    units: [1356, 935, 1356, 438],
    decoration: [223, 195, 530, 102],
    deltas: [
        // cap height `H`
        "45445444434334434434434434444444444445434334334334434434434434444454443343344344344344444444444444454343343343344344344344444444",
        // x-height `x`
        "44434444343434444443434333443444343433233232223223343434333433433343333333343334333323433333323333343333332332333233323333333323",
        // ascender `l`
        "45445444434334434434434434444444444445434334334334434434434434444454443343344344344344444444444444454343343343344344344344444444",
        // descender `p`
        "44334443344333443344433443334433444334433344334443344333443344433443334433444334433344334443344333443344433443334433444334433344",
    ],
    synthetic_bold: false,
};

/// Times New Roman italic.
pub static TIMES_NEW_ROMAN_ITALIC: GlyphZones = GlyphZones {
    units: [1356, 905, 1422, 438],
    decoration: [223, 100, 530, 102],
    deltas: [
        // cap height `H`
        "35445444434334434434434434444444444445434345444334434434434434444454443343344344344344444444444444454343343343344344344344444444",
        // x-height `x`
        "45444444344444434334443434344343434445454445545444544545444434544443444444444434444344444434443443444343443433343344434333443434",
        // ascender `l`
        "44444344344344444434434434444443443444444344344344444434434434444443443443444344344344444434434434444443443443444344344344444434",
        // descender `p`
        "44334443344333443344433443334433444334433344334443344333443344433443334433444334433344334443344333443344433443334433444334433344",
    ],
    synthetic_bold: false,
};

/// Times New Roman bold italic.
pub static TIMES_NEW_ROMAN_BOLD_ITALIC: GlyphZones = GlyphZones {
    units: [1356, 927, 1387, 438],
    decoration: [223, 195, 530, 102],
    deltas: [
        // cap height `H`
        "45445444434334434434434434444444444445434345444334434434434434444454443343344344344344444444444444454343343343344344344344444444",
        // x-height `x`
        "44444444343434544443434334443444343444444343344435554545545554544455454544454455545444544545444544555454544444454445444454545555",
        // ascender `l`
        "44444443433333433433444544454454454455444355454344444444434434444444433333334334334334433433433433443332332343444444444344444444",
        // descender `p`
        "44334443344333443344433443334433444334433344334443344333443344433443334433444334433344334443344333443344433443334433444334433344",
    ],
    synthetic_bold: false,
};

/// Courier New regular and italic.
pub static COURIER_NEW: GlyphZones = GlyphZones {
    units: [1170, 866, 1255, 386],
    decoration: [477, 84, 530, 102],
    deltas: [
        // cap height `H`
        "44445443343444434444444444454343434434344444444454444434334344443444444444544334343443434444444445444343443434444344444444454433",
        // x-height `x`
        "34344443444444444444444344443444544444444444444443444434345444444444444444434445443454434444444444444344454434544344443444444444",
        // ascender `l`
        "44344443443444434444344443443444434444344344443444434444344344443444434434444344443444434434444344443443444434444344443443444434",
        // descender `p`
        "44433344333444334443334433344433444333443334443344433444333443334443344433344333444334443334433344433444333443334443344433444333",
    ],
    synthetic_bold: false,
};

/// Courier New bold and bold italic.
pub static COURIER_NEW_BOLD: GlyphZones = GlyphZones {
    units: [1213, 908, 1297, 428],
    decoration: [477, 205, 530, 102],
    deltas: [
        // cap height `H`
        "44444433334343343434334343343332323323233233333333333222222223222232222323322122121221212212222122222111121111211112111121221101",
        // x-height `x`
        "44344433344443434344444434334343433334333333233332323223233323233232322223222223222232212222222212222121222212221112211121111212",
        // ascender `l`
        "34344343343343433433334333333333333333233233332332323323223223232232222222322222222222212212222122121121221211212112111111121111",
        // descender `p`
        "44333343333433333333323333233332333322332223322233222332222222222222222222122221222112221112211122111221111111111111111111111100",
    ],
    synthetic_bold: false,
};

/// Cambria regular and italic.
pub static CAMBRIA: GlyphZones = GlyphZones {
    units: [1365, 956, 1431, 430],
    decoration: [125, 116, 510, 102],
    deltas: [
        // cap height `H`
        "35434444334434434434434434444444444444444444444444444444434434434434434434434434434434434434434434434434434434434434434434434434",
        // x-height `x`
        "44434343344434343434343444444454444344444444444444443443434343434343343434343434343343434343434343343434343434343343434343434343",
        // ascender `l`
        "44444343344344434434434433443443443343344344334334434433433443443343344344344334434434433433444444444444444434444444443444444444",
        // descender `p`
        "44334443344433443334433444334443344333443344433444334433344333443344433443334433344334443344433443334433444334443344333443344433",
    ],
    synthetic_bold: false,
};

/// Cambria bold and bold italic.
pub static CAMBRIA_BOLD: GlyphZones = GlyphZones {
    units: [1365, 992, 1432, 430],
    decoration: [105, 156, 510, 102],
    deltas: [
        // cap height `H`
        "35434444334434434434434434444444444444444444444444444444434434434434434434434434434434434434434434434434434434434434434434434434",
        // x-height `x`
        "44434343334343434343434344444444454445444444444444444444334343434343434343434343434343434434343434343434343434343434343433434343",
        // ascender `l`
        "44444343344344434434434433443443443343344344334334434433433443444444444444434444444443443444444344344344434434434433443443443443",
        // descender `p`
        "44334443344433443334433444334443344333443344433444334433344333443344433443334433344334443344433443334433444334443344333443344433",
    ],
    synthetic_bold: false,
};

/// Lucida Sans Unicode (its only weight: its bold and italic runs are PowerPoint's own synthesis and keep these heights).
pub static LUCIDA_SANS_UNICODE: GlyphZones = GlyphZones {
    units: [1480, 1086, 1579, 395],
    decoration: [205, 102, 579, 102],
    deltas: [
        // cap height `H`
        "44344334433433443344344334433433443344344334433433443344344334433433443344344334433433443344344334433443443344344334433443443344",
        // x-height `x`
        "34343444434343434343444444343434343434444443434343434344444434343434343444434343434343444444343434343434444443434343434344444434",
        // ascender `l`
        "34433344334433444334433443344433443344333443344334433344334433444334433443344433443344333443344334443344334433444334433443334433",
        // descender `p`
        "44433444333443334433344433444334443334433344333444334443344433444333443334433344433444334443334433344333444334443344433444333443",
    ],
    synthetic_bold: true,
};

/// The hinted zones of the typeface a run is authored in, or `None` when none were
/// measured (every other typeface, which keeps drawing exactly as before).
///
/// `typeface` is the run's resolved `a:latin` name, matched ignoring ASCII case and
/// surrounding space and **exactly** -- `Arial Narrow`, `Arial Black` and `Calibri Light`
/// are different faces with different zones, and `Cambria Math` is not Cambria.
#[must_use]
pub fn typeface_glyph_zones(
    typeface: &str,
    bold: bool,
    italic: bool,
) -> Option<&'static GlyphZones> {
    let t = typeface.trim_ascii();
    let is = |name: &str| t.eq_ignore_ascii_case(name);
    Some(if is("Calibri") {
        if bold {
            &CALIBRI_BOLD
        } else {
            &CALIBRI
        }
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
        if bold {
            &COURIER_NEW_BOLD
        } else {
            &COURIER_NEW
        }
    } else if is("Cambria") {
        if bold {
            &CAMBRIA_BOLD
        } else {
            &CAMBRIA
        }
    } else if is("Lucida Sans Unicode") {
        &LUCIDA_SANS_UNICODE
    } else {
        return None;
    })
}

/// The per-glyph horizontal outline fit of a run: the table fitted to the AUTHORED face its `zones` name, and only when the glyphs are drawn
/// from the bundled face that table was fitted on (`font_bytes`; a run whose text the substitute cannot set is drawn from another face, whose
/// glyph ids mean something else). Calibri, Times New Roman, Courier New and Arial, regular and bold, on Carlito, Tinos, Cousine and Liberation
/// Sans, and the italics of all four (an italic run draws from the italic file, whose glyph ids are not the regular's: the same zones, a row of
/// its own, except where the italic has zones of its own); Cambria's tables measured neutral (+0.03) and are not wired. `None` for every other run.
///
/// **Why it rides with the zones.** The zones are chosen from the authored typeface and the weight and say which face PowerPoint draws; the
/// run's own typeface name is not at hand where every run is built, and a face with zones is exactly a face this engine has measured.
#[must_use]
pub fn outline_fit_for_zones(
    zones: Option<&'static GlyphZones>,
    font_bytes: &[u8],
) -> Option<&'static xenon_raster::backend::OutlineFit> {
    use crate::fonts::{
        is_bundled_face, CARLITO_BOLD, CARLITO_BOLD_ITALIC, CARLITO_ITALIC, CARLITO_REGULAR,
        COUSINE_BOLD, COUSINE_BOLD_ITALIC, COUSINE_ITALIC, COUSINE_REGULAR, LIBERATION_SANS_BOLD,
        LIBERATION_SANS_BOLD_ITALIC, LIBERATION_SANS_ITALIC, LIBERATION_SANS_REGULAR, TINOS_BOLD,
        TINOS_BOLD_ITALIC, TINOS_ITALIC, TINOS_REGULAR,
    };
    use crate::outline_fit as fit;
    let zones = zones?;
    // (authored face's zones, the table fitted for it, the bundled face it was fitted on)
    let faces: [(
        &GlyphZones,
        &'static xenon_raster::backend::OutlineFit,
        &[u8],
    ); 17] = [
        (&CALIBRI, &fit::CALIBRI, CARLITO_REGULAR),
        (&CALIBRI_BOLD, &fit::CALIBRI_BOLD, CARLITO_BOLD),
        (&TIMES_NEW_ROMAN, &fit::TIMES_NEW_ROMAN, TINOS_REGULAR),
        (
            &TIMES_NEW_ROMAN_BOLD,
            &fit::TIMES_NEW_ROMAN_BOLD,
            TINOS_BOLD,
        ),
        (&COURIER_NEW, &fit::COURIER_NEW, COUSINE_REGULAR),
        (&COURIER_NEW_BOLD, &fit::COURIER_NEW_BOLD, COUSINE_BOLD),
        (&ARIAL, &fit::ARIAL, LIBERATION_SANS_REGULAR),
        (&ARIAL_BOLD, &fit::ARIAL_BOLD, LIBERATION_SANS_BOLD),
        (&CALIBRI, &fit::CALIBRI_ITALIC, CARLITO_ITALIC),
        (
            &CALIBRI_BOLD,
            &fit::CALIBRI_BOLD_ITALIC,
            CARLITO_BOLD_ITALIC,
        ),
        (
            &TIMES_NEW_ROMAN_ITALIC,
            &fit::TIMES_NEW_ROMAN_ITALIC,
            TINOS_ITALIC,
        ),
        (
            &TIMES_NEW_ROMAN_BOLD_ITALIC,
            &fit::TIMES_NEW_ROMAN_BOLD_ITALIC,
            TINOS_BOLD_ITALIC,
        ),
        (&COURIER_NEW, &fit::COURIER_NEW_ITALIC, COUSINE_ITALIC),
        (
            &COURIER_NEW_BOLD,
            &fit::COURIER_NEW_BOLD_ITALIC,
            COUSINE_BOLD_ITALIC,
        ),
        (&ARIAL, &fit::ARIAL_ITALIC, LIBERATION_SANS_ITALIC),
        (
            &ARIAL_BOLD_ITALIC,
            &fit::ARIAL_BOLD_ITALIC,
            LIBERATION_SANS_BOLD_ITALIC,
        ),
        // Lucida's stand-in is DejaVu Sans set at Lucida's advances: its bytes are its own, not DEJAVU_SANS_REGULAR's
        (
            &LUCIDA_SANS_UNICODE,
            &fit::LUCIDA_SANS_UNICODE,
            crate::fonts::lucida_metric_dejavu(),
        ),
    ];
    // a run's zones name the authored face and weight; its bytes say which bundled file its glyph ids belong to (an italic run has the zones of
    // its upright weight and another file)
    faces
        .iter()
        .find(|&&(z, _, face)| std::ptr::eq(zones, z) && is_bundled_face(font_bytes, &[face]))
        .map(|&(_, table, _)| table)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::fonts::CARLITO_REGULAR;

    const ALL: [(&str, &GlyphZones); 15] = [
        ("CALIBRI", &CALIBRI),
        ("CALIBRI_BOLD", &CALIBRI_BOLD),
        ("CALIBRI_LIGHT", &CALIBRI_LIGHT),
        ("ARIAL", &ARIAL),
        ("ARIAL_BOLD", &ARIAL_BOLD),
        ("ARIAL_BOLD_ITALIC", &ARIAL_BOLD_ITALIC),
        ("TIMES_NEW_ROMAN", &TIMES_NEW_ROMAN),
        ("TIMES_NEW_ROMAN_BOLD", &TIMES_NEW_ROMAN_BOLD),
        ("TIMES_NEW_ROMAN_ITALIC", &TIMES_NEW_ROMAN_ITALIC),
        ("TIMES_NEW_ROMAN_BOLD_ITALIC", &TIMES_NEW_ROMAN_BOLD_ITALIC),
        ("COURIER_NEW", &COURIER_NEW),
        ("COURIER_NEW_BOLD", &COURIER_NEW_BOLD),
        ("CAMBRIA", &CAMBRIA),
        ("CAMBRIA_BOLD", &CAMBRIA_BOLD),
        ("LUCIDA_SANS_UNICODE", &LUCIDA_SANS_UNICODE),
    ];

    /// A run gets an outline fit only on the bundled file it was fitted on: the fit is keyed by glyph id of THAT file, so a run whose text the
    /// substitute cannot set (drawn from DejaVu, say), a bold run on the regular table's zones, an italic (it draws from the italic file) and
    /// every face without a table are left alone.
    #[test]
    fn a_runs_outline_fit_needs_the_bundled_file_it_was_fitted_on() {
        use crate::fonts::{
            CALADEA_REGULAR, CARLITO_BOLD, CARLITO_BOLD_ITALIC, CARLITO_ITALIC, CARLITO_REGULAR,
            COUSINE_BOLD, COUSINE_BOLD_ITALIC, COUSINE_ITALIC, COUSINE_REGULAR,
            DEJAVU_SANS_REGULAR, LIBERATION_SANS_BOLD, LIBERATION_SANS_BOLD_ITALIC,
            LIBERATION_SANS_ITALIC, LIBERATION_SANS_REGULAR, TINOS_BOLD, TINOS_BOLD_ITALIC,
            TINOS_ITALIC, TINOS_REGULAR,
        };
        use crate::outline_fit as fit;
        use xenon_raster::backend::OutlineFit;
        type Row = (
            &'static str,
            &'static GlyphZones,
            &'static [u8],
            &'static OutlineFit,
        );
        let fitted: [Row; 17] = [
            ("Calibri", &CALIBRI, CARLITO_REGULAR, &fit::CALIBRI),
            (
                "Calibri bold",
                &CALIBRI_BOLD,
                CARLITO_BOLD,
                &fit::CALIBRI_BOLD,
            ),
            (
                "Times",
                &TIMES_NEW_ROMAN,
                TINOS_REGULAR,
                &fit::TIMES_NEW_ROMAN,
            ),
            (
                "Times bold",
                &TIMES_NEW_ROMAN_BOLD,
                TINOS_BOLD,
                &fit::TIMES_NEW_ROMAN_BOLD,
            ),
            ("Courier", &COURIER_NEW, COUSINE_REGULAR, &fit::COURIER_NEW),
            (
                "Courier bold",
                &COURIER_NEW_BOLD,
                COUSINE_BOLD,
                &fit::COURIER_NEW_BOLD,
            ),
            ("Arial", &ARIAL, LIBERATION_SANS_REGULAR, &fit::ARIAL),
            (
                "Arial bold",
                &ARIAL_BOLD,
                LIBERATION_SANS_BOLD,
                &fit::ARIAL_BOLD,
            ),
            (
                "Calibri italic",
                &CALIBRI,
                CARLITO_ITALIC,
                &fit::CALIBRI_ITALIC,
            ),
            (
                "Calibri bold italic",
                &CALIBRI_BOLD,
                CARLITO_BOLD_ITALIC,
                &fit::CALIBRI_BOLD_ITALIC,
            ),
            (
                "Times italic",
                &TIMES_NEW_ROMAN_ITALIC,
                TINOS_ITALIC,
                &fit::TIMES_NEW_ROMAN_ITALIC,
            ),
            (
                "Times bold italic",
                &TIMES_NEW_ROMAN_BOLD_ITALIC,
                TINOS_BOLD_ITALIC,
                &fit::TIMES_NEW_ROMAN_BOLD_ITALIC,
            ),
            (
                "Courier italic",
                &COURIER_NEW,
                COUSINE_ITALIC,
                &fit::COURIER_NEW_ITALIC,
            ),
            (
                "Courier bold italic",
                &COURIER_NEW_BOLD,
                COUSINE_BOLD_ITALIC,
                &fit::COURIER_NEW_BOLD_ITALIC,
            ),
            (
                "Arial italic",
                &ARIAL,
                LIBERATION_SANS_ITALIC,
                &fit::ARIAL_ITALIC,
            ),
            (
                "Arial bold italic",
                &ARIAL_BOLD_ITALIC,
                LIBERATION_SANS_BOLD_ITALIC,
                &fit::ARIAL_BOLD_ITALIC,
            ),
            (
                "Lucida",
                &LUCIDA_SANS_UNICODE,
                crate::fonts::lucida_metric_dejavu(),
                &fit::LUCIDA_SANS_UNICODE,
            ),
        ];
        for (name, zones, file, table) in fitted {
            let got = outline_fit_for_zones(Some(zones), file).expect(name);
            assert!(std::ptr::eq(got, table), "{name}: its own table");
            assert!(
                outline_fit_for_zones(Some(zones), DEJAVU_SANS_REGULAR).is_none(),
                "{name}: glyphs drawn from another face"
            );
        }
        assert!(
            outline_fit_for_zones(Some(&CALIBRI), CARLITO_BOLD).is_none(),
            "wrong weight"
        );
        assert!(
            outline_fit_for_zones(Some(&TIMES_NEW_ROMAN_BOLD), TINOS_REGULAR).is_none(),
            "wrong weight"
        );
        assert!(
            outline_fit_for_zones(Some(&TIMES_NEW_ROMAN), TINOS_ITALIC).is_none(),
            "the upright zones with the italic file is no run of any face"
        );
        assert!(
            outline_fit_for_zones(Some(&CALIBRI), CARLITO_BOLD_ITALIC).is_none(),
            "the regular zones with the bold italic file is no run of any face"
        );
        assert!(
            outline_fit_for_zones(Some(&ARIAL_BOLD), LIBERATION_SANS_REGULAR).is_none(),
            "wrong weight"
        );
        assert!(
            outline_fit_for_zones(Some(&CAMBRIA), CALADEA_REGULAR).is_none(),
            "Cambria's fit measured worse on the corpus (+0.45): not wired"
        );
        assert!(
            outline_fit_for_zones(Some(&CALIBRI_LIGHT), CARLITO_REGULAR).is_none(),
            "Light is another face"
        );
        assert!(outline_fit_for_zones(None, CARLITO_REGULAR).is_none());
    }

    /// The warp says what it was measured to say: Calibri's `f` stands 13 to 35 font units RIGHT of Carlito's, so the Carlito glyph moves right
    /// on average across the width of its ink (a hook or a crossbar may give some of it back), and Carlito's `@` is narrower (1429 against 1656
    /// units wide) and reaches Calibri's left edge 204 units further out, so its left edge moves left and its right edge right. Also the table is
    /// keyed by THIS file's glyph ids: a re-numbered file would move the wrong glyphs and fail here first.
    #[test]
    fn the_calibri_warp_moves_f_right_and_widens_the_at_sign() {
        use xenon_layout::shape::{RustybuzzShaper, Shaper};
        let gid = |text: &str| {
            u16::try_from(RustybuzzShaper.shape(CARLITO_REGULAR, text).unwrap().glyphs[0].glyph_id)
                .unwrap()
        };
        let unit = 1.0 / 2048.0;
        let f = crate::outline_fit::CALIBRI
            .get(gid("f"))
            .expect("f is warped");
        let samples: Vec<f32> = (0..12).map(|k| 0.05 + 0.02 * k as f32).collect();
        let mean_shift = samples.iter().map(|&x| f.map(x) - x).sum::<f32>() / samples.len() as f32;
        assert!(
            mean_shift > 3.0 * unit,
            "f moves right across its ink: {} units",
            mean_shift / unit
        );
        let at = crate::outline_fit::CALIBRI
            .get(gid("@"))
            .expect("@ is warped");
        assert!(
            at.map(0.13) - 0.13 < -20.0 * unit,
            "@'s left edge moves left"
        );
        assert!(
            at.map(0.77) - 0.77 > 10.0 * unit,
            "@'s right edge moves right"
        );
    }

    /// Every row of every generated table is a warp that can be drawn: the five parallel arrays have one entry per glyph, the glyph ids ascend
    /// (the lookup is a binary search), and along each axis the nodes strictly ascend and no segment's slope, `1 + shift step / node step`,
    /// reaches zero or turns the glyph inside out.
    #[test]
    fn every_outline_fit_row_is_a_monotone_warp() {
        use crate::outline_fit as fit;
        let tables = [
            ("CALIBRI", &fit::CALIBRI),
            ("CALIBRI_BOLD", &fit::CALIBRI_BOLD),
            ("TIMES_NEW_ROMAN", &fit::TIMES_NEW_ROMAN),
            ("TIMES_NEW_ROMAN_BOLD", &fit::TIMES_NEW_ROMAN_BOLD),
            ("COURIER_NEW", &fit::COURIER_NEW),
            ("COURIER_NEW_BOLD", &fit::COURIER_NEW_BOLD),
            ("ARIAL", &fit::ARIAL),
            ("ARIAL_BOLD", &fit::ARIAL_BOLD),
            ("CALIBRI_ITALIC", &fit::CALIBRI_ITALIC),
            ("CALIBRI_BOLD_ITALIC", &fit::CALIBRI_BOLD_ITALIC),
            ("TIMES_NEW_ROMAN_ITALIC", &fit::TIMES_NEW_ROMAN_ITALIC),
            (
                "TIMES_NEW_ROMAN_BOLD_ITALIC",
                &fit::TIMES_NEW_ROMAN_BOLD_ITALIC,
            ),
            ("COURIER_NEW_ITALIC", &fit::COURIER_NEW_ITALIC),
            ("COURIER_NEW_BOLD_ITALIC", &fit::COURIER_NEW_BOLD_ITALIC),
            ("ARIAL_ITALIC", &fit::ARIAL_ITALIC),
            ("ARIAL_BOLD_ITALIC", &fit::ARIAL_BOLD_ITALIC),
            ("LUCIDA_SANS_UNICODE", &fit::LUCIDA_SANS_UNICODE),
        ];
        for (name, t) in tables {
            let n = t.gids.len();
            assert!(n > 100, "{name}: a table of {n} glyphs");
            assert_eq!(
                [
                    t.nodes.len(),
                    t.shifts.len(),
                    t.y_nodes.len(),
                    t.y_shifts.len()
                ],
                [n; 4],
                "{name}: one row per glyph in each array"
            );
            assert!(
                t.gids.windows(2).all(|w| w[0] < w[1]),
                "{name}: gids ascend"
            );
            for (axis, nodes, shifts) in [("x", t.nodes, t.shifts), ("y", t.y_nodes, t.y_shifts)] {
                for (g, (ns, ss)) in t.gids.iter().zip(nodes.iter().zip(shifts)) {
                    for k in 1..ns.len() {
                        let step = f32::from(ns[k] - ns[k - 1]);
                        assert!(step > 0.0, "{name} glyph {g} {axis}: nodes ascend");
                        let slope = 1.0 + f32::from(ss[k] - ss[k - 1]) / step;
                        assert!(
                            slope > 0.1,
                            "{name} glyph {g} {axis} segment {k}: slope {slope}"
                        );
                    }
                }
            }
        }
    }

    /// Highest and lowest point of an outline made of straight edges (the `H`
    /// has no curves, so its control points ARE its ink), device y, down positive.
    fn vertical_extent(path: &xenon_raster::backend::GlyphPath) -> (f32, f32) {
        use xenon_raster::backend::GlyphPathCommand as C;
        let mut ys = Vec::new();
        for command in &path.commands {
            match *command {
                C::MoveTo(_, y) | C::LineTo(_, y) => ys.push(y),
                C::QuadTo(_, cy, _, y) => ys.extend([cy, y]),
                C::CurveTo(_, c0y, _, c1y, _, y) => ys.extend([c0y, c1y, y]),
                C::Close => {}
            }
        }
        let top = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let bottom = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        (top, bottom)
    }

    /// The one size where PowerPoint's export and the interpreter are both
    /// pinned: `gslides_002_text_heavy_4sl` slide 1's 18 pt Calibri line is 24 px
    /// to the em, and the export draws its `L` exactly 15 rows with a crisp top
    /// and bottom, its lower-case stems 11 rows and its ascenders 16.
    #[test]
    fn calibri_at_24_px_is_the_heights_powerpoints_export_draws() {
        assert_eq!(CALIBRI.height_px(0, 24), 15.0, "capital");
        assert_eq!(CALIBRI.height_px(1, 24), 11.0, "x-height");
        assert_eq!(CALIBRI.height_px(2, 24), 16.0, "ascender");
        assert_eq!(CALIBRI.height_px(3, 24), 4.0, "descender");
    }

    /// Lucida Sans Unicode, read through the same interpreter: at 24 px to the em its capital is 17 rows (unhinted 17.3), its x-height 13 (12.7),
    /// its ascender 19 (18.5) and its descender 5 (4.6) -- where DejaVu Sans, which stands in for it, is 0.7290 / 0.5469 / 0.7598 / 0.2080 em.
    #[test]
    fn lucida_at_24_px_is_the_heights_the_interpreter_reaches() {
        assert_eq!(LUCIDA_SANS_UNICODE.height_px(0, 24), 17.0, "capital");
        assert_eq!(LUCIDA_SANS_UNICODE.height_px(1, 24), 13.0, "x-height");
        assert_eq!(LUCIDA_SANS_UNICODE.height_px(2, 24), 19.0, "ascender");
        assert_eq!(LUCIDA_SANS_UNICODE.height_px(3, 24), 5.0, "descender");
        assert_eq!(LUCIDA_SANS_UNICODE.decoration, [205, 102, 579, 102], "post and OS/2 strokes of l_10646.ttf");
    }

    /// The faces that have no bold file of their own are the ones PowerPoint smears (`GlyphZones::synthetic_bold`), and only those: the flag
    /// agrees with `fonts::authored_face_has_no_bold` for every typeface this table answers, both weights.
    #[test]
    fn only_a_face_with_no_bold_of_its_own_is_flagged_synthetic_bold() {
        for name in [
            "Calibri",
            "Calibri Light",
            "Arial",
            "Times New Roman",
            "Courier New",
            "Cambria",
            "Lucida Sans Unicode",
        ] {
            for bold in [false, true] {
                let zones = typeface_glyph_zones(name, bold, false).expect(name);
                assert_eq!(
                    zones.synthetic_bold,
                    crate::fonts::authored_face_has_no_bold(name),
                    "{name} bold={bold}"
                );
            }
        }
    }

    /// Plain rounding of the unhinted heights is NOT the answer: at 15 px
    /// Calibri's capital is `9.52` unhinted, which rounds to 10, and PowerPoint
    /// (and the interpreter) draw 9; at 53 px it is `33.64` and they draw 33.
    #[test]
    fn calibri_capitals_are_hinted_where_plain_rounding_would_differ() {
        assert_eq!(CALIBRI.height_px(0, 15), 9.0);
        assert_eq!(CALIBRI.height_px(0, 53), 33.0);
        assert_eq!(CALIBRI.height_px(0, 64), 40.0);
    }

    #[test]
    fn every_table_has_one_delta_byte_per_covered_size_and_only_valid_ones() {
        for (name, zones) in ALL {
            for (zone, deltas) in zones.deltas.iter().enumerate() {
                assert_eq!(
                    deltas.len(),
                    GlyphZones::PPEMS as usize,
                    "{name} zone {zone}: one byte per size"
                );
                assert!(
                    deltas.bytes().all(|b| (b'0'..=b'6').contains(&b)),
                    "{name} zone {zone}: bytes are '0'..='6' (-3..=+3 rows)"
                );
            }
        }
    }

    /// A hinted height never shrinks as the em grows -- the tables are
    /// measurements, and a single mis-keyed byte would show up here.
    #[test]
    fn hinted_heights_never_shrink_as_the_size_grows() {
        for (name, zones) in ALL {
            for zone in 0..4 {
                for ppem in GlyphZones::FIRST_PPEM..GlyphZones::FIRST_PPEM + GlyphZones::PPEMS - 1 {
                    let (a, b) = (zones.height_px(zone, ppem), zones.height_px(zone, ppem + 1));
                    assert!(
                        b >= a,
                        "{name} zone {zone}: {a} rows at {ppem} px, {b} at {}",
                        ppem + 1
                    );
                    assert!(
                        b - a <= 2.0,
                        "{name} zone {zone}: a jump of {} rows at {ppem} px",
                        b - a
                    );
                }
            }
        }
    }

    /// Zones are ordered: descender depth below the baseline, then x-height,
    /// capital and ascender above it -- except that Arial's ascender IS its
    /// capital, so the last two may be equal but never inverted.
    #[test]
    fn a_tables_heights_are_ordered_at_every_covered_size() {
        for (name, zones) in ALL {
            for ppem in GlyphZones::FIRST_PPEM..GlyphZones::FIRST_PPEM + GlyphZones::PPEMS {
                let (cap, xh, asc) = (
                    zones.height_px(0, ppem),
                    zones.height_px(1, ppem),
                    zones.height_px(2, ppem),
                );
                assert!(
                    xh < cap,
                    "{name} at {ppem} px: x-height {xh} under capital {cap}"
                );
                assert!(
                    asc >= cap - 1.0,
                    "{name} at {ppem} px: ascender {asc} far under capital {cap}"
                );
            }
        }
    }

    #[test]
    fn the_typeface_table_matches_name_weight_and_slant() {
        let same = |a: &'static GlyphZones, b: &'static GlyphZones| std::ptr::eq(a, b);
        assert!(same(
            typeface_glyph_zones("Calibri", false, false).unwrap(),
            &CALIBRI
        ));
        assert!(
            same(
                typeface_glyph_zones("calibri", false, true).unwrap(),
                &CALIBRI
            ),
            "italic shares upright"
        );
        assert!(same(
            typeface_glyph_zones("  Calibri ", true, false).unwrap(),
            &CALIBRI_BOLD
        ));
        assert!(same(
            typeface_glyph_zones("Calibri", true, true).unwrap(),
            &CALIBRI_BOLD
        ));
        assert!(same(
            typeface_glyph_zones("Calibri Light", false, false).unwrap(),
            &CALIBRI_LIGHT
        ));
        assert!(same(
            typeface_glyph_zones("ARIAL", true, true).unwrap(),
            &ARIAL_BOLD_ITALIC
        ));
        assert!(same(
            typeface_glyph_zones("Arial", false, true).unwrap(),
            &ARIAL
        ));
        assert!(same(
            typeface_glyph_zones("Times New Roman", false, true).unwrap(),
            &TIMES_NEW_ROMAN_ITALIC
        ));
        assert!(same(
            typeface_glyph_zones("Courier New", true, true).unwrap(),
            &COURIER_NEW_BOLD
        ));
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            assert!(
                same(
                    typeface_glyph_zones("Lucida Sans Unicode", bold, italic).unwrap(),
                    &LUCIDA_SANS_UNICODE
                ),
                "Lucida has one weight: bold={bold} italic={italic}"
            );
        }
        assert!(same(
            typeface_glyph_zones("Cambria", true, false).unwrap(),
            &CAMBRIA_BOLD
        ));
    }

    /// Each table's decoration strokes are its real face's own: `post.underlinePosition` (as a distance below the baseline),
    /// `post.underlineThickness`, OS/2 `yStrikeoutPosition` and `yStrikeoutSize`, in 1/2048 em. An italic has its upright face's
    /// numbers in every one of these families; Calibri Light has its own, and so do Cambria's bold and Calibri's bold strike.
    #[test]
    fn every_table_carries_its_real_faces_underline_and_strike_strokes() {
        assert_eq!(CALIBRI.decoration, [232, 134, 512, 134]);
        assert_eq!(CALIBRI_BOLD.decoration, [232, 134, 512, 186]);
        assert_eq!(CALIBRI_LIGHT.decoration, [261, 104, 512, 134]);
        assert_eq!(ARIAL.decoration, [217, 150, 530, 102]);
        assert_eq!(ARIAL_BOLD.decoration, [217, 215, 530, 102]);
        assert_eq!(ARIAL_BOLD_ITALIC.decoration, [217, 215, 530, 102]);
        assert_eq!(TIMES_NEW_ROMAN.decoration, [223, 100, 530, 102]);
        assert_eq!(TIMES_NEW_ROMAN_BOLD.decoration, [223, 195, 530, 102]);
        assert_eq!(TIMES_NEW_ROMAN_ITALIC.decoration, [223, 100, 530, 102]);
        assert_eq!(TIMES_NEW_ROMAN_BOLD_ITALIC.decoration, [223, 195, 530, 102]);
        assert_eq!(COURIER_NEW.decoration, [477, 84, 530, 102]);
        assert_eq!(COURIER_NEW_BOLD.decoration, [477, 205, 530, 102]);
        assert_eq!(CAMBRIA.decoration, [125, 116, 510, 102]);
        assert_eq!(CAMBRIA_BOLD.decoration, [105, 156, 510, 102]);
    }

    /// Different faces with similar names are different faces with different
    /// zones: none of these may borrow a neighbour's.
    #[test]
    fn the_typeface_table_is_exact_not_a_prefix_match() {
        for name in [
            "Arial Narrow",
            "Arial Black",
            "Arial Unicode MS",
            "Cambria Math",
            "Calibri Display",
            "Times",
            "Courier",
            "Courier New CE",
            "Verdana",
            "Tahoma",
            "Lucida Sans",
            "Lucida Grande",
            "",
        ] {
            assert!(
                typeface_glyph_zones(name, false, false).is_none(),
                "{name:?}"
            );
        }
    }

    /// The substitute really lands on the authored heights: Carlito's capital
    /// is 15.40 rows at 24 px (0.6417 em) against Calibri's hinted 15, and the
    /// fit draws it 15 -- not 15.4 and not 15.5.
    #[test]
    fn carlito_under_calibris_zones_draws_a_capital_exactly_15_rows_tall_at_24_px() {
        let fit = xenon_raster::glyph::vertical_fit(CARLITO_REGULAR, 24.0, &CALIBRI)
            .expect("Carlito's zones are strictly ascending and 24 px is covered");
        let gid =
            xenon_raster::glyph::glyph_id_for_char(CARLITO_REGULAR, 'H').expect("Carlito has H");
        let path = xenon_raster::glyph::glyph_path_at_fit(
            CARLITO_REGULAR,
            gid,
            24.0,
            0.0,
            0.0,
            false,
            1.0,
            Some(&fit),
        )
        .expect("outline");
        let (top, bottom) = vertical_extent(&path);
        assert!(
            (bottom - 0.0).abs() < 1e-3,
            "the capital stands on the baseline: {bottom}"
        );
        // skrifa hands outlines back on a 1/64 px grid, so a landmark that maps
        // to 15.0 exactly comes out within a hundredth of it.
        assert!(
            (top - -15.0).abs() < 0.02,
            "and is 15 rows tall, not 15.4: {top}"
        );
        // The unfitted outline is the soft 15.4 this replaces.
        let plain =
            xenon_raster::glyph::glyph_path_at(CARLITO_REGULAR, gid, 24.0, 0.0, 0.0, false, 1.0)
                .expect("outline");
        let (plain_top, _) = vertical_extent(&plain);
        assert!(
            (plain_top - -15.4).abs() < 0.05,
            "Carlito alone: {plain_top}"
        );
    }
}
