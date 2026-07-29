//! Font parsing + glyph-outline lookup (App K B.1 "skrifa/read-fonts"
//! row; dep-intake-004, `docs/decisions/dep-intake-004-fonts.md`).
//!
//! [`glyph_outline_exists`]/[`font_summary`] are the original narrow
//! slice: parse a font's bytes and confirm a given glyph id resolves to
//! a real outline, or read plain integer metadata. [`glyph_path_at`]
//! extends this with the actual outline-to-path conversion (skrifa's
//! `OutlineGlyph::draw` callback interface -> [`crate::backend::
//! GlyphPath`]), so a resolved glyph can now reach
//! [`crate::backend::RasterBackend::fill_glyph_path`]. It stays
//! deliberately backend-agnostic: this module has no `tiny_skia`
//! dependency and never will -- the `GlyphPath` -> `tiny_skia::Path`
//! conversion belongs to `backend.rs`'s own `glyph_sk_path` helper,
//! same layering split `RectPath`/`QuadPath` already use.

use crate::backend::{GlyphPath, GlyphPathCommand};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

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

/// [`OutlinePen`] impl collecting into [`GlyphPathCommand`]s instead of
/// building a `tiny_skia::Path` directly -- the same callback shape the
/// standalone proof-of-concept's `SkPen` used, ported here so the
/// y-flip (font outline coordinates are +y-up; raster/device space is
/// +y-down) and the pen-position origin translation both happen once,
/// in the one place that owns real font-unit knowledge, rather than at
/// every call site.
struct PathPen {
    commands: Vec<GlyphPathCommand>,
    origin_x: f32,
    origin_y: f32,
}

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::MoveTo(
            self.origin_x + x,
            self.origin_y - y,
        ));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::LineTo(
            self.origin_x + x,
            self.origin_y - y,
        ));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::QuadTo(
            self.origin_x + cx0,
            self.origin_y - cy0,
            self.origin_x + x,
            self.origin_y - y,
        ));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::CurveTo(
            self.origin_x + cx0,
            self.origin_y - cy0,
            self.origin_x + cx1,
            self.origin_y - cy1,
            self.origin_x + x,
            self.origin_y - y,
        ));
    }

    fn close(&mut self) {
        self.commands.push(GlyphPathCommand::Close);
    }
}

/// Extract `glyph_id`'s own outline from `font_bytes`, scaled to
/// `ppem` (pixels-per-em -- `Size::new(ppem)` asks skrifa to return
/// already-pixel-scaled coordinates, the same posture the proof-of-
/// concept relied on; callers do *not* re-scale by `ppem / units_per_em`
/// themselves for this call's own output, only for shaping's separate
/// advance/offset values) and translated so `(0, 0)` in font space
/// lands at device-px `(origin_x, origin_y)` -- the caller's own pen
/// position/baseline.
///
/// `None` only for genuinely unparseable font bytes (mirrors
/// [`glyph_outline_exists`]'s own `None` posture, REL-REQ-5: never
/// panic, never fabricate). A glyph id that is out of range or that
/// legitimately has no outline (e.g. the space character) is **not**
/// an error -- it is `Some(GlyphPath::default())`, an empty command
/// list a backend can fill as a no-op, the same "legal, non-error
/// answer" split `glyph_outline_exists`'s own doc comment already
/// draws between "unreadable font" and "nothing to paint".
#[must_use]
pub fn glyph_path_at(
    font_bytes: &[u8],
    glyph_id: u16,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
) -> Option<GlyphPath> {
    let font = FontRef::new(font_bytes).ok()?;
    let outlines = font.outline_glyphs();
    let Some(outline) = outlines.get(GlyphId::from(glyph_id)) else {
        return Some(GlyphPath::default());
    };
    let mut pen = PathPen {
        commands: Vec::new(),
        origin_x,
        origin_y,
    };
    outline
        .draw(
            DrawSettings::unhinted(Size::new(ppem), LocationRef::default()),
            &mut pen,
        )
        .ok()?;
    Some(GlyphPath {
        commands: pen.commands,
    })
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

    #[test]
    fn glyph_path_at_returns_none_for_unparseable_font_bytes() {
        assert_eq!(glyph_path_at(&[], 0, 16.0, 0.0, 0.0), None);
        assert_eq!(
            glyph_path_at(&font_test_data::AHEM[..8], 0, 16.0, 0.0, 0.0),
            None
        );
    }

    #[test]
    fn glyph_path_at_returns_an_empty_path_for_an_out_of_range_glyph_id_not_an_error() {
        let (_, glyph_count) = font_summary(font_test_data::AHEM).expect("Ahem parses");
        let out_of_range = glyph_count.saturating_add(1000);
        let path = glyph_path_at(font_test_data::AHEM, out_of_range, 16.0, 0.0, 0.0)
            .expect("an out-of-range id is a legal empty answer, not None");
        assert!(
            path.commands.is_empty(),
            "no outline exists for this id -- an empty command list, not fabricated geometry"
        );
    }

    #[test]
    fn glyph_path_at_extracts_a_real_nonempty_contour_for_notdef() {
        let path = glyph_path_at(font_test_data::AHEM, 0, 16.0, 0.0, 0.0)
            .expect("Ahem parses and glyph 0 has a real outline");
        assert!(
            !path.commands.is_empty(),
            ".notdef must produce real path commands"
        );
        assert!(
            matches!(path.commands.first(), Some(GlyphPathCommand::MoveTo(_, _))),
            "every outline contour must open with MoveTo, got {:?}",
            path.commands.first()
        );
        assert!(
            matches!(path.commands.last(), Some(GlyphPathCommand::Close)),
            "every outline contour must end with Close, got {:?}",
            path.commands.last()
        );
    }

    #[test]
    fn glyph_path_at_translates_every_coordinate_by_the_given_origin_without_changing_shape() {
        let dx = 100.0_f32;
        let dy = 50.0_f32;
        let at_zero = glyph_path_at(font_test_data::AHEM, 0, 16.0, 0.0, 0.0).expect("Ahem parses");
        let at_offset = glyph_path_at(font_test_data::AHEM, 0, 16.0, dx, dy).expect("Ahem parses");
        assert_eq!(
            at_zero.commands.len(),
            at_offset.commands.len(),
            "the origin must only translate coordinates, never add/drop commands"
        );

        fn close(a: f32, b: f32) -> bool {
            (a - b).abs() < 0.001
        }

        for (a, b) in at_zero.commands.iter().zip(at_offset.commands.iter()) {
            match (a, b) {
                (GlyphPathCommand::MoveTo(x0, y0), GlyphPathCommand::MoveTo(x1, y1))
                | (GlyphPathCommand::LineTo(x0, y0), GlyphPathCommand::LineTo(x1, y1)) => {
                    assert!(close(x1 - x0, dx));
                    assert!(close(y1 - y0, dy));
                }
                (
                    GlyphPathCommand::QuadTo(cx0a, cy0a, xa, ya),
                    GlyphPathCommand::QuadTo(cx0b, cy0b, xb, yb),
                ) => {
                    assert!(close(cx0b - cx0a, dx));
                    assert!(close(cy0b - cy0a, dy));
                    assert!(close(xb - xa, dx));
                    assert!(close(yb - ya, dy));
                }
                (
                    GlyphPathCommand::CurveTo(cx0a, cy0a, cx1a, cy1a, xa, ya),
                    GlyphPathCommand::CurveTo(cx0b, cy0b, cx1b, cy1b, xb, yb),
                ) => {
                    assert!(close(cx0b - cx0a, dx));
                    assert!(close(cy0b - cy0a, dy));
                    assert!(close(cx1b - cx1a, dx));
                    assert!(close(cy1b - cy1a, dy));
                    assert!(close(xb - xa, dx));
                    assert!(close(yb - ya, dy));
                }
                (GlyphPathCommand::Close, GlyphPathCommand::Close) => {}
                _ => panic!(
                    "command variant mismatch at the same index between the two origins: \
                     {a:?} vs {b:?}"
                ),
            }
        }
    }

    /// Every x-coordinate a command touches (endpoints and control
    /// points alike) -- used only to measure the outline's own
    /// bounding-box width below, not to assert on exact glyph geometry.
    fn all_x_coords(path: &GlyphPath) -> Vec<f32> {
        path.commands
            .iter()
            .flat_map(|c| match *c {
                GlyphPathCommand::MoveTo(x, _) | GlyphPathCommand::LineTo(x, _) => vec![x],
                GlyphPathCommand::QuadTo(cx0, _, x, _) => vec![cx0, x],
                GlyphPathCommand::CurveTo(cx0, _, cx1, _, x, _) => vec![cx0, cx1, x],
                GlyphPathCommand::Close => vec![],
            })
            .collect()
    }

    #[test]
    fn glyph_path_at_scales_outline_width_proportionally_to_ppem() {
        // Not just trusting that `Size::new(ppem)` scales -- actually
        // measuring it, the same "recompute, don't assume the API does
        // what the docs say" posture this session's App K worked-example
        // arithmetic bug (found by a concurrent run) was a reminder of.
        let small = glyph_path_at(font_test_data::AHEM, 0, 8.0, 0.0, 0.0).expect("Ahem parses");
        let large = glyph_path_at(font_test_data::AHEM, 0, 64.0, 0.0, 0.0).expect("Ahem parses");
        let xs_small = all_x_coords(&small);
        let xs_large = all_x_coords(&large);
        let width_small = xs_small.iter().copied().fold(f32::MIN, f32::max)
            - xs_small.iter().copied().fold(f32::MAX, f32::min);
        let width_large = xs_large.iter().copied().fold(f32::MIN, f32::max)
            - xs_large.iter().copied().fold(f32::MAX, f32::min);
        assert!(
            width_small > 0.01,
            "sanity: glyph 0 must have nonzero width at 8ppem"
        );
        let ratio = width_large / width_small;
        assert!(
            (ratio - 8.0).abs() < 0.5,
            "64ppem outline should be ~8x wider than 8ppem outline, got ratio {ratio}"
        );
    }
}
