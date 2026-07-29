//! Font parsing + glyph-outline lookup (App K B.1 "skrifa/read-fonts"
//! row; dep-intake-004, `docs/decisions/dep-intake-004-fonts.md`).
//!
//! **Deliberately narrow first slice**: [`glyph_outline_exists`] is the
//! whole surface this round adds — parse a font's bytes and confirm a
//! given glyph id resolves to a real outline (or doesn't). It does
//! **not** extract the outline's own bezier segments into anything a
//! [`crate::backend::RasterBackend`] could fill/stroke — that conversion
//! (skrifa's `OutlineGlyph::draw` callback interface -> this crate's own
//! path-building types) is a later ticket, the same "primitive exists,
//! not yet reachable from the render entry point" posture
//! `xenon_layout::shape`'s own module doc comment takes for shaping.
//! `blit_glyphs` (the `RasterBackend` method reserved for this since
//! intake 003) is still never called by any engine code path.

use skrifa::{FontRef, MetadataProvider};

/// Whether `font_bytes` parses as a real font and `glyph_id` resolves to
/// an outline within it. `None` if `font_bytes` itself doesn't parse at
/// all (malformed/adversarial input — never a panic, REL-REQ-5); `Some(
/// false)` is a legal, non-error answer for an out-of-range or
/// notdef-only glyph id, distinct from "the font itself is unreadable".
#[must_use]
pub fn glyph_outline_exists(font_bytes: &[u8], glyph_id: u16) -> Option<bool> {
    let font = FontRef::new(font_bytes).ok()?;
    let outlines = font.outline_glyphs();
    Some(outlines.get(skrifa::GlyphId::from(glyph_id)).is_some())
}

/// `(units_per_em, glyph_count)` read straight from the font's own
/// metadata — both plain integers (never the `Metrics` struct's other,
/// `f32`-typed fields: B.2 forbids float on any geometry-affecting path,
/// and this function exists only to prove real metadata parsing, not to
/// feed anything downstream yet). `None` on unparseable font bytes.
#[must_use]
pub fn font_summary(font_bytes: &[u8]) -> Option<(u16, u16)> {
    let font = FontRef::new(font_bytes).ok()?;
    let metrics = font.metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    Some((metrics.units_per_em, metrics.glyph_count))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn real_font_reports_a_plausible_units_per_em_and_nonzero_glyph_count() {
        let (units_per_em, glyph_count) =
            font_summary(font_test_data::AHEM).expect("Ahem is a real, well-formed font");
        // OpenType's own conventional range (App K's own worked examples
        // elsewhere in this project use 1000/2048 as the two common
        // values) -- not hardcoding Ahem's own exact number, just
        // bounding it to a sane range so this test survives a
        // font-test-data upgrade that regenerates Ahem slightly
        // differently.
        assert!(
            (16..=16384).contains(&units_per_em),
            "units_per_em out of any plausible OpenType range: {units_per_em}"
        );
        assert!(
            glyph_count > 0,
            "a real font must declare at least one glyph"
        );
    }

    #[test]
    fn glyph_zero_notdef_and_an_out_of_range_id_are_both_a_real_answer_not_unparseable() {
        // Glyph 0 (.notdef) always exists by OpenType convention --
        // "the font parses and glyph 0 resolves" is the minimal proof
        // this module's own outline-lookup path actually reads the
        // font's glyf/CFF table, not just its header.
        assert_eq!(
            glyph_outline_exists(font_test_data::AHEM, 0),
            Some(true),
            ".notdef (glyph 0) must resolve on a real, well-formed font"
        );
        let (_, glyph_count) = font_summary(font_test_data::AHEM).expect("parses");
        let out_of_range = glyph_count.saturating_add(1000);
        assert_eq!(
            glyph_outline_exists(font_test_data::AHEM, out_of_range),
            Some(false),
            "an id past the font's own glyph_count is a legal 'no outline' answer, \
             not a parse failure"
        );
    }

    #[test]
    fn truncated_font_bytes_never_panic_and_never_fabricate_real_looking_data() {
        // Same REL-REQ-5 posture as xenon_layout::shape's own identical
        // test, but skrifa's own truncation tolerance turned out to be
        // shaped differently from rustybuzz's -- probed empirically (not
        // guessed) with a small standalone sweep before writing this
        // assertion:
        //   len  0.. 8  bytes: too short even for the 12-byte sfnt
        //                      header -- FontRef::new itself fails, None.
        //   len 12..~11000    : the header + table directory parse (a
        //                      structurally valid, if useless, sfnt
        //                      container), but `head`/`maxp`'s own table
        //                      *content* is out of bounds -- `metrics()`
        //                      is infallible by design and reports
        //                      degenerate Some((0, 0)) rather than
        //                      erroring, since it has no Result to
        //                      propagate a per-table failure through.
        //   len ~11000..full  : every table Ahem's own metrics() call
        //                      needs is now in range -- real values.
        // The REL-REQ-5 obligation this test actually proves is "never
        // panics, never reports a plausible-looking nonzero answer for
        // bytes that aren't really there" -- not "always rejects
        // anything short of the full file", which would be a stronger
        // claim than skrifa's own infallible-metrics API design supports.
        assert_eq!(font_summary(&[]), None);
        assert_eq!(font_summary(&font_test_data::AHEM[..8]), None);
        assert_eq!(glyph_outline_exists(&font_test_data::AHEM[..8], 0), None);
        assert_eq!(
            font_summary(&font_test_data::AHEM[..1000]),
            Some((0, 0)),
            "header-only truncation must report the honest degenerate answer, not panic \
             and not silently report a plausible-but-fabricated nonzero value"
        );
    }

    #[test]
    fn a_second_independent_font_reports_different_metadata_than_ahem() {
        let ahem = font_summary(font_test_data::AHEM).expect("Ahem parses");
        let tinos = font_summary(font_test_data::TINOS_SUBSET).expect("Tinos parses");
        assert_ne!(
            ahem, tinos,
            "two structurally different real fonts must not report identical metadata \
             by coincidence -- if they do, something is reading only one font"
        );
    }
}
