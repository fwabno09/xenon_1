//! Text shaping (SPEC-02's own `xenon-layout` crate reference: "shaping
//! integration (rustybuzz behind the `Shaper` seam)"; dep-intake-004,
//! `docs/decisions/dep-intake-004-fonts.md`).
//!
//! **Deliberately narrow first slice**, the same posture every other
//! "first slice" in this engine has taken (ellipse-only geometry,
//! rect-only `prstGeom` fallback, single-fill-category resolvers, …):
//! [`Shaper::shape`] shapes exactly **one run** of text against **one**
//! already-loaded font, in exactly **one direction per run** — LTR
//! always, except that a *uniformly* strongly-RTL run (and only such a
//! run — see [`run_is_uniformly_rtl`], `font-intake-004`'s companion
//! fix) shapes RTL, so pure-Hebrew runs stop painting mirrored. No
//! per-level bidi sub-run splitting within one shape call, no
//! line-breaking, no multi-run composition, no font
//! fallback/substitution, no complex-script positioning beyond whatever
//! rustybuzz's own default shaper plan already produces for the script
//! it auto-detects from the text. `Shaper::shape`
//! itself leaves output in the font's own design units (whatever
//! `unitsPerEm` its own `head` table declares) — [`advance_to_emu`] /
//! [`ShapedGlyph::to_emu`] (SPEC-04 LR-A3 step 3, App K B.8) now provide
//! that mapping into EMU as a sibling function, still following the same
//! "stay in the source's own unit system until the one designated
//! conversion site" discipline [`crate::math::round_emu`] enforces for
//! geometry.
//!
//! **Not wired into any render entry point yet.** This module is proven
//! at the library level only (see its own test module, using the
//! `fontations` project's shared dev-only test-font corpus), the same
//! "primitive exists, not yet reachable from the CLI" posture
//! `crate::presentation::slide_order` took before its own follow-up
//! wiring run. Wiring shaped output into actual pixels needs a real,
//! bundled production font first — a separate, still-open decision (see
//! the intake note's own "Consequences" section), not assumed here. Even
//! with EMU-space advances now available, LR-A3's remaining steps
//! (itemization/BiDi, line breaking, justification, tab stops, vertical
//! stacking — steps 1-2 and 4-7) are unimplemented; this module covers
//! only step 3.
//!
//! One narrow carve-out of step 4's own "tab stops" gap:
//! [`shapeable_text`] strips a run's own literal Tab (U+0009) characters
//! before they ever reach [`RustybuzzShaper::shape`]. Real tab-STOP-aware
//! horizontal advancement (consuming `a:pPr`'s own tab-list properties to
//! actually place the next glyph at the next stop) is still that
//! unimplemented step 4, unchanged; this only stops a tab from shaping to
//! a paintable notdef box, the real, pixel-verified bug
//! `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's body placeholder
//! exposes (a paragraph whose sole run is three literal tab characters,
//! which Carlito's own cmap has no entry for, so it resolves to glyph 0 --
//! notdef, a real drawn box outline in this font -- where real
//! PowerPoint, which never draws a glyph for a whitespace/control
//! character, paints nothing at all).

use xenon_model::tree::FontFace;

/// One shaped glyph: font-design-unit position/advance data only, never
/// EMU (see this module's own doc comment). All fields are `i64` — B.2's
/// "no `f32`/`f64` on any geometry-affecting path" holds here too, even
/// though rustybuzz's own API returns `i32`: the widening happens once,
/// at this struct's own construction, never re-narrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyph {
    /// The font's own glyph index (not a Unicode codepoint — shaping's
    /// whole job is character-to-glyph mapping, which may be 1:1, 1:many,
    /// many:1, or many:many depending on script/font).
    pub glyph_id: u32,
    /// How far the pen advances horizontally after this glyph.
    pub x_advance: i64,
    /// How far the pen advances vertically after this glyph (0 for
    /// purely horizontal text, which is all this slice ever requests).
    pub y_advance: i64,
    /// Horizontal draw-position offset from the pen, before advancing —
    /// does not itself affect the advance.
    pub x_offset: i64,
    /// Vertical draw-position offset from the pen, before advancing.
    pub y_offset: i64,
}

/// One shaped run's output: every glyph in shaped (visual, not logical)
/// order — paint the glyphs sequentially left-to-right from the pen and
/// the text displays correctly, for LTR-shaped and (since
/// `font-intake-004`'s companion fix) uniformly-RTL-shaped runs alike;
/// see [`run_is_uniformly_rtl`] for exactly which runs shape RTL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedRun {
    /// The run's own glyphs, visual order.
    pub glyphs: Vec<ShapedGlyph>,
}

/// The seam `spec02.tex` names: shape `text` against `font_bytes`
/// (a whole, already-loaded OpenType/TrueType font binary — this trait
/// does no font *discovery*, matching or fallback of any kind, that is a
/// separate, later concern). `None` on any failure to shape at all
/// (unparseable/malformed font bytes) — never a panic on adversarial
/// input, the REL-REQ-5 posture every parser-adjacent intake in this
/// project takes. An empty `text` is not a failure — it shapes to an
/// empty (not `None`) glyph list.
pub trait Shaper {
    /// Shape one run into visual-order glyphs (one direction per run —
    /// see [`run_is_uniformly_rtl`] for how that direction is chosen).
    fn shape(&self, font_bytes: &[u8], text: &str) -> Option<ShapedRun>;
}

/// Should this one run's whole buffer be shaped right-to-left? `true`
/// exactly when the text contains at least one strongly-RTL character
/// (UAX #9 bidi class `R` or `AL`) and every other character is
/// direction-neutral in a way that cannot disagree: whitespace (`WS`),
/// paragraph/segment separators (`B`/`S` — a stray control reaching a
/// run shapes the same either way), boundary-neutral format characters
/// (`BN` — ZWJ/ZWNJ and friends), or a non-spacing mark (`NSM`, which
/// UAX #9 W1 attaches to whatever precedes it — Hebrew nikud, Arabic
/// harakat). **Anything else — a Latin letter, a digit (`EN`/`AN`), an
/// `ON` neutral like paired punctuation — keeps the run LTR**, this
/// module's long-standing existing behavior, deliberately: one buffer
/// gets exactly one direction, so a genuinely mixed-direction run needs
/// UAX #9 level itemization *before* shaping (each level run shaped
/// separately with its own direction — LR-A3 step 2, the still-open gap
/// this module's doc comment names; [`crate::bidi::itemize_by_bidi_level`]
/// computes the levels but nothing routes per-level sub-runs into this
/// shaper yet). Shaping a mixed run wholesale-RTL would *reverse its
/// embedded LTR/digit stretches* — strictly worse than the status quo —
/// so this predicate is all-or-nothing on purpose, the same posture
/// `xenon_core::fonts::coverage_fallback_face` takes for the same
/// reason.
///
/// **Why this exists at all** (the real, pixel-verified bug): this
/// shaper always forced `Direction::LeftToRight`, which paints an RTL
/// run's glyphs in logical order — mirrored text. Every RTL script was
/// invisible to that bug while it shaped to Carlito's `.notdef` boxes
/// (boxes are symmetric; a reversed row of boxes is the same row), and
/// became visible the moment `font-intake-004`'s Hebrew coverage
/// fallback painted real letterforms: `Test_Examples/pptx/
/// lo_oox_tdf125085_WordArtFontTheme.pptx` slide 1 rendered `מדינת` with
/// mem at the *left* (the real PowerPoint export puts it at the right,
/// with lamed's ascender leftmost on the second line — the check that
/// caught this). rustybuzz's own RTL shaping returns glyphs already
/// reversed into visual order (and applies RTL-specific features/
/// mirroring), so every existing sequential-paint call site stays
/// correct unchanged; total advance is unchanged too, so measurement,
/// wrapping, and right-alignment are unaffected.
#[must_use]
pub fn run_is_uniformly_rtl(text: &str) -> bool {
    use unicode_bidi::BidiClass;
    let mut saw_strong_rtl = false;
    for ch in text.chars() {
        match unicode_bidi::bidi_class(ch) {
            BidiClass::R | BidiClass::AL => saw_strong_rtl = true,
            BidiClass::WS | BidiClass::B | BidiClass::S | BidiClass::BN | BidiClass::NSM => {}
            _ => return false,
        }
    }
    saw_strong_rtl
}

/// The [`Shaper`] this engine actually has (dep-intake-004): a thin
/// wrapper over `rustybuzz::{Face, UnicodeBuffer, shape}`. Zero fields —
/// rustybuzz's own shaping call is already a pure function of
/// (font bytes, buffer contents, direction/script/language, feature
/// list); this type exists only to give that pure function a [`Shaper`]
/// trait-object-friendly home.
#[derive(Debug, Default, Clone, Copy)]
pub struct RustybuzzShaper;

impl Shaper for RustybuzzShaper {
    fn shape(&self, font_bytes: &[u8], text: &str) -> Option<ShapedRun> {
        let face = rustybuzz::Face::from_slice(font_bytes, 0)?;
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_direction(if run_is_uniformly_rtl(text) {
            rustybuzz::Direction::RightToLeft
        } else {
            rustybuzz::Direction::LeftToRight
        });
        let output = rustybuzz::shape(&face, &[], buffer);
        let glyphs = output
            .glyph_infos()
            .iter()
            .zip(output.glyph_positions().iter())
            .map(|(info, pos)| ShapedGlyph {
                glyph_id: info.glyph_id,
                x_advance: i64::from(pos.x_advance),
                y_advance: i64::from(pos.y_advance),
                x_offset: i64::from(pos.x_offset),
                y_offset: i64::from(pos.y_offset),
            })
            .collect();
        Some(ShapedRun { glyphs })
    }
}

/// The text a caller should actually hand to [`Shaper::shape`] -- `text`
/// itself, unless it contains a literal Tab (U+0009), in which case every
/// Tab is dropped (never replaced with a space or anything else) before
/// shaping. rustybuzz shapes whatever codepoints it is given against the
/// font's own cmap; a font with no cmap entry for U+0009 (Carlito, the
/// bundled default, is one -- verified directly against its own cmap
/// table) resolves it to glyph 0, `.notdef`, and a real font's `.notdef`
/// is routinely a real, paintable outline (a box, in Carlito's case), not
/// an empty one. Real PowerPoint never draws a glyph for a whitespace/
/// control character at all, so a raw, unfiltered Tab reaching the shaper
/// produces a visible "tofu box" no real render ever shows -- the exact,
/// pixel-verified bug `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's
/// body placeholder exposes: its third paragraph's sole run is three
/// literal Tab characters (`<a:t>\t\t\t</a:t>`), painting three empty
/// boxes side by side where real PowerPoint paints nothing.
///
/// **Deliberately narrower than real tab-stop handling**: this never
/// advances the pen to the next tab stop (`a:pPr`'s own tab-list
/// properties, LR-A3 step 4, still unimplemented anywhere in this crate --
/// this module's own doc comment) -- it only ensures a Tab never becomes a
/// paintable mark, by removing it before it can become one at all. A
/// caller after real tab-stop-aware horizontal placement still needs that
/// separate, larger feature; this is the minimal, honestly-scoped fix for
/// the narrower "never paint a visible box for a control character" bug.
/// Deliberately scoped to Tab alone, not every C0 control character --
/// Tab is the one this engine has real fixture evidence for; guessing at
/// the rest is not this function's job.
///
/// Returns a borrowed [`Cow`] unchanged for the overwhelmingly common
/// no-Tab case (no allocation), an owned, Tab-stripped copy only when
/// `text` actually contains one.
#[must_use]
pub fn shapeable_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\t') {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(text.chars().filter(|&c| c != '\t').collect())
}

/// `a:latin`/`a:ea`/`a:cs`'s own mined `typeface` string (SPEC-01 §16's
/// [`FontFace`]) is a *name*, e.g. `"Calibri"` — never the font bytes
/// this seam needs. This function exists purely to document that gap
/// explicitly rather than leave it implicit: resolving a typeface name to
/// actual bytes is exactly the still-open "which font family to bundle,
/// and how" decision the intake note's own "Consequences" section names,
/// not something this module can do on its own. Always `None` today.
#[must_use]
pub fn resolve_font_bytes_stub(_typeface: &FontFace) -> Option<&'static [u8]> {
    None
}

/// One shaped glyph's advance/offset data converted from font-design
/// units into integer EMU (SPEC-04 LR-A3 step 3 / App K B.8's formula) —
/// the bridge between [`ShapedGlyph`]'s font-unit space and the
/// EMU-everywhere discipline the rest of this engine holds to
/// (ARCH-REQ-18; [`crate::math::round_emu`] the one rounding site).
/// Still glyph-level unit conversion only: no cluster mapping, no line
/// breaking, no positioning within a paragraph box (LR-A3 steps 4-7 —
/// separate, larger tickets), and **not wired into any render entry
/// point yet** — the same "primitive exists, not yet reachable" posture
/// this module's own doc comment already applies to [`RustybuzzShaper`]
/// itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyphEmu {
    /// Carried through unchanged from the source [`ShapedGlyph`].
    pub glyph_id: u32,
    pub x_advance: i64,
    pub y_advance: i64,
    pub x_offset: i64,
    pub y_offset: i64,
}

/// LR-A3 step 3's own formula: `advance_EMU = round_emu(advance_units *
/// sz_centipt * 127 / upem)` — the spec's own "exact integer factor 127
/// = 12700/100" folded straight into the numerator so `round_emu` stays
/// the single rounding site (no separate `/100` step to round on its
/// own). Despite the spec naming this specifically for *advances*, the
/// formula is dimensionless unit conversion (font design units, at a
/// given point size, into EMU) — this function is applied identically to
/// [`ShapedGlyph`]'s offset fields too via [`ShapedGlyph::to_emu`], which
/// live in the same font-unit space.
///
/// `sz_centipt` is hundredths of a point (`a:rPr@sz="4400"` -> `4400`,
/// i.e. 44pt — SPEC-01 §16's own `RunProps::sz_centipt` field, same
/// name). `upem` is the font's own `unitsPerEm` (from its `head` table,
/// e.g. `rustybuzz::Face::units_per_em`, or
/// `xenon_raster::glyph::font_summary`). `upem == 0` is not a valid font
/// (OpenType requires 16..=16384) but is handled without panicking
/// regardless (returns 0), the standing "never panic on adversarial/
/// degenerate input" posture (REL-REQ-5) — `round_emu` itself would
/// otherwise divide by zero.
///
/// **App K B.15's own worked example contains an arithmetic error,
/// independently hand- and script-verified (recorded here and in
/// `docs/PROGRESS.md`, flag (l), rather than silently transcribed — same
/// posture as this crate's own `round_emu`'s documented B.46 deviation):**
/// the appendix states the advance for glyph "Q" is 1187 units at
/// `sz="4400"`, `upem=2048`, giving `round_emu(1187 * 4400 * 127 / 2048)
/// = round_emu(663,258,100 / 2048) = round_emu(323,856.49...) = 323,856
/// EMU`. The stated *inputs* actually multiply to `1187 * 4400 * 127 =
/// 663,295,600`, not the appendix's own stated `663,258,100` (verified
/// two independent ways: manual long multiplication and a standalone
/// `perl -e` recomputation), and `663,295,600 / 2048 = 323,874.8046875`,
/// which rounds half-away-from-zero to **323,875**, not 323,856. This
/// function's own test below pins the arithmetically-correct 323,875
/// value, not the appendix's stated one; App K's own B.8 recipe section
/// repeats the same wrong "323856-EMU" figure elsewhere and would need
/// the identical correction.
#[must_use]
pub fn advance_to_emu(advance_units: i64, sz_centipt: i64, upem: u16) -> i64 {
    if upem == 0 {
        return 0;
    }
    crate::math::round_emu(
        i128::from(advance_units) * i128::from(sz_centipt) * 127,
        i128::from(upem),
    )
}

impl ShapedGlyph {
    /// Convert this glyph's font-unit advance/offset fields to EMU via
    /// [`advance_to_emu`], at the given run size and font `upem`.
    #[must_use]
    pub fn to_emu(&self, sz_centipt: i64, upem: u16) -> ShapedGlyphEmu {
        ShapedGlyphEmu {
            glyph_id: self.glyph_id,
            x_advance: advance_to_emu(self.x_advance, sz_centipt, upem),
            y_advance: advance_to_emu(self.y_advance, sz_centipt, upem),
            x_offset: advance_to_emu(self.x_offset, sz_centipt, upem),
            y_offset: advance_to_emu(self.y_offset, sz_centipt, upem),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn shapes_a_plain_ascii_run_into_a_nonempty_glyph_list_with_positive_advance() {
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "Hello")
            .expect("Ahem is a real, well-formed font");
        assert_eq!(
            run.glyphs.len(),
            5,
            "one glyph per ASCII letter, no ligatures in Ahem"
        );
        let total_advance: i64 = run.glyphs.iter().map(|g| g.x_advance).sum();
        assert!(
            total_advance > 0,
            "five real glyphs must advance the pen forward, got {total_advance}"
        );
        // Ahem's own defining property (the reason typography test suites
        // use it): every glyph is exactly one em wide. unitsPerEm varies
        // by font -- read it back from the same face rather than
        // hardcoding a magic number, so this assertion stays true even if
        // font-test-data ever changes Ahem's own units-per-em.
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("parses");
        let units_per_em = i64::from(face.units_per_em());
        for glyph in &run.glyphs {
            assert_eq!(
                glyph.x_advance, units_per_em,
                "Ahem's own defining property: every glyph advances exactly one em"
            );
        }
    }

    #[test]
    fn shapes_an_empty_string_to_an_empty_not_none_glyph_list() {
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "")
            .expect("a valid font shapes an empty run without error");
        assert!(run.glyphs.is_empty());
    }

    #[test]
    fn truncated_font_bytes_return_none_not_a_panic() {
        let shaper = RustybuzzShaper;
        // REL-REQ-5 / SPEC-14: adversarial input must never panic. This
        // is the deterministic-seeded-mutation-soak posture the intake
        // note's own "Fuzz targets" section names as the interim
        // discharge pending a real libFuzzer target.
        //
        // Empirically probed first (not guessed): Ahem's own bytes are
        // highly redundant (near-identical square glyph outlines), so
        // `Face::from_slice` on a half-length truncation still succeeds
        // -- every required table happens to fit in the first half. A
        // quarter-length truncation genuinely fails, confirmed by direct
        // probe before this assertion was written.
        let quarter = &font_test_data::AHEM[..font_test_data::AHEM.len() / 4];
        assert!(shaper.shape(quarter, "Hello").is_none());
        assert!(shaper.shape(&font_test_data::AHEM[..16], "Hello").is_none());
        assert!(shaper.shape(&[], "Hello").is_none());
    }

    #[test]
    fn a_second_independent_font_shapes_differently_than_ahem() {
        // Not just "Ahem happens to work" -- a second, structurally
        // different real font (Tinos, an Arial-metric-compatible open
        // font, also from the fontations project's own test corpus)
        // proves this seam is genuinely reading each font's own tables,
        // not returning some Ahem-specific hardcoded shape.
        let shaper = RustybuzzShaper;
        let ahem_run = shaper
            .shape(font_test_data::AHEM, "A")
            .expect("Ahem parses");
        let tinos_run = shaper
            .shape(font_test_data::TINOS_SUBSET, "A")
            .expect("Tinos parses");
        assert_eq!(ahem_run.glyphs.len(), 1);
        assert_eq!(tinos_run.glyphs.len(), 1);
        assert_ne!(
            ahem_run.glyphs[0].x_advance, tinos_run.glyphs[0].x_advance,
            "two structurally different real fonts must not shape 'A' to the same advance \
             width by coincidence -- if they do, something is reading only one font"
        );
    }

    #[test]
    fn advance_to_emu_matches_the_arithmetically_correct_b15_worked_example() {
        // App K B.15's own worked example ("Q" glyph, upem=2048,
        // sz="4400" i.e. 44pt) states round_emu(1187*4400*127/2048) =
        // 323,856 EMU, but 1187*4400*127 = 663,295,600, not the
        // appendix's own stated 663,258,100 -- see advance_to_emu's own
        // doc comment for the full two-independent-method
        // recomputation. This test pins the arithmetically correct
        // value, 323,875, not the appendix's stated 323,856.
        assert_eq!(advance_to_emu(1187, 4400, 2048), 323_875);
    }

    #[test]
    fn advance_to_emu_upem_zero_returns_zero_not_a_panic() {
        // REL-REQ-5: a degenerate/adversarial upem must never reach
        // round_emu's own division-by-zero panic path.
        assert_eq!(advance_to_emu(1000, 1800, 0), 0);
        assert_eq!(advance_to_emu(0, 0, 0), 0);
    }

    #[test]
    fn advance_to_emu_is_symmetric_under_negation_of_the_advance() {
        assert_eq!(
            advance_to_emu(-1187, 4400, 2048),
            -advance_to_emu(1187, 4400, 2048)
        );
    }

    #[test]
    fn advance_to_emu_real_shaped_ahem_glyph_matches_a_from_scratch_algebraic_check() {
        // Ahem's defining property (already proven by this module's own
        // shaping tests above): every glyph's x_advance equals the
        // font's own units_per_em exactly. That makes advance_to_emu's
        // formula simplify algebraically: round_emu(upem * sz_centipt *
        // 127, upem) is an *exact* division (upem cancels) = sz_centipt
        // * 127, with zero remainder -- true for any real upem value,
        // not just this one. This gives a from-scratch, independent way
        // to check the real end-to-end shaping -> EMU path without
        // re-deriving the same round_emu call the function itself makes.
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "A")
            .expect("Ahem parses");
        assert_eq!(run.glyphs.len(), 1);
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("parses");
        let upem = u16::try_from(face.units_per_em()).expect("a real font's upem fits u16");
        assert_eq!(
            run.glyphs[0].x_advance,
            i64::from(upem),
            "Ahem's own defining property"
        );
        let sz_centipt = 1800i64; // 18pt
        let converted = run.glyphs[0].to_emu(sz_centipt, upem);
        assert_eq!(
            converted.x_advance,
            sz_centipt * 127,
            "advance_units == upem makes round_emu's own division exact (upem cancels), \
             independent of round_emu's rounding behavior entirely"
        );
        assert_eq!(converted.glyph_id, run.glyphs[0].glyph_id);
    }

    #[test]
    fn advance_to_emu_real_shaped_multi_glyph_ahem_run_all_convert_to_the_same_positive_emu() {
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "AAA")
            .expect("Ahem parses");
        assert_eq!(run.glyphs.len(), 3);
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("parses");
        let upem = u16::try_from(face.units_per_em()).expect("a real font's upem fits u16");
        let sz_centipt = 1800i64;
        let emus: Vec<i64> = run
            .glyphs
            .iter()
            .map(|g| g.to_emu(sz_centipt, upem).x_advance)
            .collect();
        assert!(emus[0] > 0);
        assert!(
            emus.iter().all(|&e| e == emus[0]),
            "Ahem: every glyph is exactly one em wide, so every converted EMU advance \
             must be identical too: {emus:?}"
        );
    }

    #[test]
    fn shapeable_text_returns_the_input_borrowed_unchanged_when_it_has_no_tab() {
        let text = "Removing financing obstacles";
        match shapeable_text(text) {
            std::borrow::Cow::Borrowed(s) => assert_eq!(s, text),
            std::borrow::Cow::Owned(_) => {
                panic!("a tab-free string must not allocate an owned copy")
            }
        }
    }

    #[test]
    fn shapeable_text_strips_every_tab_and_preserves_every_other_character_in_order() {
        // The exact real fixture case: Test_Examples/pptx/poi_45541_Footer.pptx
        // slide1's body placeholder third paragraph, `<a:t>\t\t\t</a:t>`.
        assert_eq!(shapeable_text("\t\t\t").as_ref(), "");
        assert_eq!(shapeable_text("a\tb\tc").as_ref(), "abc");
        assert_eq!(
            shapeable_text("\tleading and trailing\t").as_ref(),
            "leading and trailing"
        );
        // A literal space is not a Tab -- it must survive untouched.
        assert_eq!(shapeable_text("a b\tc d").as_ref(), "a bc d");
    }

    #[test]
    fn shapeable_text_owned_case_still_allocates_only_when_a_tab_is_actually_present() {
        match shapeable_text("has\ta tab") {
            std::borrow::Cow::Owned(s) => assert_eq!(s, "hasa tab"),
            std::borrow::Cow::Borrowed(_) => {
                panic!("a tab-containing string must return an owned, filtered copy")
            }
        }
    }

    // -- run_is_uniformly_rtl (font-intake-004's companion direction fix) --

    #[test]
    fn uniformly_rtl_is_true_for_pure_hebrew_and_pure_arabic_with_interior_whitespace() {
        // The motivating fixture's own strings
        // (lo_oox_tdf125085_WordArtFontTheme.pptx slide 1).
        assert!(run_is_uniformly_rtl("מדינת"));
        assert!(run_is_uniformly_rtl("ישראל"));
        assert!(run_is_uniformly_rtl("מדינת ישראל"));
        assert!(run_is_uniformly_rtl("سلام عليكم"));
        // Nikud (NSM) and an RLM (class R itself) do not break uniformity.
        assert!(run_is_uniformly_rtl("שָׁלוֹם\u{200F}"));
    }

    #[test]
    fn uniformly_rtl_is_false_for_anything_mixed_or_directionless() {
        // One buffer, one direction: any embedded LTR/digit/ON-neutral
        // content keeps the run on the long-standing LTR path -- shaping
        // it wholesale-RTL would reverse those stretches (see the
        // predicate's own doc comment).
        assert!(!run_is_uniformly_rtl("abc"));
        assert!(!run_is_uniformly_rtl("abc מדינת"));
        assert!(!run_is_uniformly_rtl("מדינת 123"));
        assert!(!run_is_uniformly_rtl("(מדינת)"));
        // No strong RTL character at all: empty, whitespace-only.
        assert!(!run_is_uniformly_rtl(""));
        assert!(!run_is_uniformly_rtl("   "));
    }
}
