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

/// Faux-italic shear factor: `x' = x + FAUX_ITALIC_SKEW_KX * y` in
/// already-ppem-scaled font space, `y` positive **upward from the
/// baseline** (this is exactly the raw `y` [`PathPen`]'s own callbacks
/// receive from `skrifa`, *before* the `origin_y - y` device-space flip
/// below) -- so shearing here, before the outline is translated to the
/// caller's own absolute device-space pen position, automatically pivots
/// each glyph around its own baseline regardless of where that baseline
/// ends up on the final canvas, with no separate pivot-point correction
/// needed. No `a:latin`-implied oblique-angle table exists anywhere in
/// this engine (FONT-REQ-1's single-bundled-font scope has no per-
/// typeface metadata to read one from even if authored), and neither
/// SPEC-04 nor SPEC-16 pins a specific faux-italic angle -- 12 degrees
/// (`tan(12 deg)`, computed once here rather than hand-rounded) is this
/// engine's own fixed policy constant, the conventional faux-italic
/// slant many real font-rendering stacks default to, the same "engine
/// policy, not a per-shape/spec-derived value" posture `spec05.tex`'s own
/// fixed-at-8.0 miter limit already established for stroke joins
/// (`crate::backend::sk_stroke`'s own doc comment).
const FAUX_ITALIC_SKEW_KX: f32 = 0.212_556_75; // tan(12 degrees)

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

/// The glyph id `ch` maps to through the font's own `cmap`, or `None` if
/// `font_bytes` does not parse at all.
///
/// A character the font has no coverage for is **not** an error: it maps
/// to glyph `0` (`.notdef`), exactly as every real text stack resolves an
/// uncovered character, and exactly the "legal, non-error answer" split
/// [`glyph_outline_exists`]'s own doc comment already draws. The caller
/// gets `Some(0)` and paints the font's own `.notdef` box, rather than
/// this function inventing a substitute.
///
/// This is a **plain `cmap` lookup, not shaping** — no ligatures, no
/// kerning, no reordering, no bidi. It exists for
/// [`crate::wmf`]'s `META_EXTTEXTOUT`, whose record carries its own
/// per-character advance array (`Dx`), so the one thing shaping would
/// otherwise decide (where each character goes) is already stated by the
/// file. Ordinary PowerPoint text runs still shape through
/// `xenon_layout::shape`; this is deliberately not a second, competing
/// shaping path.
#[must_use]
pub fn glyph_id_for_char(font_bytes: &[u8], ch: char) -> Option<u16> {
    let font = FontRef::new(font_bytes).ok()?;
    let Some(gid) = font.charmap().map(ch) else {
        return Some(0);
    };
    // OpenType caps `maxp.numGlyphs` at a `u16`, so this narrowing is
    // total for any real font; a `skrifa` id that somehow exceeded it
    // reports "no glyph" rather than silently wrapping to a different,
    // real glyph.
    u16::try_from(gid.to_u32()).ok().or(Some(0))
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

/// Underline/strikeout metrics, already scaled to `ppem` device px (see
/// [`Self`]'s own producer, [`decoration_metrics`], for the exact scale).
/// `offset` is "distance above the baseline to the top of the stroke"
/// (skrifa's own `Decoration::offset` convention, itself a straight
/// pass-through of the `post`/`OS/2` tables' own signed values) — positive
/// = above the baseline, negative = below; `thickness` is always
/// non-negative.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextDecorationMetrics {
    /// Underline's own offset above the baseline, `post.underlinePosition`
    /// (conventionally negative — real underlines sit *below* the
    /// baseline).
    pub underline_offset: f32,
    /// Underline's own stroke thickness, `post.underlineThickness`.
    pub underline_thickness: f32,
    /// Strikeout's own offset above the baseline, OS/2
    /// `yStrikeoutPosition` (conventionally positive — real strikethrough
    /// sits *above* the baseline, roughly at x-height).
    pub strikeout_offset: f32,
    /// Strikeout's own stroke thickness, OS/2 `yStrikeoutSize`.
    pub strikeout_thickness: f32,
}

/// Real underline/strikeout metrics read straight from the bundled font's
/// own `post`/`OS/2` tables (skrifa's own `Metrics::underline`/
/// `::strikeout`, scaled to `ppem` by the identical `Size::new(ppem)`
/// mechanism [`glyph_path_at`]'s own outline scaling already uses) —
/// `spec05.tex`'s own instruction for this pair of decorations:
/// "underline/strike are layout-emitted rects (thickness/position from
/// post tables via layout)". This engine's actual text pipeline already
/// doesn't match that spec text's idealized layout/raster split (neither
/// `xenon-layout` nor `xenon-core` touches font bytes anywhere in it —
/// see `xenon_core::text`'s own module doc comment) — reading the metrics
/// here, at this crate's one existing font-bytes call site, keeps "one
/// metrics consumer" true in spirit (the same posture `spec05.tex` pins
/// for baseline positioning specifically) rather than adding a second,
/// competing font-bytes reader in a different crate.
///
/// `None` only for genuinely unparseable font bytes (mirrors every other
/// function in this module). A well-formed font missing a `post` or
/// `OS/2` table entirely (never true for Carlito, or for any real
/// OpenType/TrueType font in practice — both tables are effectively
/// mandatory) reports `0.0`/`0.0` for that pair rather than `None` for the
/// whole call — skrifa's own `Metrics::new` already makes exactly this
/// choice (`Option<Decoration>` per-table, not a whole-`Metrics` failure),
/// carried through here unchanged.
#[must_use]
pub fn decoration_metrics(font_bytes: &[u8], ppem: f32) -> Option<TextDecorationMetrics> {
    let font = FontRef::new(font_bytes).ok()?;
    let metrics = font.metrics(skrifa::instance::Size::new(ppem), LocationRef::default());
    let underline = metrics.underline.unwrap_or_default();
    let strikeout = metrics.strikeout.unwrap_or_default();
    Some(TextDecorationMetrics {
        underline_offset: underline.offset,
        underline_thickness: underline.thickness,
        strikeout_offset: strikeout.offset,
        strikeout_thickness: strikeout.thickness,
    })
}

/// The font's own vertical alignment box at `ppem`, as
/// `(ascent_above_baseline, descent_below_baseline)` — **both returned
/// positive**, in device pixels.
///
/// [`decoration_metrics`]'s sibling, reading the same
/// already-scaled-to-`ppem` `skrifa::metrics::Metrics` at this crate's
/// one font-bytes call site rather than adding a second font reader
/// elsewhere (that function's own doc comment has the full argument).
/// Skrifa itself picks the source table per OpenType's own rule —
/// OS/2 `sTypoAscender`/`sTypoDescender` when the face sets
/// `fsSelection` bit 7 (`USE_TYPO_METRICS`), `hhea` otherwise — and
/// reports `descent` **negative**, the font-space convention; this
/// function negates it so callers can add it to a baseline without
/// having to remember the sign.
///
/// **What this band is for**: the run box a highlight
/// ([`crate::backend::GlyphRunPaint::highlight`]) fills, i.e. the same
/// ascent-to-descent extent a text selection covers. Deliberately the
/// *painted* face's own metrics, not a fixed multiple of `ppem`: real
/// PowerPoint's own highlight height is font-dependent (measured on the
/// COM-rendered ground truth for `poi_highlight-test-case.pptx`, whose
/// runs specify Arial, the box is `1.083 * ppem` tall; on
/// `poi_text-highlight.pptx`, whose runs inherit the theme's own minor
/// font, it is `1.25 * ppem`), so any single constant would be wrong for
/// every face but one.
///
/// `None` only for genuinely unparseable font bytes, the same posture
/// every other function in this module takes.
#[must_use]
pub fn vertical_metrics(font_bytes: &[u8], ppem: f32) -> Option<(f32, f32)> {
    let font = FontRef::new(font_bytes).ok()?;
    let metrics = font.metrics(skrifa::instance::Size::new(ppem), LocationRef::default());
    Some((metrics.ascent, -metrics.descent))
}

/// The horizontal advance of `ch`'s glyph at `ppem`, in device pixels --
/// the font's own `hmtx` advance (with `HVAR` applied for a variable
/// face), scaled by the same `Size::new(ppem)` mechanism
/// [`vertical_metrics`] and [`glyph_path_at`] use, **unhinted**.
///
/// A character the font has no coverage for resolves to `.notdef`, exactly
/// as [`glyph_id_for_char`] resolves it -- so the advance a caller walks
/// by is the advance of the glyph it paints, and an uncovered character is
/// not an error.
///
/// This exists for [`crate::wmf`]'s `META_EXTTEXTOUT` records that carry
/// **no `Dx` array** (MS-WMF makes it optional): there the file states no
/// advances, GDI advances by the font's own character widths, and so must
/// this. It is one glyph's advance, not shaping -- no kerning, no
/// ligatures, no reordering, which is also what GDI applies in that
/// record. It is not for ordinary text runs, which shape through
/// `xenon_layout::shape`.
///
/// `None` only for genuinely unparseable font bytes, or a glyph the font's
/// metrics tables cannot answer for.
#[must_use]
pub fn glyph_advance_at(font_bytes: &[u8], ch: char, ppem: f32) -> Option<f32> {
    let font = FontRef::new(font_bytes).ok()?;
    let gid = font.charmap().map(ch).unwrap_or(GlyphId::NOTDEF);
    font.glyph_metrics(Size::new(ppem), LocationRef::default())
        .advance_width(gid)
}

/// [`OutlinePen`] impl collecting into [`GlyphPathCommand`]s instead of
/// building a `tiny_skia::Path` directly -- the same callback shape the
/// standalone proof-of-concept's `SkPen` used, ported here so the
/// y-flip (font outline coordinates are +y-up; raster/device space is
/// +y-down) and the pen-position origin translation both happen once,
/// in the one place that owns real font-unit knowledge, rather than at
/// every call site. `skew_kx` (0.0 unless the caller asked for faux
/// italic, [`FAUX_ITALIC_SKEW_KX`] when it did) is applied to every
/// coordinate's own `x` as `x + skew_kx * y` -- **before** the y-flip,
/// using font space's raw `y` (positive upward from the baseline), so
/// the shear naturally pivots on the baseline (see
/// [`FAUX_ITALIC_SKEW_KX`]'s own doc comment). Control points shear
/// exactly like endpoints: this is a linear map applied uniformly to
/// every coordinate skrifa's outline callbacks hand over, and an affine
/// map's image of a Bezier curve is exactly the Bezier curve of the
/// mapped control points, so the sheared curve stays a faithful quad/
/// cubic, not an approximation.
struct PathPen {
    commands: Vec<GlyphPathCommand>,
    origin_x: f32,
    origin_y: f32,
    skew_kx: f32,
    /// Horizontal stretch of the glyph about its own origin (`1.0` =
    /// none). Applied to the outline`s own `x` only, never to the faux-
    /// italic shear term: the shear is a function of `y` and models a
    /// slant, which a width correction must not also scale.
    x_scale: f32,
}

impl PathPen {
    fn sheared_x(&self, x: f32, y: f32) -> f32 {
        self.origin_x + x * self.x_scale + self.skew_kx * y
    }
}

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::MoveTo(
            self.sheared_x(x, y),
            self.origin_y - y,
        ));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::LineTo(
            self.sheared_x(x, y),
            self.origin_y - y,
        ));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::QuadTo(
            self.sheared_x(cx0, cy0),
            self.origin_y - cy0,
            self.sheared_x(x, y),
            self.origin_y - y,
        ));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.commands.push(GlyphPathCommand::CurveTo(
            self.sheared_x(cx0, cy0),
            self.origin_y - cy0,
            self.sheared_x(cx1, cy1),
            self.origin_y - cy1,
            self.sheared_x(x, y),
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
/// position/baseline. `italic` applies [`FAUX_ITALIC_SKEW_KX`]'s faux-
/// italic shear to the outline (see that constant's own doc comment for
/// why this needs no separate baseline-pivot handling); `false` produces
/// byte-identical output to this function's pre-faux-style behavior.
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
    italic: bool,
    x_scale: f32,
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
        skew_kx: if italic { FAUX_ITALIC_SKEW_KX } else { 0.0 },
        x_scale: if x_scale > 0.0 { x_scale } else { 1.0 },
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
        assert_eq!(glyph_path_at(&[], 0, 16.0, 0.0, 0.0, false, 1.0), None);
        assert_eq!(
            glyph_path_at(&font_test_data::AHEM[..8], 0, 16.0, 0.0, 0.0, false, 1.0),
            None
        );
    }

    #[test]
    fn glyph_path_at_returns_an_empty_path_for_an_out_of_range_glyph_id_not_an_error() {
        let (_, glyph_count) = font_summary(font_test_data::AHEM).expect("Ahem parses");
        let out_of_range = glyph_count.saturating_add(1000);
        let path = glyph_path_at(font_test_data::AHEM, out_of_range, 16.0, 0.0, 0.0, false, 1.0)
            .expect("an out-of-range id is a legal empty answer, not None");
        assert!(
            path.commands.is_empty(),
            "no outline exists for this id -- an empty command list, not fabricated geometry"
        );
    }

    #[test]
    fn glyph_path_at_extracts_a_real_nonempty_contour_for_notdef() {
        let path = glyph_path_at(font_test_data::AHEM, 0, 16.0, 0.0, 0.0, false, 1.0)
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
        let at_zero =
            glyph_path_at(font_test_data::AHEM, 0, 16.0, 0.0, 0.0, false, 1.0).expect("Ahem parses");
        let at_offset =
            glyph_path_at(font_test_data::AHEM, 0, 16.0, dx, dy, false, 1.0).expect("Ahem parses");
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
        let small =
            glyph_path_at(font_test_data::AHEM, 0, 8.0, 0.0, 0.0, false, 1.0).expect("Ahem parses");
        let large =
            glyph_path_at(font_test_data::AHEM, 0, 64.0, 0.0, 0.0, false, 1.0).expect("Ahem parses");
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

    /// Every coordinate a command touches, `(x, y)` pairs -- the paired
    /// sibling of [`all_x_coords`] above, used here since the italic test
    /// below needs to check both members of each pair together (`y` must
    /// stay untouched, `x`'s own shift must equal a specific function of
    /// that same `y`).
    fn all_points(path: &GlyphPath) -> Vec<(f32, f32)> {
        path.commands
            .iter()
            .flat_map(|c| match *c {
                GlyphPathCommand::MoveTo(x, y) | GlyphPathCommand::LineTo(x, y) => vec![(x, y)],
                GlyphPathCommand::QuadTo(cx0, cy0, x, y) => vec![(cx0, cy0), (x, y)],
                GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                    vec![(cx0, cy0), (cx1, cy1), (x, y)]
                }
                GlyphPathCommand::Close => vec![],
            })
            .collect()
    }

    /// The faux-italic tractability finding this project's own
    /// `docs/PROGRESS.md` (sixty-second run) recorded as verified but not
    /// yet wired: proves [`FAUX_ITALIC_SKEW_KX`] actually reaches the
    /// emitted path's own coordinates, with the exact predicted magnitude
    /// (not just "looks different"), and that it never touches `y`
    /// (SPEC-16 has no line-metrics-affecting notion of italic -- a real
    /// bug that also shifted the baseline/advance would corrupt line
    /// layout, not just glyph shape). With `origin_y == 0.0` here, a
    /// point's own plain-variant device `y` **is** `-y_font` already (see
    /// [`FAUX_ITALIC_SKEW_KX`]'s own doc comment for why font-space `y`
    /// is what the shear is defined against), so this test checks the
    /// shear's exact magnitude against each point's own already-decoded
    /// device `y` directly, with no separate font-space bookkeeping.
    #[test]
    fn glyph_path_at_with_italic_shears_x_by_kx_times_height_above_baseline_and_never_touches_y() {
        let plain =
            glyph_path_at(font_test_data::AHEM, 0, 32.0, 0.0, 0.0, false, 1.0).expect("Ahem parses");
        let italic =
            glyph_path_at(font_test_data::AHEM, 0, 32.0, 0.0, 0.0, true, 1.0).expect("Ahem parses");
        assert_eq!(
            plain.commands.len(),
            italic.commands.len(),
            "shearing must only move coordinates, never add/drop commands"
        );

        let plain_points = all_points(&plain);
        let italic_points = all_points(&italic);
        assert_eq!(plain_points.len(), italic_points.len());
        assert!(
            !plain_points.is_empty(),
            "sanity: .notdef must have real coordinates to compare"
        );

        let mut saw_a_real_shear = false;
        for ((xp, yp), (xi, yi)) in plain_points.iter().zip(italic_points.iter()) {
            assert!(
                (yp - yi).abs() < 0.01,
                "the faux-italic shear must never move y (would corrupt line \
                 layout, not just glyph shape): plain y={yp} italic y={yi}"
            );
            let expected_dx = FAUX_ITALIC_SKEW_KX * -yp;
            assert!(
                (xi - xp - expected_dx).abs() < 0.05,
                "x shift {} must equal FAUX_ITALIC_SKEW_KX * height-above-baseline \
                 = {expected_dx} at this point's own y={yp}",
                xi - xp
            );
            if expected_dx.abs() > 0.5 {
                saw_a_real_shear = true;
            }
        }
        assert!(
            saw_a_real_shear,
            "the .notdef box must have at least one point far enough from the \
             baseline to prove a real, nonzero shear happened, not a no-op"
        );
    }

    #[test]
    fn decoration_metrics_returns_none_for_unparseable_font_bytes() {
        assert_eq!(decoration_metrics(&[], 16.0), None);
        assert_eq!(decoration_metrics(&font_test_data::AHEM[..8], 16.0), None);
    }

    #[test]
    fn decoration_metrics_reports_real_positive_underline_and_strikeout_metrics() {
        let m = decoration_metrics(font_test_data::AHEM, 100.0)
            .expect("Ahem is a real, well-formed font");
        // Real values, not this function's own defensive `0.0` fallback --
        // Ahem, like any well-formed OpenType font, carries real `post`/
        // `OS/2` decoration metrics.
        assert!(
            m.underline_thickness > 0.0,
            "a real font's own underline thickness must be positive, got {}",
            m.underline_thickness
        );
        assert!(
            m.strikeout_thickness > 0.0,
            "a real font's own strikeout thickness must be positive, got {}",
            m.strikeout_thickness
        );
        // Convention (not this module's own invention -- straight from the
        // `post`/`OS/2` tables via skrifa): underline sits below the
        // baseline (negative offset), strikeout sits above it (positive).
        assert!(
            m.underline_offset < 0.0,
            "underline_offset must be negative (below the baseline) for a \
             conventional font, got {}",
            m.underline_offset
        );
        assert!(
            m.strikeout_offset > 0.0,
            "strikeout_offset must be positive (above the baseline) for a \
             conventional font, got {}",
            m.strikeout_offset
        );
    }

    #[test]
    fn decoration_metrics_scales_linearly_with_ppem() {
        // Not just trusting that `Size::new(ppem)` scales -- actually
        // measuring it, the same "recompute, don't assume" posture
        // `glyph_path_at_scales_outline_width_proportionally_to_ppem`
        // already establishes for outline scaling.
        let small = decoration_metrics(font_test_data::AHEM, 50.0).expect("Ahem parses");
        let large = decoration_metrics(font_test_data::AHEM, 100.0).expect("Ahem parses");
        assert!(
            (large.underline_thickness / small.underline_thickness - 2.0).abs() < 0.05,
            "doubling ppem must double underline_thickness: small={} large={}",
            small.underline_thickness,
            large.underline_thickness
        );
        assert!(
            (large.underline_offset / small.underline_offset - 2.0).abs() < 0.05,
            "doubling ppem must double the magnitude of underline_offset: small={} large={}",
            small.underline_offset,
            large.underline_offset
        );
    }

    #[test]
    fn decoration_metrics_defaults_to_zero_not_none_for_a_missing_table_slot() {
        // Every well-formed real font ships both tables, so this can't be
        // proven on Ahem/Tinos directly -- but the *implementation*
        // contract (skrifa's own `Metrics::underline`/`::strikeout` being
        // `Option`, defaulted here via `unwrap_or_default`) is proven by
        // construction: `Decoration::default()` is `{offset: 0.0,
        // thickness: 0.0}`, and this function never propagates a missing
        // single table as a whole-call `None` the way unparseable *bytes*
        // do (that path is `decoration_metrics_returns_none_for_
        // unparseable_font_bytes` above). This test pins that the two
        // failure modes stay distinguishable: a real, parseable font
        // always gets `Some`, never `None`, regardless of table content.
        assert!(decoration_metrics(font_test_data::AHEM, 100.0).is_some());
        assert!(decoration_metrics(font_test_data::TINOS_SUBSET, 100.0).is_some());
    }

    #[test]
    fn vertical_metrics_returns_ahems_own_exact_hhea_band_with_descent_made_positive() {
        // Ahem declares `unitsPerEm=1000`, `hhea.ascender=800`,
        // `hhea.descender=-200`, and does NOT set `fsSelection` bit 7
        // (`USE_TYPO_METRICS`), so OpenType's own rule -- the one skrifa
        // implements -- says the hhea pair is what applies. At `ppem =
        // 100` that scales to exactly 80.0 above and 20.0 below the
        // baseline. Pinned as concrete numbers rather than a range
        // because the whole point of this function is that the band is
        // the FONT's, not a fixed multiple of `ppem`: a regression that
        // silently substituted a constant would still satisfy any
        // plausibility bound.
        let (ascent, descent) =
            vertical_metrics(font_test_data::AHEM, 100.0).expect("Ahem is a real, well-formed font");
        assert!(
            (ascent - 80.0).abs() < 0.01,
            "ascent must be Ahem's own hhea.ascender scaled to ppem: {ascent}"
        );
        assert!(
            (descent - 20.0).abs() < 0.01,
            "descent must be Ahem's own hhea.descender scaled to ppem, SIGN FLIPPED to \
             positive-below-baseline (skrifa reports it negative, font-space convention): \
             {descent}"
        );
    }

    #[test]
    fn vertical_metrics_reports_a_positive_band_for_every_real_font_and_scales_with_ppem() {
        // The sign contract is the whole reason this wrapper exists, so
        // it is proven on a second, unrelated real face too -- not just
        // on the one whose exact numbers the test above pins.
        for (name, bytes) in [
            ("Ahem", font_test_data::AHEM),
            ("Tinos subset", font_test_data::TINOS_SUBSET),
        ] {
            let (ascent, descent) = vertical_metrics(bytes, 100.0).expect("a real font parses");
            assert!(
                ascent > 0.0 && descent > 0.0,
                "{name}: both halves of the band must come back positive, got \
                 ascent={ascent} descent={descent}"
            );
            let (big_ascent, big_descent) =
                vertical_metrics(bytes, 200.0).expect("a real font parses");
            assert!(
                (big_ascent / ascent - 2.0).abs() < 0.01
                    && (big_descent / descent - 2.0).abs() < 0.01,
                "{name}: doubling ppem must double both halves, got \
                 {ascent}->{big_ascent} and {descent}->{big_descent}"
            );
        }
    }

    #[test]
    fn vertical_metrics_returns_none_for_unparseable_font_bytes() {
        // Same "unparseable bytes are the only whole-call failure"
        // posture `decoration_metrics_returns_none_for_unparseable_font_
        // bytes` already pins for this module's other metrics reader.
        assert!(vertical_metrics(b"not a font at all", 100.0).is_none());
    }

    #[test]
    fn glyph_advance_is_the_fonts_own_per_glyph_advance_scaled_to_ppem() {
        // Ahem's letters are exactly one em wide (hmtx advance 1000 of
        // `unitsPerEm` 1000), so the advance at a ppem IS the ppem -- and
        // proportional to it. EN SPACE (U+2002) is the one mapped glyph
        // with a different, exact advance (500), which is what proves the
        // function reads the glyph's OWN advance and not a face-wide
        // constant.
        let em = |ch: char, ppem: f32| {
            glyph_advance_at(font_test_data::AHEM, ch, ppem)
                .expect("Ahem is a real, parseable font")
        };
        assert!((em('A', 20.0) - 20.0).abs() < 1e-3, "{}", em('A', 20.0));
        assert!((em('A', 7.5) - 7.5).abs() < 1e-3, "{}", em('A', 7.5));
        assert!(
            (em('\u{2002}', 20.0) - 10.0).abs() < 1e-3,
            "{}",
            em('\u{2002}', 20.0)
        );
        // A Latin-1 supplement scalar is covered too (the WMF text path
        // reads high bytes as Latin-1).
        assert!((em('\u{00D0}', 20.0) - 20.0).abs() < 1e-3);
    }

    #[test]
    fn glyph_advance_of_an_uncovered_character_is_notdef_s_not_an_error() {
        // The same "legal, non-error answer" split `glyph_id_for_char`
        // draws: an uncovered character resolves to glyph 0, so it has
        // glyph 0's advance, and a caller that paints `.notdef` for it
        // advances by exactly what it painted.
        let notdef = glyph_advance_at(font_test_data::AHEM, '\u{4E2D}', 20.0)
            .expect("an uncovered character is not an error");
        let gid = glyph_id_for_char(font_test_data::AHEM, '\u{4E2D}').expect("parses");
        assert_eq!(gid, 0, "the premise: Ahem has no CJK coverage");
        assert!(notdef > 0.0);
    }

    #[test]
    fn glyph_advance_returns_none_for_unparseable_font_bytes() {
        assert!(glyph_advance_at(b"not a font at all", 'A', 20.0).is_none());
    }
}
