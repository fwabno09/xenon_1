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

use crate::backend::{GlyphPath, GlyphPathCommand, GlyphWarp, GlyphZones, ItalicCorrection};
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
    /// This run's vertical zone fit, or `None` (every outline unchanged).
    /// Applied to each point's height above the baseline BEFORE the faux-
    /// italic shear reads it, so a fitted glyph keeps the same slant.
    fit: Option<VerticalFit>,
    /// Horizontal stretch of the glyph about its own origin (`1.0` =
    /// none). Applied to the outline`s own `x` only, never to the faux-
    /// italic shear term: the shear is a function of `y` and models a
    /// slant, which a width correction must not also scale.
    x_scale: f32,
    /// The glyph's own warp onto the authored face's outline, in device pixels, or `None`: its `x` part is applied to the outline's `x` before the
    /// run's width stretch and never to the faux-italic shear term, for the same reason `x_scale` is not; its height part comes before `fit`.
    outline: Option<GlyphWarp>,
}

impl PathPen {
    /// A point's height above the baseline after the glyph's own height warp and then the run's face-level vertical fit, the order the warp was
    /// fitted under.
    fn fitted_y(&self, y: f32) -> f32 {
        let y = self.outline.as_ref().map_or(y, |warp| warp.map_y(y));
        self.fit.map_or(y, |fit| fit.map(y))
    }

    /// An outline point's device position: the x warp and the fitted height, then the glyph's 2-D residual grid on both (the last stage of the
    /// warp), then the run's width stretch and the faux-italic shear (a function of the final height, never scaled by the stretch).
    fn placed(&self, x: f32, y: f32) -> (f32, f32) {
        let x = self.outline.as_ref().map_or(x, |warp| warp.map(x));
        let y = self.fitted_y(y);
        let (x, y) = self
            .outline
            .as_ref()
            .map_or((x, y), |warp| warp.map_grid(x, y));
        (
            self.origin_x + x * self.x_scale + self.skew_kx * y,
            self.origin_y - y,
        )
    }
}

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (px, py) = self.placed(x, y);
        self.commands.push(GlyphPathCommand::MoveTo(px, py));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (px, py) = self.placed(x, y);
        self.commands.push(GlyphPathCommand::LineTo(px, py));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (cx, cy) = self.placed(cx0, cy0);
        let (px, py) = self.placed(x, y);
        self.commands.push(GlyphPathCommand::QuadTo(cx, cy, px, py));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (c0x, c0y) = self.placed(cx0, cy0);
        let (c1x, c1y) = self.placed(cx1, cy1);
        let (px, py) = self.placed(x, y);
        self.commands
            .push(GlyphPathCommand::CurveTo(c0x, c0y, c1x, c1y, px, py));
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
    glyph_path_at_fit(
        font_bytes, glyph_id, ppem, origin_x, origin_y, italic, x_scale, None,
    )
}

/// [`glyph_path_at`] with the run's [`VerticalFit`] applied: every point's
/// height above the baseline is mapped through it before the outline is
/// placed. `None` is exactly [`glyph_path_at`], byte for byte.
#[must_use]
#[allow(clippy::too_many_arguments)] // `glyph_path_at`'s seven plus the fit
pub fn glyph_path_at_fit(
    font_bytes: &[u8],
    glyph_id: u16,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
    italic: bool,
    x_scale: f32,
    fit: Option<&VerticalFit>,
) -> Option<GlyphPath> {
    glyph_path_at_corrected(
        font_bytes, glyph_id, ppem, origin_x, origin_y, italic, x_scale, fit, None,
    )
}

/// [`glyph_path_at_fit`] with a bundled italic face's [`ItalicCorrection`] applied: every point moves right by `shift_milli_em` of an em and by
/// `shear_milli` of its (fitted) height above the baseline, on top of whatever faux slant `italic` asks for. `None` is exactly
/// [`glyph_path_at_fit`], byte for byte.
#[must_use]
#[allow(clippy::too_many_arguments)] // `glyph_path_at_fit`'s eight plus the correction
pub fn glyph_path_at_corrected(
    font_bytes: &[u8],
    glyph_id: u16,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
    italic: bool,
    x_scale: f32,
    fit: Option<&VerticalFit>,
    correction: Option<&ItalicCorrection>,
) -> Option<GlyphPath> {
    glyph_path_at_fitted(
        font_bytes, glyph_id, ppem, origin_x, origin_y, italic, x_scale, fit, correction, None,
    )
}

/// [`glyph_path_at_corrected`] with the glyph's outline warp applied: every point's `x` (before the run's width stretch) and its height above the
/// baseline (before the run's vertical fit) move by the warp, given in em. `None` is exactly [`glyph_path_at_corrected`], byte for byte.
#[must_use]
#[allow(clippy::too_many_arguments)] // `glyph_path_at_corrected`'s nine plus the outline fit
pub fn glyph_path_at_fitted(
    font_bytes: &[u8],
    glyph_id: u16,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
    italic: bool,
    x_scale: f32,
    fit: Option<&VerticalFit>,
    correction: Option<&ItalicCorrection>,
    outline: Option<GlyphWarp>,
) -> Option<GlyphPath> {
    let font = FontRef::new(font_bytes).ok()?;
    let outlines = font.outline_glyphs();
    let Some(glyph_outline) = outlines.get(GlyphId::from(glyph_id)) else {
        return Some(GlyphPath::default());
    };
    let (shift_px, shear) = correction.map_or((0.0, 0.0), |c| {
        (
            f32::from(c.shift_milli_em) / 1000.0 * ppem,
            f32::from(c.shear_milli) / 1000.0,
        )
    });
    let mut pen = PathPen {
        commands: Vec::new(),
        origin_x: origin_x + shift_px,
        origin_y,
        skew_kx: if italic { FAUX_ITALIC_SKEW_KX } else { 0.0 } + shear,
        fit: fit.copied(),
        x_scale: if x_scale > 0.0 { x_scale } else { 1.0 },
        outline: outline.map(|warp| warp.scaled(ppem)),
    };
    glyph_outline
        .draw(
            DrawSettings::unhinted(Size::new(ppem), LocationRef::default()),
            &mut pen,
        )
        .ok()?;
    Some(GlyphPath {
        commands: pen.commands,
    })
}

/// A run's **vertical zone fit**: a piecewise-linear map of a glyph's height
/// above its baseline, in device pixels, that carries the substitute face's
/// own five landmark heights onto the whole-pixel heights PowerPoint's
/// grid-fitted rendering of the *authored* face reaches -- or, from
/// [`GlyphZones::HINTED_BELOW_PPEM`] up, where PowerPoint draws the real outlines
/// unhinted, onto that face's natural heights at the exact em size.
///
/// The five knots, ascending, are the descender depth, the baseline, the
/// x-height, the cap height and the ascender height. Between two knots the
/// map is linear, so a round letter's overshoot, a parenthesis and a diacritic
/// all keep their proportions and simply ride along; outside the outer two it
/// has slope 1, so nothing is clipped. Two knots may share one target (Arial's
/// ascender is exactly its cap height): the sliver of outline between them
/// then collapses onto one row, which is what a hinted rendering does too.
///
/// Built once per run by [`vertical_fit`]; applied point by point in
/// [`glyph_path_at_fit`]. A 5-element `Copy` array, so carrying it through the
/// pen costs nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalFit {
    /// `(source, target)` pairs: heights above the baseline in device px,
    /// strictly ascending in `source`, non-decreasing in `target`.
    knots: [(f32, f32); 5],
}

impl VerticalFit {
    /// Build a fit from the substitute face's own zones (`own`: cap height,
    /// x-height, ascender, descender, as fractions of an em) and the authored
    /// face's [`GlyphZones`], at an integer `ppem`: the authored face's whole-pixel
    /// heights at that size are the targets. `None` when the substitute's own
    /// zones are degenerate (not strictly ascending, or non-finite), in which case
    /// the caller draws the face unfitted rather than inventing a map.
    #[must_use]
    pub fn from_zones(own: [f32; 4], zones: &GlyphZones, ppem: u32) -> Option<Self> {
        #[allow(clippy::cast_precision_loss)] // an em size in pixels, far below 2^24
        let em = ppem as f32;
        Self::from_targets(
            own,
            em,
            [
                zones.height_px(0, ppem),
                zones.height_px(1, ppem),
                zones.height_px(2, ppem),
                zones.height_px(3, ppem),
            ],
        )
    }

    /// The fit of an em size PowerPoint does NOT hint
    /// ([`GlyphZones::HINTED_BELOW_PPEM`] and over): the same map, aimed at the
    /// authored face's own **unrounded** heights at the exact em size `ppem`
    /// (`units * ppem / 2048`), with the substitute's zones taken at that same em.
    /// There the export draws the real face's outlines as they are, so the only
    /// difference left between the two faces is the proportions this map removes.
    /// `None` for degenerate substitute zones, as [`Self::from_zones`].
    #[must_use]
    pub fn from_zones_natural(own: [f32; 4], zones: &GlyphZones, ppem: f32) -> Option<Self> {
        Self::from_targets(
            own,
            ppem,
            [
                zones.natural_height_px(0, ppem),
                zones.natural_height_px(1, ppem),
                zones.natural_height_px(2, ppem),
                zones.natural_height_px(3, ppem),
            ],
        )
    }

    /// The map from the substitute's zones at the em size `em` onto `target`, the
    /// authored face's heights in zone order (cap height, x-height, ascender,
    /// descender depth), all in device pixels.
    fn from_targets(own: [f32; 4], em: f32, target: [f32; 4]) -> Option<Self> {
        let src = [-own[3] * em, 0.0, own[1] * em, own[0] * em, own[2] * em];
        if src.iter().any(|v| !v.is_finite()) || src.windows(2).any(|w| w[1] <= w[0]) {
            return None;
        }
        let mut dst = [-target[3], 0.0, target[1], target[0], target[2]];
        // Hinting never inverts the order of two zones; a rounding tie must
        // not either.
        for i in 1..dst.len() {
            if dst[i] < dst[i - 1] {
                dst[i] = dst[i - 1];
            }
        }
        Some(Self {
            knots: [
                (src[0], dst[0]),
                (src[1], dst[1]),
                (src[2], dst[2]),
                (src[3], dst[3]),
                (src[4], dst[4]),
            ],
        })
    }

    /// Map one height above the baseline (device px, up positive).
    #[must_use]
    pub fn map(&self, y: f32) -> f32 {
        let k = &self.knots;
        if y <= k[0].0 {
            return k[0].1 + (y - k[0].0);
        }
        for pair in k.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if y <= b.0 {
                return a.1 + (y - a.0) * (b.1 - a.1) / (b.0 - a.0);
            }
        }
        k[4].1 + (y - k[4].0)
    }
}

/// The substitute face's own zones as fractions of an em: cap height (`H`),
/// x-height (`x`), ascender (`l`), descender (`p`, positive) -- measured from
/// the face's outlines, never from a table, so any bundled face reads true.
/// Cached per font slice (these are `'static` bundled bytes), because a page
/// asks once per run and a face never changes. A linear scan of a short `Vec`,
/// not a map: there are two dozen faces at most, and the workspace bars
/// `HashMap` (App K B.2) for the iteration order it would carry.
fn face_zones(font_bytes: &[u8]) -> Option<[f32; 4]> {
    type Entry = ((usize, usize), Option<[f32; 4]>);
    thread_local! {
        static CACHE: std::cell::RefCell<Vec<Entry>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let key = (font_bytes.as_ptr() as usize, font_bytes.len());
    if let Some((_, hit)) = CACHE.with(|c| c.borrow().iter().find(|(k, _)| *k == key).copied()) {
        return hit;
    }
    let measured = measure_face_zones(font_bytes);
    CACHE.with(|c| c.borrow_mut().push((key, measured)));
    measured
}

/// Vertical extent of one outline: the lowest and highest `y` any point of it
/// reaches. Flat-topped, flat-bottomed glyphs (`H`, `x`, `l`, `p`) have no
/// control point beyond their ink, so the extreme points ARE the ink.
struct ExtentPen {
    min_y: f32,
    max_y: f32,
    any: bool,
}

impl ExtentPen {
    fn add(&mut self, y: f32) {
        if self.any {
            self.min_y = self.min_y.min(y);
            self.max_y = self.max_y.max(y);
        } else {
            (self.min_y, self.max_y, self.any) = (y, y, true);
        }
    }
}

impl OutlinePen for ExtentPen {
    fn move_to(&mut self, _x: f32, y: f32) {
        self.add(y);
    }
    fn line_to(&mut self, _x: f32, y: f32) {
        self.add(y);
    }
    fn quad_to(&mut self, _cx0: f32, cy0: f32, _x: f32, y: f32) {
        self.add(cy0);
        self.add(y);
    }
    fn curve_to(&mut self, _cx0: f32, cy0: f32, _cx1: f32, cy1: f32, _x: f32, y: f32) {
        self.add(cy0);
        self.add(cy1);
        self.add(y);
    }
    fn close(&mut self) {}
}

fn measure_face_zones(font_bytes: &[u8]) -> Option<[f32; 4]> {
    let font = FontRef::new(font_bytes).ok()?;
    let upem = font
        .metrics(Size::unscaled(), LocationRef::default())
        .units_per_em;
    if upem == 0 {
        return None;
    }
    let upem = f32::from(upem);
    let charmap = font.charmap();
    let outlines = font.outline_glyphs();
    let extent = |ch: char| -> Option<(f32, f32)> {
        let glyph = outlines.get(charmap.map(ch)?)?;
        let mut pen = ExtentPen {
            min_y: 0.0,
            max_y: 0.0,
            any: false,
        };
        glyph
            .draw(
                DrawSettings::unhinted(Size::new(upem), LocationRef::default()),
                &mut pen,
            )
            .ok()?;
        pen.any.then_some((pen.min_y / upem, pen.max_y / upem))
    };
    let cap = extent('H')?.1;
    let x_height = extent('x')?.1;
    let ascender = extent('l')?.1;
    let descender = -extent('p')?.0;
    Some([cap, x_height, ascender, descender])
}

/// The [`VerticalFit`] for one run: the face's own zones (measured, cached)
/// against the authored typeface's `zones` at `ppem`. `None` when the face
/// cannot be read or its zones are degenerate, or `ppem` is below
/// [`GlyphZones::FIRST_PPEM`], under which the authored fonts' own hinting is off.
///
/// Below [`GlyphZones::HINTED_BELOW_PPEM`] the targets are the whole-pixel heights
/// PowerPoint's hinting reaches at the rounded em; from there up PowerPoint draws
/// the real outlines unhinted and the targets are the authored face's natural
/// heights at the exact em ([`fit_for`]).
#[must_use]
pub fn vertical_fit(font_bytes: &[u8], ppem: f32, zones: &GlyphZones) -> Option<VerticalFit> {
    #[allow(clippy::cast_precision_loss)] // 8, far below 2^24
    if ppem < GlyphZones::FIRST_PPEM as f32 || !ppem.is_finite() {
        return None;
    }
    fit_for(face_zones(font_bytes)?, ppem, zones)
}

/// [`vertical_fit`] for a substitute whose zones (`own`: cap height, x-height,
/// ascender, descender, as fractions of an em) are already measured, and a finite
/// `ppem` of at least [`GlyphZones::FIRST_PPEM`]. The one place where the hinted
/// and the unhinted regime are told apart.
fn fit_for(own: [f32; 4], ppem: f32, zones: &GlyphZones) -> Option<VerticalFit> {
    if ppem >= GlyphZones::HINTED_BELOW_PPEM {
        return VerticalFit::from_zones_natural(own, zones, ppem);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked by the caller
    let whole = ppem.round() as u32;
    VerticalFit::from_zones(own, zones, whole)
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

    /// A glyph warp moves every point's x (here by the same 0.05 em at every node, so by 5 px at 100 ppem) and its height (0.03 em up, so 3 px up
    /// at 100 ppem: device y, which grows downward, is 3 smaller) and nothing else; `None` is the unwarped path.
    #[test]
    fn an_outline_warp_moves_every_x_and_none_changes_nothing() {
        fn xs_and_ys(path: &GlyphPath) -> (Vec<f32>, Vec<f32>) {
            let (mut xs, mut ys) = (Vec::new(), Vec::new());
            for c in &path.commands {
                match *c {
                    GlyphPathCommand::MoveTo(x, y) | GlyphPathCommand::LineTo(x, y) => {
                        xs.push(x);
                        ys.push(y);
                    }
                    GlyphPathCommand::QuadTo(a, b, x, y) => {
                        xs.extend([a, x]);
                        ys.extend([b, y]);
                    }
                    GlyphPathCommand::CurveTo(a, b, c2, d, x, y) => {
                        xs.extend([a, c2, x]);
                        ys.extend([b, d, y]);
                    }
                    GlyphPathCommand::Close => {}
                }
            }
            (xs, ys)
        }
        let ahem = font_test_data::AHEM;
        // Ahem's `X` is a square; any glyph with ink will do for the arithmetic.
        let gid = (1..40)
            .find(|&g| {
                glyph_path_at(ahem, g, 100.0, 0.0, 0.0, false, 1.0)
                    .is_some_and(|p| !p.commands.is_empty())
            })
            .expect("Ahem has a glyph with an outline");
        let plain = glyph_path_at(ahem, gid, 100.0, 0.0, 0.0, false, 1.0).unwrap();
        let none =
            glyph_path_at_fitted(ahem, gid, 100.0, 0.0, 0.0, false, 1.0, None, None, None).unwrap();
        assert_eq!(none, plain, "no warp is exactly the unwarped path");
        let mut nodes = [0.0; crate::backend::OUTLINE_FIT_NODES];
        for (k, n) in nodes.iter_mut().enumerate() {
            *n = -0.5 + k as f32 * 0.25; // spans the glyph's whole em
        }
        let warp = GlyphWarp::new(
            nodes,
            [0.05; crate::backend::OUTLINE_FIT_NODES],
            nodes,
            [0.03; crate::backend::OUTLINE_FIT_NODES],
        );
        let moved = glyph_path_at_fitted(
            ahem,
            gid,
            100.0,
            0.0,
            0.0,
            false,
            1.0,
            None,
            None,
            Some(warp),
        )
        .unwrap();
        let ((px, py), (mx, my)) = (xs_and_ys(&plain), xs_and_ys(&moved));
        assert_eq!(px.len(), mx.len());
        for (x, m) in px.iter().zip(&mx) {
            assert!((m - (x + 5.0)).abs() < 1e-3, "{x} -> {m}");
        }
        for (y, m) in py.iter().zip(&my) {
            assert!((m - (y - 3.0)).abs() < 1e-3, "{y} -> {m}");
        }
    }

    /// A glyph's 2-D residual grid is the LAST stage of its warp: with a grid that shifts every node alike, every outline point moves by exactly
    /// that shift, in both directions, on top of whatever the other stages did (here none).
    #[test]
    fn a_glyph_grid_moves_every_outline_point_by_its_shift() {
        use crate::backend::{OutlineFit, OUTLINE_FIT_NODES, OUTLINE_GRID_NODES};
        fn xs_and_ys(p: &GlyphPath) -> (Vec<f32>, Vec<f32>) {
            let (mut xs, mut ys) = (Vec::new(), Vec::new());
            for c in &p.commands {
                match *c {
                    GlyphPathCommand::MoveTo(x, y) | GlyphPathCommand::LineTo(x, y) => {
                        xs.push(x);
                        ys.push(y);
                    }
                    GlyphPathCommand::QuadTo(a, b, x, y) => {
                        xs.extend([a, x]);
                        ys.extend([b, y]);
                    }
                    GlyphPathCommand::CurveTo(a, b, c2, d, x, y) => {
                        xs.extend([a, c2, x]);
                        ys.extend([b, d, y]);
                    }
                    GlyphPathCommand::Close => {}
                }
            }
            (xs, ys)
        }
        let ahem = font_test_data::AHEM;
        let gid = (1..40)
            .find(|&g| {
                glyph_path_at(ahem, g, 100.0, 0.0, 0.0, false, 1.0)
                    .is_some_and(|p| !p.commands.is_empty())
            })
            .expect("Ahem has a glyph with an outline");
        let row = [0i16; OUTLINE_FIT_NODES];
        let fit: &'static OutlineFit = Box::leak(Box::new(OutlineFit {
            gids: Box::leak(vec![gid].into_boxed_slice()),
            nodes: Box::leak(vec![row].into_boxed_slice()),
            shifts: Box::leak(vec![row].into_boxed_slice()),
            y_nodes: Box::leak(vec![row].into_boxed_slice()),
            y_shifts: Box::leak(vec![row].into_boxed_slice()),
            // a box over the whole em and the whole ascent, every node 40 units right and 30 down
            grid_box: Box::leak(vec![[-2048i16, 4096, -2048, 4096]].into_boxed_slice()),
            grid_dx: Box::leak(vec![[40i8; OUTLINE_GRID_NODES]].into_boxed_slice()),
            grid_dy: Box::leak(vec![[-30i8; OUTLINE_GRID_NODES]].into_boxed_slice()),
        }));
        let plain = glyph_path_at(ahem, gid, 100.0, 0.0, 0.0, false, 1.0).unwrap();
        let moved = glyph_path_at_fitted(
            ahem,
            gid,
            100.0,
            0.0,
            0.0,
            false,
            1.0,
            None,
            None,
            fit.get(gid),
        )
        .unwrap();
        let ((px, py), (mx, my)) = (xs_and_ys(&plain), xs_and_ys(&moved));
        assert_eq!(px.len(), mx.len());
        let (dx, dy) = (40.0 / 2048.0 * 100.0, 30.0 / 2048.0 * 100.0);
        for (x, m) in px.iter().zip(&mx) {
            assert!((m - (x + dx)).abs() < 1e-3, "{x} -> {m}");
        }
        for (y, m) in py.iter().zip(&my) {
            // device y runs down: a height shift of -30 units moves the point down the page
            assert!((m - (y + dy)).abs() < 1e-3, "{y} -> {m}");
        }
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

    /// The italic correction moves a substitute italic face's outlines onto where the authored face draws them: every point right by `shift`
    /// thousandths of an em, and by `shear` thousandths of its height above the baseline on top of that. Ahem's `X` is a one-em square from 0.8 em
    /// above the baseline to 0.2 em below it.
    #[test]
    fn an_italic_correction_translates_and_leans_the_outline() {
        let gid = glyph_id_for_char(font_test_data::AHEM, 'X').expect("Ahem has X");
        let bounds = |c: Option<&ItalicCorrection>| {
            let path = glyph_path_at_corrected(
                font_test_data::AHEM,
                gid,
                100.0,
                0.0,
                100.0,
                false,
                1.0,
                None,
                c,
            )
            .expect("outlines");
            let xs: Vec<f32> = path
                .commands
                .iter()
                .flat_map(|cmd| match *cmd {
                    GlyphPathCommand::MoveTo(x, _) | GlyphPathCommand::LineTo(x, _) => vec![x],
                    GlyphPathCommand::QuadTo(a, _, x, _) => vec![a, x],
                    GlyphPathCommand::CurveTo(a, _, b, _, x, _) => vec![a, b, x],
                    GlyphPathCommand::Close => vec![],
                })
                .collect();
            (
                xs.iter().copied().fold(f32::INFINITY, f32::min),
                xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            )
        };
        let (min0, max0) = bounds(None);
        assert!(
            min0.abs() < 1e-3 && (max0 - 100.0).abs() < 1e-3,
            "Ahem's X is the em square: {min0} {max0}"
        );
        // Shift alone: 0.1 em at 100 px to the em is 10 px.
        let shift = ItalicCorrection {
            shift_milli_em: 100,
            shear_milli: 0,
        };
        let (min1, max1) = bounds(Some(&shift));
        assert!(
            (min1 - 10.0).abs() < 1e-3 && (max1 - 110.0).abs() < 1e-3,
            "{min1} {max1}"
        );
        // Shear: a point 0.8 em up moves 0.5 * 80 = 40 px, one 0.2 em below the baseline 0.5 * -20 = -10 px.
        let lean = ItalicCorrection {
            shift_milli_em: 0,
            shear_milli: 500,
        };
        let (min2, max2) = bounds(Some(&lean));
        assert!(
            (min2 + 10.0).abs() < 1e-3 && (max2 - 140.0).abs() < 1e-3,
            "{min2} {max2}"
        );
        // `None` is exactly the uncorrected outline.
        assert_eq!(
            glyph_path_at_corrected(
                font_test_data::AHEM,
                gid,
                100.0,
                0.0,
                100.0,
                false,
                1.0,
                None,
                None
            ),
            glyph_path_at(font_test_data::AHEM, gid, 100.0, 0.0, 100.0, false, 1.0)
        );
    }

    // -- VerticalFit ----------------------------------------------------------

    /// A zones table whose four heights at 16 px are exactly `heights` (cap
    /// height, x-height, ascender, descender): `units = rows * 2048 / 16`.
    fn zones_at_16(heights: [u16; 4]) -> GlyphZones {
        let flat = |c: char| -> &'static str {
            Box::leak(
                c.to_string()
                    .repeat(GlyphZones::PPEMS as usize)
                    .into_boxed_str(),
            )
        };
        GlyphZones {
            units: heights.map(|h| h * 128),
            decoration: [217, 150, 530, 102],
            deltas: [flat('3'), flat('3'), flat('3'), flat('3')],
            synthetic_bold: false,
        }
    }

    /// The fit carries the substitute's own landmarks onto the authored
    /// face's whole-pixel heights, and nothing in between jumps.
    #[test]
    fn vertical_fit_maps_the_substitutes_own_zones_onto_the_whole_pixel_heights() {
        // A substitute whose capitals are 0.70 em (11.2 rows at 16 px), x-height
        // 0.50 (8), ascender 0.75 (12), descender 0.20 (3.2); the authored face
        // is hinted to 11 / 8 / 12 / 3 rows.
        let fit =
            VerticalFit::from_zones([0.70, 0.50, 0.75, 0.20], &zones_at_16([11, 8, 12, 3]), 16)
                .expect("strictly ascending zones fit");
        assert!((fit.map(11.2) - 11.0).abs() < 1e-4, "capital lands on 11");
        assert!((fit.map(8.0) - 8.0).abs() < 1e-4, "x-height stays 8");
        assert!((fit.map(12.0) - 12.0).abs() < 1e-4, "ascender stays 12");
        assert!((fit.map(-3.2) - -3.0).abs() < 1e-4, "descender lands on -3");
        assert!(fit.map(0.0).abs() < 1e-6, "the baseline never moves");
        // Between two landmarks the map is linear: halfway from the x-height
        // (8 -> 8) to the capital (11.2 -> 11) is halfway between 8 and 11.
        assert!((fit.map(9.6) - 9.5).abs() < 1e-4);
        // Past the outer landmarks the slope is 1: nothing is clipped.
        assert!((fit.map(14.0) - 14.0).abs() < 1e-4);
        assert!((fit.map(-4.2) - -4.0).abs() < 1e-4);
    }

    #[test]
    fn vertical_fit_to_a_faces_own_whole_pixel_zones_is_the_identity() {
        // Zones that are already whole rows at 16 px: 11, 8, 12, 3.
        let fit = VerticalFit::from_zones(
            [0.6875, 0.5, 0.75, 0.1875],
            &zones_at_16([11, 8, 12, 3]),
            16,
        )
        .expect("fits");
        for step in -80..=240 {
            let y = step as f32 * 0.1;
            assert!((fit.map(y) - y).abs() < 1e-4, "y = {y}");
        }
    }

    #[test]
    fn vertical_fit_never_reorders_heights() {
        let fit =
            VerticalFit::from_zones([0.70, 0.50, 0.75, 0.20], &zones_at_16([11, 8, 12, 3]), 16)
                .expect("fits");
        let mut last = f32::NEG_INFINITY;
        for step in -100..=300 {
            let mapped = fit.map(step as f32 * 0.1);
            assert!(mapped >= last, "monotone at {step}");
            last = mapped;
        }
    }

    /// Arial's ascender is exactly its cap height: two landmarks share one
    /// target, and the sliver of outline between them collapses onto one row
    /// rather than the map inverting.
    #[test]
    fn vertical_fit_collapses_two_landmarks_that_share_a_target() {
        let fit =
            VerticalFit::from_zones([0.69, 0.53, 0.72, 0.21], &zones_at_16([11, 8, 11, 3]), 16)
                .expect("fits");
        assert!((fit.map(11.04) - 11.0).abs() < 1e-4);
        assert!(
            (fit.map(11.52) - 11.0).abs() < 1e-4,
            "the ascender lands on the capital's row"
        );
        assert!(
            fit.map(12.5) > fit.map(11.52),
            "outside the sliver it keeps rising"
        );
    }

    #[test]
    fn vertical_fit_refuses_a_substitute_whose_zones_are_not_strictly_ascending() {
        let zones = zones_at_16([11, 8, 12, 3]);
        // capital == ascender (Ahem-like), and NaN.
        assert_eq!(
            VerticalFit::from_zones([0.7, 0.5, 0.7, 0.2], &zones, 16),
            None
        );
        assert_eq!(
            VerticalFit::from_zones([0.7, f32::NAN, 0.75, 0.2], &zones, 16),
            None
        );
        assert_eq!(
            VerticalFit::from_zones([0.7, 0.8, 0.75, 0.2], &zones, 16),
            None
        );
    }

    #[test]
    fn vertical_fit_is_none_below_the_first_covered_size_and_for_an_unreadable_face() {
        let zones = zones_at_16([11, 8, 12, 3]);
        assert_eq!(vertical_fit(font_test_data::AHEM, 7.0, &zones), None);
        assert_eq!(vertical_fit(&[], 16.0, &zones), None);
        assert_eq!(vertical_fit(font_test_data::AHEM, f32::NAN, &zones), None);
        // Ahem is a box face: capital, x-height and ascender are one height, so
        // there is nothing to fit even at a covered size.
        assert_eq!(vertical_fit(font_test_data::AHEM, 16.0, &zones), None);
    }

    /// PowerPoint draws an em of 29.6 px (22.2 pt) and more with the real face's
    /// UNHINTED outlines: the targets are the authored face's own heights at the exact
    /// em size, not whole rows.
    #[test]
    fn natural_fit_aims_at_the_authored_faces_unrounded_heights_at_the_exact_em() {
        // `zones_at_16([11, 8, 12, 3])` is 11/16, 8/16, 12/16 and 3/16 em.
        let zones = zones_at_16([11, 8, 12, 3]);
        let fit = VerticalFit::from_zones_natural([0.70, 0.50, 0.75, 0.20], &zones, 40.5)
            .expect("strictly ascending zones fit");
        // Each landmark of the substitute (a fraction of the exact em) lands on the
        // authored face's fraction of the same em -- 27.84375, 20.25, 30.375, 7.59375.
        assert!((fit.map(0.70 * 40.5) - 27.843_75).abs() < 1e-4, "capital");
        assert!((fit.map(0.50 * 40.5) - 20.25).abs() < 1e-4, "x-height");
        assert!((fit.map(0.75 * 40.5) - 30.375).abs() < 1e-4, "ascender");
        assert!(
            (fit.map(-0.20 * 40.5) - -7.593_75).abs() < 1e-4,
            "descender"
        );
        assert!(fit.map(0.0).abs() < 1e-6, "the baseline never moves");
    }

    #[test]
    fn natural_fit_of_a_face_that_already_has_the_authored_proportions_is_the_identity() {
        let fit = VerticalFit::from_zones_natural(
            [0.6875, 0.5, 0.75, 0.1875],
            &zones_at_16([11, 8, 12, 3]),
            47.25,
        )
        .expect("fits");
        for step in -200..=600 {
            let y = step as f32 * 0.1;
            assert!((fit.map(y) - y).abs() < 1e-3, "y = {y}");
        }
    }

    #[test]
    fn natural_fit_refuses_degenerate_substitute_zones_like_the_hinted_one() {
        let zones = zones_at_16([11, 8, 12, 3]);
        assert_eq!(
            VerticalFit::from_zones_natural([0.7, 0.5, 0.7, 0.2], &zones, 40.0),
            None
        );
        assert_eq!(
            VerticalFit::from_zones_natural([0.7, f32::NAN, 0.75, 0.2], &zones, 40.0),
            None
        );
    }

    /// PowerPoint hints an em of 29.47 px (22.1 pt) and draws 29.60 px (22.2 pt) with
    /// unhinted outlines (measured: whole-row baselines and crisp heights on one side,
    /// quarter-pixel positions on the other). `fit_for` is the one place that choice
    /// is made.
    #[test]
    fn the_fit_switches_from_whole_pixel_to_natural_heights_at_the_hinting_threshold() {
        // Hinted heights are the table's whole rows (the cap height of 11/16 em is
        // 11.0 at 16 px); the unrounded ones scale with the em.
        let own = [0.70, 0.50, 0.75, 0.20];
        let mut zones = zones_at_16([11, 8, 12, 3]);
        zones.units = [1000, 700, 1100, 300];
        // 29.4 px: still hinted -- the fit is exactly `from_zones` at 29.
        let hinted = fit_for(own, 29.4, &zones).expect("fits");
        assert_eq!(Some(hinted), VerticalFit::from_zones(own, &zones, 29));
        // 29.5 px and over: natural, at the exact em.
        let natural = fit_for(own, 29.5, &zones).expect("fits");
        assert_eq!(
            Some(natural),
            VerticalFit::from_zones_natural(own, &zones, 29.5)
        );
        let natural_big = fit_for(own, 57.3, &zones).expect("fits");
        assert_eq!(
            Some(natural_big),
            VerticalFit::from_zones_natural(own, &zones, 57.3)
        );
        // The natural cap height at 57.3 px is 1000/2048 em, not a whole row.
        let cap = natural_big.map(0.70 * 57.3);
        assert!((cap - 1000.0 * 57.3 / 2048.0).abs() < 1e-3, "{cap}");
    }

    #[test]
    fn glyph_path_at_fit_without_a_fit_is_glyph_path_at_byte_for_byte() {
        let plain = glyph_path_at(font_test_data::AHEM, 0, 16.0, 3.0, 40.0, false, 1.0).unwrap();
        let none =
            glyph_path_at_fit(font_test_data::AHEM, 0, 16.0, 3.0, 40.0, false, 1.0, None).unwrap();
        assert_eq!(plain, none);
    }

    /// A fit changes heights and only heights: every x is the unfitted x, and
    /// every y is the unfitted height above the baseline put through the map.
    #[test]
    fn glyph_path_at_fit_moves_only_y_through_the_map() {
        let fit =
            VerticalFit::from_zones([0.70, 0.50, 0.75, 0.20], &zones_at_16([11, 8, 12, 3]), 16)
                .expect("fits");
        let (ox, oy) = (3.0f32, 40.0f32);
        let plain = glyph_path_at(font_test_data::AHEM, 0, 16.0, ox, oy, false, 1.0).unwrap();
        let fitted = glyph_path_at_fit(
            font_test_data::AHEM,
            0,
            16.0,
            ox,
            oy,
            false,
            1.0,
            Some(&fit),
        )
        .unwrap();
        assert_eq!(plain.commands.len(), fitted.commands.len());
        let mut checked = 0;
        for (a, b) in plain.commands.iter().zip(&fitted.commands) {
            match (a, b) {
                (GlyphPathCommand::MoveTo(ax, ay), GlyphPathCommand::MoveTo(bx, by))
                | (GlyphPathCommand::LineTo(ax, ay), GlyphPathCommand::LineTo(bx, by)) => {
                    assert_eq!(ax, bx, "x is untouched");
                    assert!(
                        (by - (oy - fit.map(oy - ay))).abs() < 1e-3,
                        "y goes through the map"
                    );
                    checked += 1;
                }
                (GlyphPathCommand::Close, GlyphPathCommand::Close) => {}
                other => panic!("unexpected command pair {other:?}"),
            }
        }
        assert!(checked > 0, "the glyph has outline points to compare");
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
