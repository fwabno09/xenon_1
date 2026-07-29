//! Text shaping (SPEC-02's own `xenon-layout` crate reference: "shaping
//! integration (rustybuzz behind the `Shaper` seam)"; dep-intake-004,
//! `docs/decisions/dep-intake-004-fonts.md`).
//!
//! **Deliberately narrow first slice**, the same posture every other
//! "first slice" in this engine has taken (ellipse-only geometry,
//! rect-only `prstGeom` fallback, single-fill-category resolvers, …):
//! [`Shaper::shape`] shapes exactly **one run** of text against **one**
//! already-loaded font, left-to-right only. No bidi, no line-breaking, no
//! multi-run composition, no font fallback/substitution, no complex-script
//! positioning beyond whatever rustybuzz's own default shaper plan already
//! produces for the script it auto-detects from the text. Output stays in
//! the font's own design units (whatever `unitsPerEm` its own `head`
//! table declares) — mapping those into EMU is a separate, later
//! resolution step, not this seam's concern (the same "stay in the
//! source's own unit system until the one designated conversion site"
//! discipline [`crate::math::round_emu`] enforces for geometry).
//!
//! **Not wired into any render entry point yet.** This module is proven
//! at the library level only (see its own test module, using the
//! `fontations` project's shared dev-only test-font corpus), the same
//! "primitive exists, not yet reachable from the CLI" posture
//! `crate::presentation::slide_order` took before its own follow-up
//! wiring run. Wiring shaped output into actual pixels needs a real,
//! bundled production font first — a separate, still-open decision (see
//! the intake note's own "Consequences" section), not assumed here.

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
/// order, left-to-right for this slice.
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
    /// Shape one left-to-right run.
    fn shape(&self, font_bytes: &[u8], text: &str) -> Option<ShapedRun>;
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
        buffer.set_direction(rustybuzz::Direction::LeftToRight);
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
}
