//! PowerPoint does not set the font's standard ligatures, so neither does this
//! engine.
//!
//! Carlito (the bundled, Calibri-compatible face) ships `liga` substitutions
//! for `ti`, `tt`, `ff`, `fi`, `fl`, `ffi`, `ffl`, `Th` and others, and
//! `rustybuzz` applies them by default. PowerPoint's own export of the same text
//! draws the two letters separately -- `Test_Examples/pptx/poi_customGeo.pptx`
//! slide 5 spells "education" with a plain `t` and `i` in the export and with
//! the joined `ti` glyph in this engine's render -- and the ligature glyph is
//! 14 to 15 font units narrower than the two letters it replaces, so every
//! line holding one is a fraction of a pixel short of PowerPoint's. That is
//! enough to keep `the state board of education shall adopt` on one line here
//! when PowerPoint wraps it, a miss of 7.8 blur on that slide alone.
//!
//! Every ligature in these faces is a *standard* one (`liga`/`clig`); the
//! shaper turns those two features off and leaves everything else
//! (`kern`, `ccmp`, `locl`, `rlig`, ...) as it was.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_core::fonts::{CARLITO_BOLD, CARLITO_REGULAR};
use xenon_layout::shape::{RustybuzzShaper, Shaper};

/// Words whose letter pairs Carlito ligates: `ti`, `fi`, `ff`, `ffi`, `fl`,
/// `ffl`, `tt`, `Th`.
const LIGATING_WORDS: [&str; 8] = [
    "education",
    "office",
    "affluent",
    "afflict",
    "fifty",
    "flat",
    "bottle",
    "Thanks",
];

#[test]
fn carlito_letters_stay_separate_glyphs() {
    for font in [CARLITO_REGULAR, CARLITO_BOLD] {
        for word in LIGATING_WORDS {
            let run = RustybuzzShaper.shape(font, word).expect("Carlito shapes");
            assert_eq!(
                run.glyphs.len(),
                word.chars().count(),
                "{word:?}: one glyph per letter, no ligature substituted"
            );
        }
    }
}

#[test]
fn a_ligating_pair_is_as_wide_as_its_two_letters_set_one_after_the_other() {
    // Kerning is the one thing PowerPoint does apply between letters, so the
    // comparison is against the same word shaped letter by letter with each
    // pair's kerning left out of the sum: the advance of a letter that is
    // followed by a ligating partner is its own plain advance plus any kern.
    let whole = RustybuzzShaper
        .shape(CARLITO_REGULAR, "ti")
        .expect("shapes")
        .glyphs;
    let t = RustybuzzShaper
        .shape(CARLITO_REGULAR, "t")
        .expect("shapes")
        .glyphs;
    let i = RustybuzzShaper
        .shape(CARLITO_REGULAR, "i")
        .expect("shapes")
        .glyphs;
    assert_eq!(whole.len(), 2);
    assert_eq!(
        whole[1].x_advance, i[0].x_advance,
        "the second letter keeps its own advance"
    );
    // `t` followed by `i` may carry a small pair kern; it must never carry the
    // 14-unit shortfall of the ligature glyph.
    let kern = whole[0].x_advance - t[0].x_advance;
    assert!(
        kern.abs() < 14,
        "the pair's kern is {kern} font units; a ligature's shortfall would be 14"
    );
}
