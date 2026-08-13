//! RN-REQ-18's backend trait (normative shape): `trait RasterBackend {
//! fn begin(w,h,dpi); fn fill_path(..); fn stroke_path(..); fn
//! blit_glyphs(..); fn set_clip(..); fn end() -> RgbaBuf }` — the spec
//! text is pseudocode, not a literal Rust signature; [`RasterBackend`]
//! below is this iteration's concrete adaptation, with a `tiny-skia`-
//! backed implementation ([`TinySkiaBackend`]). "Swapping backends
//! changes no caller code" (RN-REQ-18) is not yet exercised by a second
//! implementation — there is exactly one — but the trait boundary is real
//! (`crate::render` is written against `&mut dyn RasterBackend`, not
//! `TinySkiaBackend` directly).
//!
//! `blit_glyphs`/`set_clip` are part of the trait's normative shape but
//! are unreachable no-ops in this slice: no `GlyphRun`/`Clip` scene node
//! is ever built (no text shaping, no clip-stack semantics exist yet in
//! `xenon-layout`'s model input). Declaring them now (rather than growing
//! the trait later) is what makes "every implementation must pass the
//! identical RAS-* acceptance battery" (RN-REQ-18) a meaningful statement
//! about the trait's eventual full shape.

use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, PixmapRef, Point, Rect,
    Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

use xenon_layout::affine::{sincos_60kdeg, FX_ONE};
use xenon_layout::shape::ShapedGlyphEmu;

use crate::raster::RasterError;

/// Straight (non-premultiplied) RGBA8 pixel buffer, row-major top-down —
/// what [`RasterBackend::end`] returns and what the pinned PNG encoder
/// (App K B.10) consumes directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaBuf {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, RGBA8 straight alpha, row-major.
    pub pixels: Vec<u8>,
}

/// sRGB8 + alpha (RN-REQ-6). Not premultiplied at this API boundary —
/// backends premultiply internally as their own implementation needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba8 {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel (255 = opaque).
    pub a: u8,
}

impl Rgba8 {
    /// Opaque white (this slice's background fill).
    pub const WHITE: Rgba8 = Rgba8 {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    /// Opaque black (this slice's stroke color).
    pub const BLACK: Rgba8 = Rgba8 {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
}

/// This slice's only path kind: an axis-aligned device-pixel rectangle
/// (`xenon-raster::scene`'s honesty note — every `Path` node is literally
/// a shape's resolved bounding rectangle, never a real preset/custom
/// outline).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectPath {
    /// Left edge, device px.
    pub x: f32,
    /// Top edge, device px.
    pub y: f32,
    /// Width, device px.
    pub w: f32,
    /// Height, device px.
    pub h: f32,
}

/// Four device-pixel corners in perimeter order (a valid, non-self-
/// intersecting polygon winding) — RN-REQ-16's true rotated/flipped
/// quadrilateral (`xenon-layout::scene::ResolvedShape::device_corners`,
/// device-px-mapped), not just its axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadPath {
    /// The four corners, in order (no closing repeat — the backend
    /// closes the path itself).
    pub corners: [(f32, f32); 4],
}

/// One glyph outline path segment — a one-to-one mirror of `skrifa::
/// outline::OutlinePen`'s own five callbacks (`crate::glyph`'s pen impl
/// streams a skrifa outline straight into a `Vec` of these, no curve
/// fitting/approximation/re-interpretation at this layer). All
/// coordinates are already fully resolved device px, same posture as
/// [`RectPath`]/[`QuadPath`] — this type carries no font/EMU/scale
/// knowledge, it is purely "draw this path".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlyphPathCommand {
    /// Begin a new subpath at `(x, y)`.
    MoveTo(f32, f32),
    /// A straight segment from the current point to `(x, y)`.
    LineTo(f32, f32),
    /// A quadratic bezier from the current point, control `(cx, cy)`,
    /// ending at `(x, y)`.
    QuadTo(f32, f32, f32, f32),
    /// A cubic bezier from the current point, controls `(cx0, cy0)`/
    /// `(cx1, cy1)`, ending at `(x, y)`.
    CurveTo(f32, f32, f32, f32, f32, f32),
    /// Close the current subpath.
    Close,
}

/// One glyph's full outline (a real `a:t` character's shape, already
/// scaled to its own render size and translated to its own device-space
/// paint position — RN-REQ-18 extended to glyphs, same "backend receives
/// fully-resolved geometry, never font/EMU knowledge" posture as `fill_
/// quad`). Typically several `MoveTo`/…/`Close` subpaths (each contour of
/// a multi-contour glyph like `"o"` or `"e"`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlyphPath {
    /// In emission order — exactly the order `skrifa`'s own `draw` call
    /// invoked the pen callbacks.
    pub commands: Vec<GlyphPathCommand>,
}

/// `a:rPr@u`/`@strike`'s own raster-facing collapse (App G's own
/// `a:rPr` table row: "single underline class rendered; 17 ECMA styles
/// collapse to \{none, single, double\} with per-value diagnostic; full
/// set preserved" for `@u`; `@strike`'s row: "single/double rendered;
/// noStrike modeled") — this is the *already-collapsed* three-way answer
/// this crate paints, not the model's own full-fidelity enum
/// (`xenon_model::tree::{UnderlineKind,StrikeKind}` keep all 18/3 real
/// values; `xenon_core::text` is what collapses one onto this type, the
/// same "model keeps fidelity, this crate paints an already-decided small
/// enum" split [`LineCap`]/[`LineJoin`]/[`DashPattern`] already establish
/// for their own ECMA choice groups). Shared between underline and
/// strikethrough (both [`GlyphRunPaint::underline`] and [`GlyphRunPaint::
/// strike`] use this one type) since both collapse onto the identical
/// `{none, single, double}` set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDecoration {
    /// `u="none"`/`strike="noStrike"`, or the attribute absent — no line
    /// painted.
    #[default]
    None,
    /// Every non-`none`, non-`dbl`/`dblStrike` ECMA value (`sng`, `words`,
    /// `heavy`, `dotted`, `wavy`, … for `@u`; `sngStrike` for `@strike`) —
    /// App G's own "17 ECMA styles collapse to \{none, single, double\}"
    /// instruction, applied: one line painted.
    Single,
    /// `u="dbl"`/`strike="dblStrike"` — two parallel lines painted (see
    /// `xenon_raster::render::paint_glyph_run`'s own doc comment for the
    /// exact fixed spacing policy).
    Double,
}

/// One shape's resolved text run, **still in EMU space** (unlike
/// [`GlyphPath`], which is already device px) — `xenon_core::text::
/// ResolvedTextRun`'s own posture carried one layer further down: shaped
/// against the bundled engine font, but not yet placed against a shape's
/// resolved device-px box or scaled by the caller's own render scale.
/// `crate::render`'s own glyph-run-aware entry point is what converts
/// every EMU value here through the same `scale_fx`-aware
/// `emu_to_px_scaled` every other resolved quantity in this crate
/// already uses, then calls [`crate::glyph::glyph_path_at`] per glyph —
/// this type itself is not consumed directly by any [`RasterBackend`]
/// trait method (unlike [`LinearGradient`]/[`StrokeStyle`], which are),
/// it is `render.rs`'s own intermediate paint-parameter shape, kept here
/// alongside its sibling resolved-paint types for the same reason
/// [`GradientStop`] lives next to [`LinearGradient`] rather than in
/// `render.rs` itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphRunPaint {
    /// This run's own 0-based line position within its owning shape
    /// (`xenon_core::text::ResolvedTextRun::paragraph_index`, carried
    /// through unchanged — this crate has no paragraph concept of its
    /// own, only "which line down to paint"). `crate::render`'s own
    /// glyph-run-aware entry point paints **every** `glyph_runs` entry
    /// for a shape, not just the first, offsetting each one's own
    /// baseline by its own `line_index` — multiple entries sharing one
    /// `ObjectId` is expected, not a malformed-input case to special-
    /// case away (the same reason `glyph_runs` is a `Vec`, not a
    /// `HashMap` keyed uniquely by id, from this type's very first
    /// slice). **More than one entry may also share one `line_index`**:
    /// `xenon_core::text::ResolvedTextRun::run_index` resolves every run
    /// within a paragraph, not just its first, so a multi-run paragraph
    /// produces several consecutive `GlyphRunPaint` entries at the same
    /// `line_index` — `crate::render`'s own paint loop continues one pen
    /// position across those, painting them as one line, not several
    /// independently left-aligned fragments (see that module's own doc
    /// comment for the exact rule).
    pub line_index: u32,
    /// The run's own `a:rPr@sz` (or `xenon_core::text::
    /// DEFAULT_SZ_CENTIPT` when absent) — the em size every glyph in
    /// this run shapes/paints at.
    pub sz_centipt: i32,
    /// The run's own resolved paint color.
    pub color: Rgba8,
    /// The paragraph's own resolved `a:rPr@b`
    /// (`xenon_core::text::ResolvedRunStyle::bold`) — triggers **either**
    /// real bold-weight selection **or** a faux-bold fallback, depending on
    /// [`Self::font_bytes`] (`font-intake-002-carlito-weights.md`'s own
    /// wiring): when a caller populates [`Self::font_bytes`] with a real
    /// matching weight (`xenon_core::render::text_run_to_glyph_run` always
    /// does, via `xenon_core::fonts::carlito_face`), `true` here is already
    /// baked into *which file* was selected — the selected weight's own
    /// real outline is bold, so no additional transform is applied.
    /// **Only** when [`Self::font_bytes`] is `None` (a caller — typically a
    /// raw `xenon-raster`-level test — that never ran a run through
    /// `xenon-core`'s own weight-selection step) does `true` fall back to
    /// the original faux-bold technique: stroking each glyph's own outline
    /// in the same paint color, at a render-size-proportional width
    /// (`crate::render::paint_glyph_run`'s own `FAUX_BOLD_WIDTH_RATIO`),
    /// thickening it — the same "stroke the outline to embolden it"
    /// technique real font-rendering stacks use when no true bold face is
    /// available. `false` paints exactly as this type always has (fill
    /// only) in either case.
    pub bold: bool,
    /// The paragraph's own resolved `a:rPr@i`
    /// (`xenon_core::text::ResolvedRunStyle::italic`) — same "real
    /// weight file wins, faux transform is only the [`Self::font_bytes`]
    /// `None` fallback" posture as [`Self::bold`], applied to shear
    /// instead of stroke: when [`Self::font_bytes`] is `Some`, `true` is
    /// already baked into the selected weight's own real oblique outline,
    /// so no shear is applied; only when [`Self::font_bytes`] is `None`
    /// does `true` fall back to [`crate::glyph::glyph_path_at`]'s own
    /// fixed-angle shear (`FAUX_ITALIC_SKEW_KX`, that function's own doc
    /// comment) applied to every glyph in this run before painting.
    /// `false` paints unsheared in either case, byte-identical to this
    /// type's pre-faux-style behavior.
    pub italic: bool,
    /// This run's own real font bytes override (`font-intake-002-
    /// carlito-weights.md`'s own wiring), or `None` to fall back to
    /// whatever `font_bytes` the caller passed to the top-level
    /// `render_scene_png_with_*_and_images` entry point (the shared
    /// parameter every such entry point already threads through — see
    /// that parameter's own doc comment). `Some(bytes)` uses `bytes`
    /// for **this run specifically** — shaping/painting against a real
    /// concrete weight file (`xenon_core::fonts::carlito_face`'s own
    /// bold/italic 2x2 selection, which every real production call site
    /// now resolves via `xenon_core::render::text_run_to_glyph_run`)
    /// rather than the shared default. This is what makes [`Self::bold`]/
    /// [`Self::italic`] trigger real weight selection instead of a faux
    /// transform in practice: [`crate::render::paint_glyph_run`] only
    /// applies the faux-bold stroke/faux-italic shear when this field is
    /// `None` — applying either faux transform *on top of* an already-
    /// correct selected weight would double-strengthen the effect (an
    /// over-slanted italic-on-italic, an over-thickened bold-on-bold),
    /// which is visibly wrong, not merely redundant. Kept `Option`, not
    /// made unconditionally required, for genuine backward-compatibility/
    /// future-font-without-full-weight-coverage reasons (see
    /// `xenon_core::fonts`'s own module doc comment) — a caller for a
    /// hypothetical future bundled family that ships no bold file at all
    /// would still want the faux-bold fallback to fire, which requires
    /// `None` to remain a real, reachable case, not just a type-level
    /// formality.
    pub font_bytes: Option<&'static [u8]>,
    /// This run's own resolved `a:rPr@u` (`xenon_core::text::
    /// ResolvedRunStyle::underline`), already collapsed to [`TextDecoration`]'s
    /// three-way set. `crate::render::paint_glyph_run` paints this as a
    /// real rect, positioned/sized from the bundled font's own `post`-table
    /// metrics (`crate::glyph::decoration_metrics`) — spec05.tex's own
    /// "layout-emitted rects (thickness/position from post tables)"
    /// instruction, read at this crate's one metrics-reading call site
    /// (see that function's own doc comment for why this pipeline's real
    /// crate boundaries already don't match spec05's idealized layout/
    /// raster split). [`TextDecoration::None`] paints nothing, byte-
    /// identical to this type's pre-decoration behavior.
    pub underline: TextDecoration,
    /// This run's own resolved `a:rPr@strike` (`xenon_core::text::
    /// ResolvedRunStyle::strike`), same collapse/paint posture as
    /// [`Self::underline`] but positioned from the font's own strikeout
    /// metrics (OS/2 `yStrikeoutPosition`/`ySize`) rather than its
    /// underline metrics.
    pub strike: TextDecoration,
    /// This run's own resolved `a:rPr@baseline` (`xenon_core::text::
    /// ResolvedRunStyle::baseline_shift_pct1000`, ECMA Pct1000: positive =
    /// superscript, negative = subscript, `0` = no shift). Shifts only
    /// *this run's own* glyphs (and its own underline/strike rects, which
    /// ride along with the shifted glyphs) vertically off the line's
    /// shared baseline — it never becomes the new shared baseline a later
    /// same-line run continues from (`paint_glyph_run`'s own doc comment
    /// has the exact rule): a superscripted footnote marker mid-sentence
    /// must not drag the rest of that sentence upward with it. No font-
    /// size scale is applied for super/subscript (a documented, narrower
    /// scope than real PowerPoint's own UI convenience default — see that
    /// function's own doc comment).
    pub baseline_shift_pct1000: i32,
    /// This **line's** own resolved `a:pPr@algn` horizontal start offset,
    /// in EMU, relative to the shape's own left edge (`xenon_core::text::
    /// ResolvedParagraphAlign`/`xenon_core::render::apply_paragraph_
    /// alignment`) — `0` for left-aligned/unaligned text (byte-identical
    /// to this type's pre-alignment behavior). **Only meaningful on the
    /// first [`GlyphRunPaint`] entry of a given [`Self::line_index`]**:
    /// `crate::render::paint_glyph_run` only ever reads it when starting a
    /// *new* line (`start_pen_x.is_none()`) — a later same-line entry
    /// continues from the previous entry's own ending pen position
    /// instead, exactly as it already did before this field existed, so a
    /// non-zero value here on a continuing entry would simply never be
    /// read. Every construction site that does not resolve alignment sets
    /// this to `0`, preserving every pre-alignment caller's behavior
    /// exactly. Center/right alignment only ever *shifts* the line's own
    /// start pen position — it never re-justifies inter-word spacing
    /// (`a:pPr@algn="just"`/`"justLow"`/`"dist"`/`"thaiDist"` all resolve
    /// to this same `0` today, a documented, narrower scope than true
    /// justification: `xenon_layout::fill::justify_deltas` exists but is
    /// not yet wired to any gap-width computation here).
    pub line_start_offset_emu: i64,
    /// This **shape's** own resolved vertical text offset, in EMU, added
    /// to every line's own baseline (`xenon_core::text::TextInsets` top
    /// inset plus vertical-anchor centering — `xenon_core::render::
    /// build_glyph_runs`). `0` reproduces this type's pre-inset behavior
    /// exactly (first line's baseline at `1 * ppem` below the shape's own
    /// top edge). Unlike [`Self::line_start_offset_emu`], which is
    /// per-*line* and only read when starting a new line, this is a single
    /// per-*shape* constant every line of the shape carries identically —
    /// `paint_glyph_run` folds it into each fresh baseline it computes, and
    /// a continuing same-line run inherits it through the shared baseline
    /// it is handed, so it is never double-applied within one line.
    pub line_top_offset_emu: i64,
    /// Every glyph, in shaped (visual) order, EMU-space advances/offsets
    /// (`xenon_layout::shape::ShapedGlyph::to_emu`).
    pub glyphs: Vec<ShapedGlyphEmu>,
}

/// A decoded raster image ready to paint into a shape's own resolved
/// device-space quad (`p:pic`'s own `a:blipFill`/`a:blip@r:embed` —
/// SPEC-17 MEDIA-REQ-1's raster-image row, promoted from "not decoded"
/// to "decoded" for PNG only, `docs/decisions/
/// media-intake-001-png-raster-decode.md`; `crate::image::decode_png`
/// is what actually produces one of these, this type is purely the
/// already-decoded paint-parameter shape, same "resolve/decode
/// elsewhere, backend just paints" split [`GlyphPath`] already
/// establishes for glyph outlines).
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePaint {
    /// Pixel width.
    pub width: u32,
    /// Pixel height.
    pub height: u32,
    /// **Premultiplied** RGBA8, row-major top-down, `width * height * 4`
    /// bytes — `tiny_skia::PixmapRef::from_bytes`'s own required layout
    /// (straight alpha, [`Rgba8`]'s own posture everywhere else in this
    /// crate, is converted to premultiplied once, at
    /// [`crate::image::decode_png`], not carried around straight and
    /// premultiplied late).
    pub premultiplied_rgba: Vec<u8>,
    /// `p:blipFill/a:srcRect`, already resolved and defaulted by the
    /// caller ([`ImageCrop::NONE`] when the picture authors no crop at
    /// all) — the source-rectangle half of the map [`image_pattern_paint`]
    /// builds onto a shape's own device-space quad. This crate owns its
    /// own copy of the crop shape rather than depending on
    /// `xenon_model::tree::SrcRect` directly, the same "backend-agnostic
    /// local type, converted field-by-field at the caller boundary"
    /// posture [`Rgba8`] already takes relative to
    /// `xenon_layout::color::ResolvedColor` — this crate sits below
    /// `xenon-model` in the locked layering (ARCH-REQ-1) and cannot
    /// depend on it.
    pub crop: ImageCrop,
}

/// [`ImagePaint::crop`]'s own shape — four `ST_Percentage` insets in
/// Pct1000 (100_000 = 100%), each measured inward from that side of the
/// *source image's own pixel bounds*. A field can be negative (the crop
/// rectangle extends past the source image's own edge on that side);
/// [`RasterBackend::fill_quad_image`] gives that out-of-bounds overhang
/// *decal* semantics — the overhang region is left unpainted, matching
/// PowerPoint ([`image_decal_subquad`]) — while the ellipse variant
/// still fills it via `image_pattern_paint`'s own `SpreadMode::Pad`
/// nearest-edge clamp (see [`RasterBackend::fill_quad_ellipse_image`]'s
/// own scope note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImageCrop {
    /// Left inset, Pct1000 of the source image's own width.
    pub l_pct1000: i32,
    /// Top inset, Pct1000 of the source image's own height.
    pub t_pct1000: i32,
    /// Right inset, Pct1000 of the source image's own width.
    pub r_pct1000: i32,
    /// Bottom inset, Pct1000 of the source image's own height.
    pub b_pct1000: i32,
}

impl ImageCrop {
    /// No crop at all — every side `0`, the full source image paints.
    /// [`ImageCrop::default`] is identical; named explicitly so a caller
    /// site reads as "deliberately uncropped," not "forgot to set crop."
    pub const NONE: Self = Self {
        l_pct1000: 0,
        t_pct1000: 0,
        r_pct1000: 0,
        b_pct1000: 0,
    };
}

/// A slide background `a:blipFill`'s own `a:tile` repeat parameters —
/// ECMA-376 `CT_TileInfoProperties`, resolved by `xenon_core::theme::
/// bg_blip_fill_tile` (that crate's own identically-shaped, identically-
/// named type; this is the "backend-agnostic local type, converted
/// field-by-field at the caller boundary" copy [`ImageCrop`]'s own doc
/// comment already establishes the posture for, since this crate sits
/// below `xenon-core` in the locked layering, ARCH-REQ-1, and cannot
/// depend on it directly). Consumed only by [`crate::render::
/// paint_tiled_background`] — unlike [`ImageCrop`], this type is not part
/// of [`ImagePaint`] itself or the [`RasterBackend`] trait's own
/// vocabulary; `fill_quad_image` has no tiling primitive of its own, so
/// the tile grid is built one quad-sized [`RasterBackend::fill_quad_image`]
/// call at a time, one layer up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgTileInfo {
    /// `a:tile@sx`, `ST_Percentage`/Pct1000 (`100_000` = 100%) — the
    /// image's own native pixel width, scaled, is one tile's own width.
    pub sx_pct1000: i32,
    /// `a:tile@sy`, the same `sx_pct1000` shape for tile height.
    pub sy_pct1000: i32,
    /// `a:tile@tx`, `ST_Coordinate` EMU — the first tile's own horizontal
    /// phase offset from the canvas origin.
    pub tx_emu: i64,
    /// `a:tile@ty`, the same `tx_emu` shape for the vertical phase.
    pub ty_emu: i64,
}

/// One shape's resolved outer drop shadow (`a:outerShdw`, whether authored
/// directly in `p:spPr/a:effectLst` or reached through `p:style/
/// a:effectRef` into the theme's `a:effectStyleLst` — resolved by
/// `xenon_core::theme::resolve_shape_effect_shadow_full`; this is the
/// "backend-agnostic local type, converted field-by-field at the caller
/// boundary" copy [`BgTileInfo`]'s own doc comment establishes the posture
/// for, since this crate sits below `xenon-core` in the locked layering,
/// ARCH-REQ-1). Offsets/blur stay in EMU (not device px) so the render
/// scale `k` applies at paint time via the same `scale_fx` every other
/// resolved quantity uses — but as *subpixel* f32 px, never through the
/// integer `emu_to_px_scaled` rounding (a 2.4px offset must not become 2).
/// Consumed only by `crate::render::paint_outer_shadow`, not part of the
/// [`RasterBackend`] trait's own vocabulary: the shadow is painted as a
/// stack of plain [`RasterBackend::fill_quad`]/[`RasterBackend::
/// fill_quad_ellipse`] rings one layer up, no new backend primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowPaint {
    /// The resolved shadow color — alpha carries the authored `a:alpha`
    /// (e.g. 35% -> `a = 89`), the peak coverage deep inside the shadow.
    pub color: Rgba8,
    /// Horizontal offset, EMU (already `dist * cos(dir)` — the trig lives
    /// at the resolver, this crate only scales).
    pub dx_emu: i64,
    /// Vertical offset, EMU (already `dist * sin(dir)`; positive = down).
    pub dy_emu: i64,
    /// `a:outerShdw@blurRad`, EMU.
    pub blur_emu: i64,
}

/// `a:ln@cap` (App K B.10/`spec05.tex`'s own data table row: `"flat,
/// round, sq" -> "butt / round / square caps"`). Backend-agnostic (same
/// posture as [`Rgba8`] not leaking a raw `tiny_skia::Color`) — this
/// crate's one implementation maps it to `tiny_skia::LineCap` internally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    /// `cap="flat"`, or absent (ECMA's own default).
    #[default]
    Butt,
    /// `cap="rnd"`.
    Round,
    /// `cap="sq"`.
    Square,
}

/// `a:ln`'s join choice child (`a:round`/`a:bevel`/`a:miter`; App K
/// B.10's own data table row: `"a:round/bevel/miter" -> join`). The
/// miter *limit* is not part of this type: `spec05.tex` states it as
/// "miter limit 8.0 fixed" — a fixed engine policy, not a per-shape
/// `a:miter@lim` read, so there is nothing here to carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    /// `<a:miter/>`, or absent (ECMA's own default).
    #[default]
    Miter,
    /// `<a:round/>`.
    Round,
    /// `<a:bevel/>`.
    Bevel,
}

/// `a:prstDash@val` (App K B.10/`spec05.tex`'s own "Dash & arrowhead
/// reference" pinned table): the preset on/off run-length vocabulary,
/// each variant's [`Self::multiples`] giving its pattern in *line-width
/// multiples* — the pattern is scaled by the shape's own resolved stroke
/// width at raster time ([`sk_stroke`]), never a fixed device-pixel
/// length, so the same preset looks proportionally right at any stroke
/// width or render scale. `a:custDash` (arbitrary `ds`/`sp` pairs in
/// Pct1000 of width) is out of scope for this slice — only the eleven
/// named presets `spec05.tex` tabulates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashPattern {
    /// `val="solid"`, or absent (ECMA's own default) — no dash array at
    /// all, a plain continuous stroke.
    #[default]
    Solid,
    /// `1,3`.
    Dot,
    /// `4,3`.
    Dash,
    /// `8,3`.
    LgDash,
    /// `4,3,1,3`.
    DashDot,
    /// `8,3,1,3`.
    LgDashDot,
    /// `8,3,1,3,1,3`.
    LgDashDotDot,
    /// `3,1`.
    SysDash,
    /// `1,1`.
    SysDot,
    /// `3,1,1,1`.
    SysDashDot,
    /// `3,1,1,1,1,1`.
    SysDashDotDot,
}

impl DashPattern {
    /// This preset's on/off run lengths in line-width multiples
    /// (`spec05.tex`'s pinned table, transcribed verbatim), or `None` for
    /// [`Self::Solid`] — the "no dash array" case
    /// (`tiny_skia::Stroke::dash: None`).
    #[must_use]
    pub fn multiples(self) -> Option<&'static [f32]> {
        match self {
            DashPattern::Solid => None,
            DashPattern::Dot => Some(&[1.0, 3.0]),
            DashPattern::Dash => Some(&[4.0, 3.0]),
            DashPattern::LgDash => Some(&[8.0, 3.0]),
            DashPattern::DashDot => Some(&[4.0, 3.0, 1.0, 3.0]),
            DashPattern::LgDashDot => Some(&[8.0, 3.0, 1.0, 3.0]),
            DashPattern::LgDashDotDot => Some(&[8.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
            DashPattern::SysDash => Some(&[3.0, 1.0]),
            DashPattern::SysDot => Some(&[1.0, 1.0]),
            DashPattern::SysDashDot => Some(&[3.0, 1.0, 1.0, 1.0]),
            DashPattern::SysDashDotDot => Some(&[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
        }
    }
}

/// `a:ln`'s cap + join + dash, always read together from the same element
/// in practice — bundled into one type rather than independent
/// parameters on every stroke call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StrokeStyle {
    /// The line cap (butt/round/square).
    pub cap: LineCap,
    /// The line join (miter/round/bevel), miter limit fixed at 8.0.
    pub join: LineJoin,
    /// The dash preset (`a:prstDash@val`), `Solid` (no dashing) by
    /// default.
    pub dash: DashPattern,
}

/// One linear-gradient color stop, backend-agnostic (mirrors [`Rgba8`]'s
/// own posture, not `tiny_skia::GradientStop` directly): position
/// (`ST_Percentage`, Pct1000, `0..=100_000`) plus straight (non-
/// premultiplied) color. Callers are expected to hand many closely
/// spaced stops rather than just the shape's originally authored two
/// (see `xenon-core::render`'s own doc note on why — in short, linear-
/// light color-space interpolation happens *before* this crate ever sees
/// the stops, so this crate's own stop-to-stop interpolation, whatever
/// color space it happens to use internally, only ever runs across tiny,
/// closely spaced gaps) — this type itself makes no assumption about
/// stop count or spacing, it just wraps whatever the caller supplies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradientStop {
    /// `a:gs@pos`, `ST_Percentage` (Pct1000).
    pub pos: u32,
    /// This stop's own straight color.
    pub color: Rgba8,
}

/// A shape's resolved linear gradient fill (`a:gradFill`/`a:lin`, App K's
/// `EG_ShadeProperties` choice's `a:lin` branch — `a:path` radial/
/// rectangular/shape gradients are a separate, deferred ticket): two or
/// more stops, sorted ascending by `pos`, plus the linear axis angle.
/// Backend-agnostic (not `tiny_skia::LinearGradient` directly, same
/// posture as every other type in this module) — this crate's one
/// implementation builds the actual device-space axis and shader
/// internally from a shape's own [`QuadPath`] at paint time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearGradient {
    /// Two or more stops, sorted ascending by `pos`.
    pub stops: Vec<GradientStop>,
    /// `a:lin@ang`, 60000ths of a degree, clockwise from 3 o'clock.
    pub angle_60000ths: i64,
}

/// RN-REQ-18's backend trait (see module docs for the adaptation note).
pub trait RasterBackend {
    /// Allocate the target at `width_px x height_px` and paint the
    /// background solid (RN-INV-2 output caps / pre-alloc `E_RESOURCE`
    /// checks are `xenon-core`'s job at the public API boundary; this
    /// trait method's only failure is allocation itself).
    fn begin(
        &mut self,
        width_px: u32,
        height_px: u32,
        background: Rgba8,
    ) -> Result<(), RasterError>;
    /// Fill a rectangular path with a solid color (nonzero winding,
    /// RN-REQ-6/B.10) — reachable via `crate::render`'s fill-aware
    /// entry points once a shape's `p:spPr`/`p:style` fill resolves to a
    /// color (`xenon-core::theme`).
    fn fill_path(&mut self, path: &RectPath, paint: Rgba8);
    /// Stroke a rectangular path's outline. This slice always strokes
    /// with a flat cap, miter join, solid pattern, at the hairline
    /// default width (`a:ln@w` absent/not-yet-modeled ⇒ 9525 EMU = 1px
    /// at scale 1.0, App K B.10's stroke-width table). A hairline
    /// (`width_px` ~= 1.0) edge snaps to the pixel grid before painting
    /// (`backend::snap_hairline_axis`) so it lands as a crisp, fully-
    /// opaque single device-pixel row/column instead of tiny-skia's
    /// default analytic-coverage AA splitting it across two rows at
    /// partial opacity when its centerline falls on a pixel boundary —
    /// matches real PowerPoint's own hairline rendering; non-hairline
    /// widths are unaffected.
    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32);
    /// Fill an arbitrary (typically rotated/flipped) quadrilateral —
    /// RN-REQ-16's true device-space corners rather than a bounding box.
    fn fill_quad(&mut self, quad: &QuadPath, paint: Rgba8);
    /// Fill one glyph outline (nonzero winding, same rule every other
    /// `fill_*` method already uses — a glyph's own inner counters, e.g.
    /// the hole in `"o"`, rely on winding direction exactly like ECMA's
    /// own fill rule expects). `path`'s coordinates are already fully
    /// resolved device px (`crate::glyph`'s own extraction function does
    /// the font-unit-to-px scaling and pen-position translation before
    /// this call, the same "backend never sees font/EMU units" split
    /// `fill_quad`'s own doc comment states for shape geometry). Faux-
    /// italic (if any) is already baked into `path` itself
    /// (`crate::glyph::glyph_path_at`'s own shear) — this method never
    /// sees a bold/italic flag, only `bold_stroke_width_px`: `None`
    /// paints exactly as this method always has (fill only); `Some(w)`
    /// (`w > 0.0`) additionally strokes the identical outline, in the
    /// same `paint` color, at device-px width `w` — [`GlyphRunPaint::
    /// bold`]'s own faux-bold technique (`crate::render::
    /// paint_glyph_run` computes `w` from the run's own resolved size).
    fn fill_glyph_path(
        &mut self,
        path: &GlyphPath,
        paint: Rgba8,
        bold_stroke_width_px: Option<f32>,
    );
    /// Stroke a quadrilateral's outline, same hairline-default posture
    /// as [`Self::stroke_path`]. `style` maps `a:ln@cap`/`a:ln`'s join
    /// choice child (`Default::default()` — butt cap, miter join — for
    /// callers with no resolved style, byte-identical to this method's
    /// pre-`StrokeStyle` behavior).
    fn stroke_quad(&mut self, quad: &QuadPath, paint: Rgba8, width_px: f32, style: StrokeStyle);
    /// Fill the ellipse inscribed in `quad`'s true (typically rotated/
    /// flipped) parallelogram — `prstGeom prst="ellipse"`
    /// (`crate::scene::PathKind::Ellipse`), RN-REQ-16 extended to this
    /// preset: an axis-aligned `quad` gives exactly the old bounding-box
    /// inscribed ellipse; a rotated one gives the true rotated ellipse,
    /// not the ellipse inscribed in the rotated shape's *unrotated* AABB.
    fn fill_quad_ellipse(&mut self, quad: &QuadPath, paint: Rgba8);
    /// Stroke the ellipse inscribed in `quad`'s true parallelogram, same
    /// hairline-default posture as [`Self::stroke_path`], same `style`
    /// contract as [`Self::stroke_quad`].
    fn stroke_quad_ellipse(
        &mut self,
        quad: &QuadPath,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// Fill a quadrilateral with a linear gradient — `a:gradFill`/`a:lin`,
    /// [`Self::fill_quad`]'s gradient-paint sibling. The gradient axis
    /// spans `quad`'s own device-space **axis-aligned bounding box**
    /// (deliberately *not* `quad`'s true rotated parallelogram — a
    /// narrower scope than [`Self::fill_quad`]'s own rotation-aware
    /// precedent, the same "AABB first, true rotated quad later"
    /// incremental order RN-REQ-16 itself originally followed for solid
    /// fills; see `xenon-core::render`'s own wiring note), projected
    /// along `gradient`'s own `angle_60000ths`. A `gradient` with fewer
    /// than two stops paints nothing (a malformed caller input this
    /// trait method does not itself validate against).
    fn fill_quad_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient);
    /// [`Self::fill_quad_gradient`]'s ellipse-inscribed-in-`quad`
    /// sibling, same relationship as [`Self::fill_quad_ellipse`] to
    /// [`Self::fill_quad`] — the gradient axis still spans `quad`'s own
    /// AABB (not the ellipse's own bounds specifically), same scope note
    /// as [`Self::fill_quad_gradient`].
    fn fill_quad_ellipse_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient);
    /// Fill the straight-edge polygon described by `local_points` (the
    /// shared centered `[-1,1]^2` local frame [`Self::fill_quad_ellipse`]'s
    /// own doc comment establishes), affine-mapped onto `quad`'s true
    /// device-space parallelogram — the shared entry point for
    /// `crate::scene::PathKind::{Diamond,RightTriangle,Triangle}` (RN-REQ-16
    /// extended to these three presets the same way it already covers
    /// `Ellipse`). `local_points` with fewer than 3 vertices paints
    /// nothing (a malformed caller input this trait method does not
    /// itself validate against, same posture as [`Self::fill_quad_gradient`]'s
    /// fewer-than-two-stops case).
    fn fill_quad_polygon(&mut self, quad: &QuadPath, local_points: &[(f32, f32)], paint: Rgba8);
    /// [`Self::fill_quad_polygon`]'s stroke sibling, same hairline-default
    /// posture as [`Self::stroke_quad`]/[`Self::stroke_quad_ellipse`].
    fn stroke_quad_polygon(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// [`Self::fill_quad_polygon`]'s gradient-paint sibling, same
    /// relationship as [`Self::fill_quad_ellipse_gradient`] to
    /// [`Self::fill_quad_ellipse`].
    fn fill_quad_polygon_gradient(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        gradient: &LinearGradient,
    );
    /// Fill the rounded rectangle (`crate::scene::PathKind::RoundRect`)
    /// inscribed in `quad`'s true device-space parallelogram, corner
    /// radius `min(w, h) * clamp(adj, 0, 50000) / 100000` — the
    /// curved-edge counterpart to [`Self::fill_quad_polygon`], needing
    /// its own entry point (rather than a vertex list) for the reason
    /// `crate::scene::PathKind::RoundRect`'s own doc comment gives: the
    /// geometry depends on both `adj` and the shape's aspect ratio, so it
    /// cannot be a fixed `&'static [(f32, f32)]`. `adj` is in ECMA-376's
    /// thousandths-of-a-percent units and is clamped here, not by the
    /// caller; any `i32` is safe (REL-REQ-5).
    fn fill_quad_round_rect(&mut self, quad: &QuadPath, adj: i32, paint: Rgba8);
    /// [`Self::fill_quad_round_rect`]'s stroke sibling, same
    /// hairline-default posture as [`Self::stroke_quad_polygon`].
    fn stroke_quad_round_rect(
        &mut self,
        quad: &QuadPath,
        adj: i32,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// [`Self::fill_quad_round_rect`]'s gradient-paint sibling, same
    /// relationship as [`Self::fill_quad_polygon_gradient`] to
    /// [`Self::fill_quad_polygon`].
    fn fill_quad_round_rect_gradient(
        &mut self,
        quad: &QuadPath,
        adj: i32,
        gradient: &LinearGradient,
    );
    /// Stroke the single open segment `crate::scene::PathKind::Line`
    /// describes — `quad`'s own top-left corner to its bottom-right one,
    /// i.e. local `(-1, -1)` to `(1, 1)` through the same shared frame
    /// every other method here uses (so rotation and both flips arrive
    /// already baked into `quad`, with no special case needed here).
    ///
    /// **Deliberately has no `fill_*` sibling**, and that asymmetry is the
    /// point rather than an omission: `line` is the one preset with no
    /// interior at all (see `crate::scene::PathKind::Line`), so there is
    /// no region for a fill, a gradient, an image or a shadow to occupy.
    /// Giving it only a stroke entry point makes "a line is never filled"
    /// a property of this trait's own shape rather than a rule the
    /// renderer has to remember to follow.
    fn stroke_quad_line(&mut self, quad: &QuadPath, paint: Rgba8, width_px: f32, style: StrokeStyle);
    /// Paint `image` mapped onto `quad`'s true (possibly rotated/
    /// flipped) device-space parallelogram — the sub-rect `image.crop`
    /// (`a:srcRect`) selects of `image`'s own pixel bounds (the full
    /// `(0, 0)`..`(width, height)` rect when uncropped) maps onto
    /// `quad`'s own `[TL, TR, BR, BL]` corners via an affine transform
    /// (the same "3 corners fully determine a parallelogram map"
    /// technique [`quad_ellipse_transform`] already uses for the
    /// inscribed-ellipse case). An *out-of-bounds* crop window (any
    /// negative inset) paints with decal semantics: only the window's
    /// in-bounds sub-parallelogram is filled, the overhang past the
    /// source's own edges stays unpainted ([`image_decal_subquad`] —
    /// PowerPoint's own observed behavior, whatever sits behind the
    /// picture shows through). Never clipped to an ellipse-kind shape,
    /// regardless of `PathKind` — a picture shape marked
    /// `prstGeom="ellipse"` should route to
    /// [`Self::fill_quad_ellipse_image`] instead (`crate::render`'s own
    /// paint dispatch does this by `PathKind`, mirroring how it already
    /// picks between [`Self::fill_quad_gradient`]/
    /// [`Self::fill_quad_ellipse_gradient`]).
    fn fill_quad_image(&mut self, quad: &QuadPath, image: &ImagePaint);
    /// [`Self::fill_quad_image`]'s inscribed-ellipse sibling — same image
    /// sampling (the identical affine corner map), but clipped to the
    /// ellipse inscribed in `quad`'s own true parallelogram
    /// ([`Self::fill_quad_ellipse`]'s own clip path), the fill-category
    /// counterpart of [`Self::fill_quad_ellipse_gradient`]. Closes the
    /// "picture shape marked `prstGeom=\"ellipse\"` paints as a full
    /// rectangle" gap [`Self::fill_quad_image`]'s own doc comment names.
    /// **Scope note**: the negative-crop *decal* clipping
    /// [`Self::fill_quad_image`] performs (an out-of-bounds `a:srcRect`
    /// window's overhang left unpainted) is deliberately not applied to
    /// this ellipse variant yet — an out-of-bounds window here still
    /// paints the full inscribed ellipse, its overhang filled by the
    /// pattern's own `SpreadMode::Pad` edge clamp (a documented,
    /// narrower scope, same posture as the crop feature itself before
    /// decal landed).
    fn fill_quad_ellipse_image(&mut self, quad: &QuadPath, image: &ImagePaint);
    /// RN-REQ-19 glyph compositing — no-op (no `GlyphRun` nodes exist).
    fn blit_glyphs(&mut self);
    /// RN-REQ-20 clip-stack push (`true`) / pop (`false`) — no-op (no
    /// `Clip` nodes exist).
    fn set_clip(&mut self, active: bool);
    /// Finish and return the rendered buffer.
    fn end(&mut self) -> Result<RgbaBuf, RasterError>;
}

/// The `tiny-skia`-backed [`RasterBackend`] (App K B.1 "Raster" row,
/// RN-REQ-13): CPU only, analytic-coverage AA on, hinting off (N/A yet —
/// no glyphs), sRGB + premultiplied alpha internally, source-over only.
#[derive(Default)]
pub struct TinySkiaBackend {
    pixmap: Option<Pixmap>,
}

fn sk_paint(color: Rgba8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = true;
    paint
}

fn sk_rect(path: &RectPath) -> Option<Rect> {
    Rect::from_xywh(path.x, path.y, path.w, path.h)
}

/// `DashPattern` -> `tiny_skia::StrokeDash`: each of the preset's own
/// line-width multiples ([`DashPattern::multiples`]) scaled by the
/// shape's actual resolved `width_px` (already scale-`k`-aware by the
/// time it reaches here, same posture as every other stroke parameter in
/// this module) — `spec05.tex`'s own table gives the pattern "in
/// stroke-width multiples", not a fixed device length. Zero dash phase
/// (`spec05.tex`: "dash phase starts at path start" — this crate paints
/// no open subpaths yet, only closed quad/ellipse outlines, so there is
/// no independent phase to author). `None` for [`DashPattern::Solid`]
/// (no dash array — a plain continuous stroke) or on the degenerate
/// `width_px <= 0.0` case (`StrokeDash::new` itself rejects an all-zero
/// array, so this falls back to solid rather than panicking/erroring).
fn sk_dash(dash: DashPattern, width_px: f32) -> Option<StrokeDash> {
    let multiples = dash.multiples()?;
    let array: Vec<f32> = multiples.iter().map(|m| m * width_px).collect();
    StrokeDash::new(array, 0.0)
}

/// `StrokeStyle` -> `tiny_skia::Stroke`, miter limit fixed at 8.0
/// (`spec05.tex`'s own "miter limit 8.0 fixed" policy — not a per-shape
/// `a:miter@lim` read, so there is no limit parameter to thread through
/// here).
fn sk_stroke(width_px: f32, style: StrokeStyle) -> Stroke {
    Stroke {
        width: width_px,
        miter_limit: 8.0,
        line_cap: match style.cap {
            LineCap::Butt => tiny_skia::LineCap::Butt,
            LineCap::Round => tiny_skia::LineCap::Round,
            LineCap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match style.join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        },
        dash: sk_dash(style.dash, width_px),
    }
}

/// Device-px tolerance for "this resolved stroke width counts as a
/// PowerPoint-style hairline" (SPEC-05's own hairline-width rule — `a:ln`
/// present with `@w` absent, or absent entirely, resolves to 9525 EMU,
/// exactly 1px at `scale_fx` == 1.0 / `EMU_PER_PX_AT_SCALE_1`) for
/// [`snap_hairline_axis`]/[`snap_hairline_quad`] below. Every device-px
/// coordinate this crate paints is already an integer by the time it
/// reaches here (`xenon_layout::math::emu_to_px_scaled` rounds EMU -> px
/// once, at that one call site, before any of these f32s exist — this
/// workspace's single-rounding-site rule), so in practice a real
/// hairline's `width_px` is exactly `1.0`; this tolerance exists so a
/// future caller supplying a genuinely fractional device-px width (e.g. a
/// non-integer `scale_fx`) still qualifies, not to paper over float noise
/// today.
const HAIRLINE_WIDTH_EPSILON_PX: f32 = 0.05;

/// The sub-pixel displacement, in device pixels, between where this
/// engine places an anti-aliased edge and where PowerPoint's own
/// rasteriser places the same edge: `(+1/16, +1/8)`.
///
/// **This is a measurement, not a tuning knob.** PowerPoint's 1280x720
/// PNG export of the fidelity corpus was fitted, by least squares over
/// every partially covered pixel, with the exact analytic area coverage
/// of an ellipse whose centre and semi-axes were free parameters. Three
/// independent ellipses in two different fixtures — all of them
/// *un-rotated*, so both engines agree on the whole-pixel snapped box
/// they are inscribed in — give the offset of PowerPoint's fitted centre
/// from that box's centre:
///
/// | fixture | shape | `dx` | `dy` |
/// |---|---|---|---|
/// | `gslides_003` s1 | circle, r = 84 | +0.068 | +0.130 |
/// | `gslides_010` s1 | ellipse, 63 x 47.5, at x = 115 | +0.069 | +0.131 |
/// | `gslides_010` s1 | the same ellipse, at x = 640 | +0.069 | +0.131 |
///
/// The two `gslides_010` ellipses are 525 px apart, and the offset does
/// not vary between them, so this is a fixed rasteriser bias and not a
/// scale error or a slide-origin error. Sweeping the constant against
/// the whole 20-comparison score independently bottoms out at the same
/// place: `dy` = 1/8 beats both 3/32 and 5/32, and `dx` = 1/16 beats
/// 1/32 and 1/8.
///
/// **Why those two particular values are the ones to expect.** The same
/// exports show PowerPoint quantising coverage to exactly 33 levels —
/// `k/32` for `k` in `0..=32` — so it resolves each device pixel with 32
/// samples. An 8-across-by-4-down sample grid is the arrangement whose
/// pitch is 1/8 horizontally and 1/4 vertically, and a grid addressed by
/// sub-cell *corner* rather than sub-cell *centre* reports every edge
/// half a pitch late: `(+1/16, +1/8)`. That reading explains the
/// otherwise odd 2:1 anisotropy — no translation of the geometry would
/// produce a `dy` that is exactly twice `dx` — but it is corroboration,
/// not the basis for the constant. The fitted displacement above is.
///
/// **Where it is applied, and where it deliberately is not.** Real
/// PowerPoint snaps an *axis-aligned straight* edge to whole device
/// pixels, which cancels this bias outright: `gslides_009` s1's
/// `roundRect` has true device edges at `x = 52.4934 .. 304.4620`,
/// `y = 73.4908 .. 325.4595`, and PowerPoint paints columns 52..=303 and
/// rows 73..=324 solid with no anti-aliased edge on any of the four
/// sides — while the *rounded corners* of that very same shape are
/// displaced. So the bias goes on curved geometry
/// ([`curve_aa_bias`]) and on quads that are not axis-aligned
/// (`crate::render::device_quad_f32`, where nothing is snapped to cancel
/// it), and never on a snapped straight edge.
pub(crate) const PP_AA_BIAS: (f32, f32) = (1.0 / 16.0, 1.0 / 8.0);

/// Device-px tolerance for "this [`QuadPath`] corner sits at the box's
/// own axis extreme" — [`snap_hairline_quad`]'s own axis-alignment gate.
/// Deliberately much tighter than [`HAIRLINE_WIDTH_EPSILON_PX`]: this one
/// only needs to absorb float round-trip noise, not model a real
/// tolerance band.
const AXIS_ALIGN_EPSILON_PX: f32 = 0.01;

/// Snap a device-pixel coordinate to the center of the pixel row/column it
/// falls in (`[n, n+1)` half-open convention, the same convention
/// `xenon_layout::math::emu_to_px_scaled`'s own EMU -> px rounding already
/// commits this crate to elsewhere): `100.0` (exactly on the row-99/
/// row-100 boundary) and `100.7` (already inside row 100) both snap to
/// `100.5`, row 100's own center.
fn hairline_pixel_center(v: f32) -> f32 {
    v.floor() + 0.5
}

/// Root cause + fix, in one place (root-caused via real-PowerPoint
/// COM-automation pixel comparison against `Test_Examples/pptx/
/// poi_shapes.pptx`'s "Straight Connector 5"/"Straight Arrow Connector
/// 7"): a **hairline** (`width_px` within [`HAIRLINE_WIDTH_EPSILON_PX`] of
/// `1.0`) stroke whose centerline lands on, or near, an integer
/// device-pixel boundary gets its coverage split across the two
/// neighboring pixel rows/columns by tiny-skia's own unconditional
/// analytic-coverage AA (`sk_paint`'s `anti_alias = true`, deliberately
/// left on, never disabled — see this function's own last paragraph) —
/// roughly half-opacity diluted color on each row instead of PowerPoint's
/// own crisp, fully-opaque single row.
///
/// `min`/`max` snap independently, not as a single shared centerline, so
/// the same call also crisps an ordinary (non-degenerate) shape's
/// hairline rectangle *border* on both edges, not only a fully-collapsed
/// zero-height/zero-width `p:cxnSp` "line" connector's box
/// (`xenon_layout::scene::ResolvedShape::device_corners` on a `cy="0"`/
/// `cx="0"` connector: both edges of the collapsed axis already coincide,
/// so `min == max` here and both snap to the identical center — the same
/// outcome as snapping "the" centerline once, reached without a separate
/// degenerate-vs-real-rectangle branch).
///
/// A non-hairline width returns `(min, max)` completely unchanged —
/// AA-diluted edges on a 2px+ (or sub-1px) stroke are not this bug (a
/// real PowerPoint hairline is exactly 1px; anything wider/narrower
/// already paints more, or less, than one row/column's worth of coverage
/// by design, so there is no single row to snap onto). Snapping
/// *geometry* onto the pixel grid, rather than disabling `anti_alias`, is
/// deliberate: `sk_paint`'s AA stays on for every stroke, hairline or
/// not — a coordinate already exactly on the pixel grid analytically
/// covers 100% of the row inside and 0% outside, so there is nothing left
/// for AA to blend there, while a genuinely diagonal edge (this function's
/// only two callers, [`TinySkiaBackend::stroke_shape`]/[`RasterBackend::
/// stroke_quad`]'s own impl, only ever pass an *axis-aligned* box's own
/// min/max — never a diagonal edge's coordinates) keeps its normal AA
/// completely unconditionally, exactly this bug's own stated scope
/// boundary.
fn snap_hairline_axis(min: f32, max: f32, width_px: f32) -> (f32, f32) {
    if (width_px - 1.0).abs() > HAIRLINE_WIDTH_EPSILON_PX {
        return (min, max);
    }
    (hairline_pixel_center(min), hairline_pixel_center(max))
}

/// [`snap_hairline_axis`] applied to a whole [`QuadPath`], gated on the
/// quad actually *being* an axis-aligned box first: every corner's `x`
/// must sit at the box's own `min_x` or `max_x` (same for `y`) within
/// [`AXIS_ALIGN_EPSILON_PX`] — a rotated/diagonal quad (any corner
/// strictly between the box's own extremes on either axis) returns `*quad`
/// completely unchanged, this bug's own explicit scope boundary ("only
/// exact-hairline axis-aligned-ish strokes need snapping consideration —
/// diagonal strokes and curves should remain anti-aliased normally").
/// Covers both a real (non-degenerate) rectangle's outline and a
/// `p:cxnSp` "line" connector's fully collapsed zero-height/zero-width
/// box alike (`xenon_layout::scene::ResolvedShape::device_corners`'s own
/// representation for a `cy="0"`/`cx="0"` connector) — both are axis-
/// aligned boxes by this check's own definition, degenerate or not.
fn snap_hairline_quad(quad: &QuadPath, width_px: f32) -> QuadPath {
    let xs = quad.corners.map(|(x, _)| x);
    let ys = quad.corners.map(|(_, y)| y);
    let min_x = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let max_x = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let min_y = ys.iter().copied().fold(f32::INFINITY, f32::min);
    let max_y = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let axis_aligned = quad.corners.iter().all(|&(x, y)| {
        ((x - min_x).abs() <= AXIS_ALIGN_EPSILON_PX || (x - max_x).abs() <= AXIS_ALIGN_EPSILON_PX)
            && ((y - min_y).abs() <= AXIS_ALIGN_EPSILON_PX
                || (y - max_y).abs() <= AXIS_ALIGN_EPSILON_PX)
    });
    if !axis_aligned {
        return *quad;
    }
    let (snapped_min_x, snapped_max_x) = snap_hairline_axis(min_x, max_x, width_px);
    let (snapped_min_y, snapped_max_y) = snap_hairline_axis(min_y, max_y, width_px);
    if snapped_min_x == min_x
        && snapped_max_x == max_x
        && snapped_min_y == min_y
        && snapped_max_y == max_y
    {
        return *quad; // not a hairline width -- `snap_hairline_axis`'s own no-op case
    }
    let pick = |v: f32, lo: f32, hi: f32, snapped_lo: f32, snapped_hi: f32| {
        if (v - lo).abs() <= (v - hi).abs() {
            snapped_lo
        } else {
            snapped_hi
        }
    };
    let corners = quad.corners.map(|(x, y)| {
        (
            pick(x, min_x, max_x, snapped_min_x, snapped_max_x),
            pick(y, min_y, max_y, snapped_min_y, snapped_max_y),
        )
    });
    QuadPath { corners }
}

impl TinySkiaBackend {
    /// Shared fill body for [`RasterBackend::fill_path`]: an axis-aligned
    /// rectangle from `path`'s bounds.
    fn fill_shape(&mut self, path: &RectPath, paint: Rgba8) {
        let (Some(pixmap), Some(rect)) = (self.pixmap.as_mut(), sk_rect(path)) else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(sk_path) = pb.finish() {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// Shared stroke body for [`RasterBackend::stroke_path`]; see
    /// [`Self::fill_shape`]. `rect` (always axis-aligned, by [`RectPath`]'s
    /// own construction) runs through [`snap_hairline_axis`] on both axes
    /// before painting — a no-op unless `width_px` is a real hairline (see
    /// that function's own doc comment for the full account); falls back
    /// to the unsnapped `rect` if the snapped edges ever collapse into an
    /// invalid `left > right`/`top > bottom` box (`Rect::from_ltrb`
    /// returning `None` — only reachable for an already-degenerate, less
    /// than one device-px-wide input `rect`, not the normal case).
    fn stroke_shape(&mut self, path: &RectPath, paint: Rgba8, width_px: f32) {
        let (Some(pixmap), Some(rect)) = (self.pixmap.as_mut(), sk_rect(path)) else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = Stroke {
            width: width_px,
            ..Stroke::default()
        };
        let (snapped_left, snapped_right) = snap_hairline_axis(rect.left(), rect.right(), width_px);
        let (snapped_top, snapped_bottom) = snap_hairline_axis(rect.top(), rect.bottom(), width_px);
        let snapped_rect =
            Rect::from_ltrb(snapped_left, snapped_top, snapped_right, snapped_bottom)
                .unwrap_or(rect);
        let mut pb = PathBuilder::new();
        pb.push_rect(snapped_rect);
        if let Some(sk_path) = pb.finish() {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }
}

/// Build a closed polygon path visiting `quad`'s four corners in order.
fn quad_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = quad.corners;
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.line_to(x2, y2);
    pb.line_to(x3, y3);
    pb.close();
    pb.finish()
}

/// [`GlyphPath`] -> `tiny_skia::Path`: a direct, one-to-one command
/// replay (`MoveTo`/`LineTo`/`QuadTo`/`CurveTo`/`Close` all have an exact
/// `PathBuilder` counterpart) — `None` on an empty/degenerate path
/// (e.g. a space character's glyph, which legitimately has zero contours;
/// `tiny_skia::PathBuilder::finish` itself returns `None` for that case).
fn glyph_sk_path(path: &GlyphPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for cmd in &path.commands {
        match *cmd {
            GlyphPathCommand::MoveTo(x, y) => pb.move_to(x, y),
            GlyphPathCommand::LineTo(x, y) => pb.line_to(x, y),
            GlyphPathCommand::QuadTo(cx, cy, x, y) => pb.quad_to(cx, cy, x, y),
            GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                pb.cubic_to(cx0, cy0, cx1, cy1, x, y);
            }
            GlyphPathCommand::Close => pb.close(),
        }
    }
    pb.finish()
}

/// The affine map from the unit circle's local frame (`[-1,1]^2`, origin
/// centered) to `quad`'s true device-space parallelogram: local `(-1,-1)
/// -> corners[0]` (top-left), `(1,-1) -> corners[1]` (top-right), `(-1,1)
/// -> corners[3]` (bottom-left) — the fourth corner (`corners[2]`,
/// bottom-right) is implied by affine-ness, same as every other
/// quadrilateral this crate builds (RN-REQ-16's corners always come from
/// a true affine transform, never an independently-authored fourth
/// point). Matches this project's own `Affine2Fx` convention exactly:
/// `Transform::from_row(sx, ky, kx, sy, tx, ty)` maps `x' = sx*x + kx*y +
/// tx`, `y' = ky*x + sy*y + ty` — the same `(a, b, c, d, e, f)` shape.
fn quad_ellipse_transform(quad: &QuadPath) -> Transform {
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let (ax, ay) = ((trx - tlx) / 2.0, (try_ - tly) / 2.0);
    let (cx, cy) = ((blx - tlx) / 2.0, (bly - tly) / 2.0);
    let (ex, ey) = (tlx + ax + cx, tly + ay + cy);
    Transform::from_row(ax, ay, cx, cy, ex, ey)
}

/// Vertex count of [`unit_circle_polyline`], and with it the accuracy of
/// every ellipse and ellipse-clip this backend paints.
///
/// A regular inscribed `n`-gon departs from its circle by at most the
/// sagitta `r * (1 - cos(pi / n))`. At 256 that is `r * 7.53e-5`: under
/// **0.05 px** even for a 640 px-radius ellipse (one that spans a whole
/// 1280 px slide), and under 0.007 px at the ~84 px radii the fidelity
/// corpus actually uses. Both are comfortably inside tiny-skia's own
/// 1/4-device-pixel edge quantum (see [`unit_circle_polyline`]'s note),
/// so raising this further cannot change a single painted pixel.
const ELLIPSE_POLYLINE_VERTS: usize = 256;

/// The unit circle as an explicit closed polyline, scaled so the polygon
/// encloses **exactly** the circle's own area (`pi`).
///
/// **Why an explicit polyline rather than `PathBuilder::push_oval`.**
/// `push_oval` emits four conics of weight `sqrt(2)/2` — an exact
/// rational-quadratic circle — but tiny-skia does not rasterise conics.
/// It converts each to quads via `Conic::compute_quad_pow2` against a
/// fixed **0.25 px** tolerance and then walks those quads with a
/// coarse fixed-point forward-difference stepper. The result is a
/// radius error that is neither small nor monotone in the radius,
/// because the quad count jumps in powers of two. Measured directly
/// against the analytic area, filling `push_oval` at radius `r` and
/// solving `sqrt(area / pi) - r`:
///
/// | `r` | 84 | 63 | 47.5 | 42 | 21 |
/// |---|---|---|---|---|---|
/// | radius error (px) | +0.074 | +0.054 | +0.043 | −0.063 | −0.033 |
///
/// Those are up to 95% of the ~0.078-coverage step that separates a
/// matching pixel from a differing one in the fidelity score, and they
/// showed up as exactly that: the corpus's ellipses disagreed with
/// PowerPoint along whole arcs. Feeding tiny-skia line segments instead
/// bypasses both approximation stages — the same probe reports a radius
/// error of +0.002 px or better at every one of those radii, i.e. the
/// scan converter itself was never the problem.
///
/// **Why the area rescale.** An inscribed polygon is strictly inside its
/// circle, so it under-covers by a predictable amount. Multiplying every
/// vertex by `sqrt(pi / polygon_area)` moves the polygon to straddle the
/// circle instead, which zeroes the systematic bias rather than merely
/// shrinking it; at [`ELLIPSE_POLYLINE_VERTS`] the factor is
/// `1 + 1.0e-5`, far below the vertex sagitta it corrects for.
///
/// **Determinism (DET-REQ-3).** The vertices come from repeated
/// midpoint-normalisation of the four axis points, so every value is
/// produced by IEEE-754 addition, multiplication, division and
/// `sqrt` — all four correctly rounded and therefore bit-identical on
/// every target. No trigonometric function is called anywhere here; a
/// platform math library would put the whole table (and so every
/// painted ellipse) at the mercy of libm's per-platform accuracy.
fn unit_circle_polyline() -> [(f32, f32); ELLIPSE_POLYLINE_VERTS] {
    let n = ELLIPSE_POLYLINE_VERTS;
    let mut p = [(0.0f64, 0.0f64); ELLIPSE_POLYLINE_VERTS];
    p[0] = (1.0, 0.0);
    p[n / 4] = (0.0, 1.0);
    p[n / 2] = (-1.0, 0.0);
    p[3 * n / 4] = (0.0, -1.0);
    let mut stride = n / 4;
    while stride > 1 {
        let half = stride / 2;
        let mut i = 0;
        while i < n {
            let (ax, ay) = p[i];
            let (bx, by) = p[(i + stride) % n];
            let (mx, my) = (ax + bx, ay + by);
            let len = (mx * mx + my * my).sqrt();
            // `len` is >= sqrt(2) for every subdivision this loop
            // performs (the two endpoints are never antipodal), so the
            // division can neither divide by zero nor overflow.
            p[i + half] = (mx / len, my / len);
            i += stride;
        }
        stride = half;
    }
    // Shoelace, then the area-preserving rescale described above.
    let mut twice_area = 0.0f64;
    for i in 0..n {
        let (ax, ay) = p[i];
        let (bx, by) = p[(i + 1) % n];
        twice_area += ax * by - bx * ay;
    }
    let k = (core::f64::consts::PI / (0.5 * twice_area)).sqrt();
    let mut out = [(0.0f32, 0.0f32); ELLIPSE_POLYLINE_VERTS];
    for (o, &(x, y)) in out.iter_mut().zip(p.iter()) {
        #[allow(clippy::cast_possible_truncation)]
        {
            *o = ((x * k) as f32, (y * k) as f32);
        }
    }
    out
}

/// True when `quad`'s four device corners form an axis-aligned rectangle
/// — the same predicate [`snap_hairline_quad`] uses, and the same one
/// `crate::render::device_quad_f32` evaluates one layer up on the
/// untouched integer EMU originals. A quad that passes here reached this
/// backend with its edges already snapped to whole device pixels; one
/// that fails arrived with true sub-pixel corners.
fn quad_is_axis_aligned(quad: &QuadPath) -> bool {
    let (mut lo_x, mut hi_x) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut lo_y, mut hi_y) = (f32::INFINITY, f32::NEG_INFINITY);
    for &(x, y) in &quad.corners {
        lo_x = lo_x.min(x);
        hi_x = hi_x.max(x);
        lo_y = lo_y.min(y);
        hi_y = hi_y.max(y);
    }
    quad.corners
        .iter()
        .all(|&(x, y)| (x == lo_x || x == hi_x) && (y == lo_y || y == hi_y))
}

/// [`PP_AA_BIAS`] as it applies to *curved* geometry on an
/// already-snapped, axis-aligned quad — `(0.0, 0.0)` on any other quad.
///
/// A rotated quad reaches this backend already carrying the bias in its
/// corners (`crate::render::device_quad_f32` folds it in there, because
/// that is also where the corners stop being whole-pixel snapped), so
/// re-adding it here would double it. An axis-aligned quad keeps its
/// snapped integer corners, and the bias belongs on the curve alone —
/// which is exactly what PowerPoint does, see [`PP_AA_BIAS`].
fn curve_aa_bias(quad: &QuadPath) -> (f32, f32) {
    if quad_is_axis_aligned(quad) {
        PP_AA_BIAS
    } else {
        (0.0, 0.0)
    }
}

/// The ellipse inscribed in `quad`'s true parallelogram: the
/// [`unit_circle_polyline`] mapped through [`quad_ellipse_transform`],
/// displaced by [`curve_aa_bias`].
///
/// An affine map sends line segments to line segments exactly, so the
/// mapped polyline inscribes the true (possibly rotated, possibly
/// non-uniformly scaled) ellipse to the same relative accuracy the unit
/// table already has — the same affine-invariance argument
/// [`quad_polygon_path`] relies on, and the reason the table can be
/// built once in local space rather than per ellipse in device space.
/// The vertices are transformed into device space *before*
/// filling/stroking (rather than passing the transform to
/// `fill_path`/`stroke_path` directly), so a hairline `width_px` stroke
/// stays a constant device-pixel width regardless of the quad's aspect
/// ratio — the same posture [`quad_path`]'s already-device-space corners
/// give `fill_quad`/`stroke_quad`.
fn quad_ellipse_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let transform = quad_ellipse_transform(quad);
    let (bx, by) = curve_aa_bias(quad);
    let mut pb = PathBuilder::new();
    for (i, &(lx, ly)) in unit_circle_polyline().iter().enumerate() {
        let (x, y) = map_point(transform, lx, ly);
        if i == 0 {
            pb.move_to(x + bx, y + by);
        } else {
            pb.line_to(x + bx, y + by);
        }
    }
    pb.close();
    pb.finish()
}

/// A closed straight-edge polygon inscribed in `quad`'s true
/// parallelogram: `local_points` (`crate::scene::PathKind`'s shared
/// centered `[-1,1]^2` local frame — the *same* frame/transform
/// [`quad_ellipse_path`] uses) mapped through [`quad_ellipse_transform`]
/// and connected in order. Unlike the ellipse case this needs no curve
/// fitting at all — an affine map sends straight line segments to
/// straight line segments exactly, so this is exact for the identical
/// reason [`quad_ellipse_path`]'s Bezier control-point mapping is exact
/// (affine-invariance), just without even needing a curve representation.
/// `None` if `local_points` has fewer than 3 vertices (nothing to
/// fill/stroke) or the finished path is otherwise degenerate.
fn quad_polygon_path(quad: &QuadPath, local_points: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let (&(x0, y0), rest) = local_points.split_first()?;
    if rest.len() < 2 {
        return None; // fewer than 3 vertices total
    }
    let transform = quad_ellipse_transform(quad);
    let mut pb = PathBuilder::new();
    let (dx0, dy0) = map_point(transform, x0, y0);
    pb.move_to(dx0, dy0);
    for &(lx, ly) in rest {
        let (dx, dy) = map_point(transform, lx, ly);
        pb.line_to(dx, dy);
    }
    pb.close();
    pb.finish()
}

/// The single open segment `crate::scene::PathKind::Line` describes,
/// inscribed in `quad`'s true parallelogram: local `(-1, -1)` to `(1, 1)`
/// mapped through the same [`quad_ellipse_transform`] every other local-
/// frame path here uses, which is exactly `quad`'s own top-left and
/// bottom-right corners.
///
/// Deliberately **not** closed — `close()` on a two-point path would fold
/// the segment back over itself, which changes nothing for a butt cap but
/// turns the two end caps into joins, so an open path is what actually
/// reproduces PowerPoint's line ends. This is also why `line` cannot go
/// through [`quad_polygon_path`], which closes what it builds (and would
/// reject a two-point list outright).
///
/// Because the endpoints come straight from `quad`, `flipH`/`flipV` need
/// no handling here: `xenon_layout` has already folded them into the
/// corners, so a flipped shape's "top-left" genuinely is the corner the
/// flip moved there. `None` on a degenerate (zero-length) or non-finite
/// segment — nothing to stroke — never a panic (REL-REQ-5).
///
/// Callers pass an *already*-[`snap_hairline_quad`]ped quad, exactly as
/// [`RasterBackend::stroke_quad`] does. That matters specifically here:
/// [`snap_hairline_quad`]'s own doc comment calls out the fully-collapsed
/// zero-height `p:cxnSp` connector box as a case it deliberately covers,
/// and every `line` in the audited corpus is precisely that (a horizontal
/// connector with `cy="0"`). Skipping the snap on the way to this path
/// would have un-fixed an earlier round's pixel-grid work for the one
/// shape of this preset that actually appears on the measured slides.
fn quad_line_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let transform = quad_ellipse_transform(quad);
    let (x0, y0) = map_point(transform, -1.0, -1.0);
    let (x1, y1) = map_point(transform, 1.0, 1.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.finish()
}

/// Cubic-Bezier circle-approximation constant `k = 4/3 * (√2 − 1)` — the
/// control-point offset (as a fraction of the radius) that makes one
/// cubic Bezier match a 90° circular arc. Standard, and the same constant
/// `tiny_skia::PathBuilder::push_oval` uses internally for
/// [`quad_ellipse_path`]'s own four quadrants, so `roundRect`'s corners
/// and `ellipse`'s outline are approximated to identical fidelity rather
/// than by two different rules. Peak radial error is ~0.027% of the
/// radius — under a tenth of a pixel for any corner radius below ~370px,
/// i.e. smaller than the antialiasing footprint at every size this engine
/// renders. (Exact value `0.5522847498...`; the literal below is that
/// rounded to the nearest `f32`, which is all an `f32` constant can
/// carry — spelled at `f32` precision rather than with trailing digits
/// the type would silently discard.)
const ARC_KAPPA: f32 = 0.552_284_8;

/// The rounded rectangle (`crate::scene::PathKind::RoundRect`) inscribed
/// in `quad`'s true parallelogram: four quarter-circle corner arcs of
/// radius `r = min(w, h) * clamp(adj, 0, 50000) / 100000` joined by the
/// four straight edge segments between them, built in the same shared
/// centered `[-1,1]^2` local frame as [`quad_polygon_path`] and mapped
/// through the same [`quad_ellipse_transform`].
///
/// **Why the corners are built as quarter *ellipses* in local space.**
/// `roundRect`'s radius is a single circular radius in the shape's own
/// un-rotated frame, but the shared local frame maps `[-1,1]` onto the
/// shape's width on one axis and its height on the other — two different
/// scale factors whenever the shape is not square. A circle of radius `r`
/// in shape space is therefore an ellipse with semi-axes `2r/w` and
/// `2r/h` in local space, so the two are computed separately (`fx`/`fy`)
/// instead of sharing one number. Building it this way makes the result
/// exact at *every* aspect ratio rather than only at 1:1 — and because
/// cubic Beziers are affine-invariant (the image of a Bezier under an
/// affine map is exactly the Bezier of the mapped control points, the
/// same property [`quad_ellipse_path`]'s own doc comment relies on), the
/// subsequent map onto a rotated/flipped `quad` introduces no error of
/// its own either. The only approximation anywhere in this path is
/// [`ARC_KAPPA`]'s quarter-arc Bezier fit, quantified in its own doc
/// comment.
///
/// `w`/`h` are recovered from `quad`'s own device-space edge lengths
/// (`|TR − TL|` and `|BL − TL|`), the same technique
/// [`glyph_frame_transform`]'s pen-space sibling already uses — rotation
/// preserves lengths, so these are the shape's true un-rotated box size.
/// Note they are post-`round_emu` device pixels, so `min(w, h)` can
/// differ from the EMU-exact shorter side by a sub-pixel rounding
/// remainder on a shape whose two sides are within one pixel of equal;
/// that shifts the radius by well under half a pixel and never changes
/// which geometry is painted.
///
/// `None` on a degenerate quad (zero width or height — nothing to
/// inscribe) or an otherwise-empty finished path; never panics on any
/// `adj`, including negative or `i32::MIN` (REL-REQ-5 — the clamp is
/// applied before any arithmetic).
fn quad_round_rect_path(quad: &QuadPath, adj: i32) -> Option<tiny_skia::Path> {
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let w = (trx - tlx).hypot(try_ - tly);
    let h = (blx - tlx).hypot(bly - tly);
    // Positive *and* finite: a NaN or infinite edge length (only
    // reachable from a corrupt upstream quad, but this crate never
    // assumes that away) would otherwise propagate into every control
    // point below and produce an unpaintable path rather than a clean
    // "nothing to inscribe" (REL-REQ-5).
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    // `pin 0 adj 50000`, the preset's own guard — applied first so no
    // hostile `adj` ever reaches the arithmetic below.
    let a = f64::from(adj.clamp(0, crate::scene::ROUND_RECT_MAX_ADJ)) / 100_000.0;
    #[allow(clippy::cast_possible_truncation)]
    let r = w.min(h) * (a as f32);
    // Local-frame semi-axes: `[-1,1]` spans `w` on the x axis and `h` on
    // the y axis, hence the factor of 2. Both land in `0..=1` because
    // `r <= 0.5 * min(w, h)`.
    let (fx, fy) = (2.0 * r / w, 2.0 * r / h);
    let transform = quad_ellipse_transform(quad);
    // Every point below is authored in the local frame and mapped
    // immediately, so control points reach tiny-skia already in device
    // space — the same posture `quad_ellipse_path` uses to keep a
    // hairline stroke a constant device width regardless of aspect ratio.
    // PowerPoint snaps this shape's axis-aligned *straight* edges to the
    // pixel grid, which cancels [`PP_AA_BIAS`] on them, but not its
    // corner arcs — measured on `gslides_009` s1, whose four sides land
    // on exact integer columns/rows in PowerPoint's own export while all
    // four of its corners are displaced. So the arcs move and the sides
    // do not, which constrains how the bias may be applied here:
    //
    // - `ma` — an arc's two interior control points, which lie off every
    //   straight edge and so take the whole bias. (Every point in this
    //   function goes through one of these three; on a rotated quad all
    //   three collapse back to the plain `map_point` they wrap.)
    // - `mh`/`mv` — an arc's two *endpoints*. Each is also the end of a
    //   straight side, so it may only move *along* that side: the bias's
    //   x component on a horizontal side (`mh`), its y component on a
    //   vertical one (`mv`). That keeps all four sides exactly on the
    //   snapped rectangle — moving an endpoint off its own side would
    //   un-snap the very edge PowerPoint snaps — while still giving each
    //   arc the same displacement in the direction it is free to take it.
    //
    // The component split is decided in *device* space, after the map, so
    // a `flipH`/`flipV` quad (whose local x axis points the other way)
    // still biases toward +x/+y rather than away from it.
    //
    // [`curve_aa_bias`] returns `(0, 0)` for a rotated quad, whose
    // corners already carry the bias from `crate::render::
    // device_quad_f32`; there, nothing is snapped and the whole shape
    // moves together.
    let (aox, aoy) = curve_aa_bias(quad);
    let ma = |lx: f32, ly: f32| {
        let (x, y) = map_point(transform, lx, ly);
        (x + aox, y + aoy)
    };
    let mh = |lx: f32, ly: f32| {
        let (x, y) = map_point(transform, lx, ly);
        (x + aox, y)
    };
    let mv = |lx: f32, ly: f32| {
        let (x, y) = map_point(transform, lx, ly);
        (x, y + aoy)
    };
    let (kx, ky) = (ARC_KAPPA * fx, ARC_KAPPA * fy);
    let (l, t, rr, b) = (-1.0_f32, -1.0_f32, 1.0_f32, 1.0_f32);
    let mut pb = PathBuilder::new();
    let (p0x, p0y) = mh(l + fx, t);
    pb.move_to(p0x, p0y);
    // Top edge, then the top-right corner arc (tangent `+x` leaving the
    // top edge, `+y` entering the right edge).
    let (p1x, p1y) = mh(rr - fx, t);
    pb.line_to(p1x, p1y);
    let (c1x, c1y) = ma(rr - fx + kx, t);
    let (c2x, c2y) = ma(rr, t + fy - ky);
    let (p2x, p2y) = mv(rr, t + fy);
    pb.cubic_to(c1x, c1y, c2x, c2y, p2x, p2y);
    // Right edge, then the bottom-right corner arc.
    let (p3x, p3y) = mv(rr, b - fy);
    pb.line_to(p3x, p3y);
    let (c3x, c3y) = ma(rr, b - fy + ky);
    let (c4x, c4y) = ma(rr - fx + kx, b);
    let (p4x, p4y) = mh(rr - fx, b);
    pb.cubic_to(c3x, c3y, c4x, c4y, p4x, p4y);
    // Bottom edge, then the bottom-left corner arc.
    let (p5x, p5y) = mh(l + fx, b);
    pb.line_to(p5x, p5y);
    let (c5x, c5y) = ma(l + fx - kx, b);
    let (c6x, c6y) = ma(l, b - fy + ky);
    let (p6x, p6y) = mv(l, b - fy);
    pb.cubic_to(c5x, c5y, c6x, c6y, p6x, p6y);
    // Left edge, then the top-left corner arc, closing back onto `p0`.
    let (p7x, p7y) = mv(l, t + fy);
    pb.line_to(p7x, p7y);
    let (c7x, c7y) = ma(l, t + fy - ky);
    let (c8x, c8y) = ma(l + fx - kx, t);
    pb.cubic_to(c7x, c7y, c8x, c8y, p0x, p0y);
    pb.close();
    pb.finish()
}

/// The affine map from an image's own local pixel-index frame (`(0, 0)`
/// at its own top-left, `(width, height)` at its own bottom-right, +y
/// down — ordinary raster/device-space convention, no y-flip needed
/// unlike [`glyph_sk_path`]'s font-outline case) to `quad`'s true
/// device-space parallelogram: local `(0, 0) -> corners[0]` (top-left),
/// `(width, 0) -> corners[1]` (top-right), `(0, height) -> corners[3]`
/// (bottom-left) — the exact same "3 corners fully determine a
/// parallelogram map, 4th is implied" technique
/// [`quad_ellipse_transform`] already uses, just with the image's own
/// width/height as the unit basis instead of a centered unit circle's
/// half-extents. `None` when `width`/`height` is zero (a degenerate
/// image with nothing to map).
fn quad_image_transform(quad: &QuadPath, width: f32, height: f32) -> Option<Transform> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let sx = (trx - tlx) / width;
    let ky = (try_ - tly) / width;
    let kx = (blx - tlx) / height;
    let sy = (bly - tly) / height;
    Some(Transform::from_row(sx, ky, kx, sy, tlx, tly))
}

/// The affine map from a glyph run's own shape-local, **un-rotated**
/// pen-space frame — `(0, 0)` at the shape's own un-rotated top-left
/// corner, `+x` along the shape's own un-rotated width axis, `+y` along
/// its own un-rotated height axis, both already expressed in device px
/// at the caller's own render scale, exactly the frame every
/// `pen_x`/`baseline_y` quantity in [`crate::render::paint_glyph_run`]
/// already computes in — onto `quad`'s own true, possibly rotated/
/// flipped device-space parallelogram (RN-REQ-16). This is
/// [`quad_image_transform`]'s identical "3 corners fully determine a
/// parallelogram map" technique, with one difference: an image supplies
/// its own local width/height (a property of the decoded pixel buffer,
/// unrelated to `quad`'s own size), but a glyph run's local pen-space
/// frame has no independent size of its own — its implied width/height
/// **is** the shape's own un-rotated box size, which is recoverable
/// directly from `quad`'s own edge lengths since rotation preserves
/// length (`quad`'s `TL`-`TR` edge is exactly the shape's real
/// un-rotated width in device px, whatever its rotation; likewise
/// `TL`-`BL` for height). `None` on a degenerate (zero-width or
/// zero-height) quad, the same "nothing to paint" case
/// [`quad_image_transform`] already returns `None` for.
fn glyph_frame_transform(quad: &QuadPath) -> Option<Transform> {
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let width = (trx - tlx).hypot(try_ - tly);
    let height = (blx - tlx).hypot(bly - tly);
    quad_image_transform(quad, width, height)
}

/// Map one point through `transform` — a thin wrapper around
/// `Transform::map_point`'s own in-place `&mut Point` signature, adapted
/// to this module's own plain `(f32, f32)` tuple convention so callers
/// never need to import `tiny_skia::Point` themselves.
fn map_point(transform: Transform, x: f32, y: f32) -> (f32, f32) {
    let mut p = Point::from_xy(x, y);
    transform.map_point(&mut p);
    (p.x, p.y)
}

/// [`transform_glyph_path_into_quad`]/[`quad_from_local_rect`]'s shared
/// degenerate-case posture: `None` propagates outward rather than ever
/// silently falling back to painting at the wrong (untransformed)
/// position — RN-REQ-16/REL-REQ-5's "never fabricate a plausible-but-
/// wrong answer" rule applied to this new rotation-aware text path the
/// same way every other `quad`-based paint primitive in this module
/// already applies it.
///
/// Map one glyph outline, expressed in [`glyph_frame_transform`]'s own
/// local pen-space frame (exactly what [`crate::glyph::glyph_path_at`]
/// produces when a caller passes local pen coordinates — not actual
/// device coordinates — as its own `origin_x`/`origin_y`), onto `quad`'s
/// true device-space parallelogram: every `MoveTo`/`LineTo`/`QuadTo`/
/// `CurveTo` control point is individually remapped (`Close` carries no
/// coordinates, so it passes through unchanged) — the same "cubic
/// Beziers are affine-invariant, so mapping control points is exact, not
/// an approximation" reasoning [`quad_ellipse_path`]'s own doc comment
/// already states for its own affine-mapped oval. An axis-aligned `quad`
/// (no rotation anywhere in the shape's own ancestor chain) makes this
/// mapping the identity-plus-translation `quad_image_transform` itself
/// degrades to in that case, so this renders byte-identical to the old
/// direct-device-coordinate scheme whenever nothing is actually rotated.
pub(crate) fn transform_glyph_path_into_quad(
    quad: &QuadPath,
    path: &GlyphPath,
) -> Option<GlyphPath> {
    let transform = glyph_frame_transform(quad)?;
    let commands = path
        .commands
        .iter()
        .map(|cmd| match *cmd {
            GlyphPathCommand::MoveTo(x, y) => {
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::MoveTo(x, y)
            }
            GlyphPathCommand::LineTo(x, y) => {
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::LineTo(x, y)
            }
            GlyphPathCommand::QuadTo(cx, cy, x, y) => {
                let (cx, cy) = map_point(transform, cx, cy);
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::QuadTo(cx, cy, x, y)
            }
            GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                let (cx0, cy0) = map_point(transform, cx0, cy0);
                let (cx1, cy1) = map_point(transform, cx1, cy1);
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y)
            }
            GlyphPathCommand::Close => GlyphPathCommand::Close,
        })
        .collect();
    Some(GlyphPath { commands })
}

/// [`transform_glyph_path_into_quad`]'s rect sibling, for text
/// decorations (underline/strikethrough, [`crate::render::
/// paint_text_decoration`]): maps a local-pen-space-frame axis-aligned
/// rect's own four corners onto `quad`'s true device-space
/// parallelogram, returning the resulting (generally no-longer-axis-
/// aligned) quadrilateral — paintable via the existing
/// [`RasterBackend::fill_quad`], so this needs no new trait method of
/// its own. `None` propagates [`glyph_frame_transform`]'s own
/// degenerate case.
pub(crate) fn quad_from_local_rect(quad: &QuadPath, rect: &RectPath) -> Option<QuadPath> {
    let transform = glyph_frame_transform(quad)?;
    Some(QuadPath {
        corners: [
            map_point(transform, rect.x, rect.y),
            map_point(transform, rect.x + rect.w, rect.y),
            map_point(transform, rect.x + rect.w, rect.y + rect.h),
            map_point(transform, rect.x, rect.y + rect.h),
        ],
    })
}

/// Build a `tiny_skia` linear-gradient shader for `gradient`, its axis
/// spanning `quad`'s device-space AABB along `gradient.angle_60000ths`
/// (App K/spec05.tex: "ang in 60000ths clockwise from 3 o'clock", "the
/// gradient line spans the shape's bounding box projection").
///
/// **The direction vector comes from [`sincos_60kdeg`]** — the exact
/// same pinned, integer, 1440-step-per-circle trig table
/// `xenon-layout::affine` already uses for shape *rotation* (`a:xfrm@rot`
/// shares the identical 60000ths-of-a-degree unit) — rather than a
/// runtime `f32::sin`/`cos` call, even though this function already sits
/// at the crate's one sanctioned float boundary (`QuadPath`'s own
/// corners are `f32`, same as every other geometry value `tiny_skia`
/// itself consumes): the *direction* is the one number in this whole
/// computation with real determinism stakes (a libm `sin`/`cos` can
/// differ in its last bit across platforms — the exact reason this
/// workspace built that table in the first place, per `affine.rs`'s own
/// module docs); the bounding-box projection arithmetic that follows is
/// ordinary `f32` geometry, the same posture [`quad_ellipse_transform`]'s
/// own corner midpoints already use.
///
/// **Scope note**: the axis spans `quad`'s AABB, not its true rotated
/// parallelogram — see [`RasterBackend::fill_quad_gradient`]'s own doc
/// comment for why. `None` when `gradient` has fewer than two stops, or
/// `tiny_skia::LinearGradient::new` itself rejects the computed axis
/// (start == end, a `quad` collapsed to a single point).
/// The `Paint` shared by [`TinySkiaBackend::fill_quad_image`] and
/// [`TinySkiaBackend::fill_quad_ellipse_image`] — the two differ only in
/// which clip path they fill it through ([`quad_path`] vs
/// [`quad_ellipse_path`]), so this factors out the identical image-
/// sampling half (the affine corner map, `Pattern`/`FilterQuality::
/// Bilinear`, anti-aliasing). Borrows `image`'s own pixel bytes for the
/// returned `Paint`'s own lifetime (`PixmapRef::from_bytes` is a
/// reference, not a copy) — unlike [`linear_gradient_shader`]'s owned
/// `Shader<'static>`, which never needed one. `None` on a zero-sized
/// image or a `quad` collapsed to a degenerate parallelogram
/// ([`quad_image_transform`]'s own `None` cases).
fn image_pattern_paint<'a>(quad: &QuadPath, image: &'a ImagePaint) -> Option<Paint<'a>> {
    let image_ref = PixmapRef::from_bytes(&image.premultiplied_rgba, image.width, image.height)?;
    let transform = cropped_image_transform(quad, image.width, image.height, image.crop)?;
    // `Pad` stays even now that `fill_quad_image` clips a negative
    // crop's overhang away entirely ([`image_decal_subquad`]): sub-pixel
    // bilinear sampling right at the image's own edge still wants
    // nearest-edge clamping, and with the overhang never painted the
    // clamp can no longer smear an edge row/column across it.
    let shader = Pattern::new(
        image_ref,
        SpreadMode::Pad,
        FilterQuality::Bilinear,
        1.0,
        transform,
    );
    let mut paint = Paint {
        shader,
        ..Paint::default()
    };
    paint.anti_alias = true;
    Some(paint)
}

/// [`quad_image_transform`], extended to map the **cropped** sub-rect of
/// the image's own local frame onto `quad` — `a:srcRect`'s own real
/// meaning (ECMA-376 `CT_RelativeRect`, each side an inset from that side
/// of the *source image's own bounds*), not the full `(0,0)..(width,
/// height)` rect every image previously used unconditionally.
///
/// Derivation: [`quad_image_transform`] already maps local `(0,0)` to
/// `quad`'s own top-left corner using *whatever width/height it is given*
/// as the unit basis — calling it with the crop rect's own width/height
/// (`crop_w`/`crop_h`) instead of the full image's produces exactly the
/// map this function needs, except its own local origin is still `(0,0)`
/// rather than the crop rect's own top-left corner `(crop_x0, crop_y0)`.
/// `Transform::pre_translate` composes a translation *before* the
/// existing map is applied (`result(p) = base(p + (dx, dy))`), so
/// translating by `(-crop_x0, -crop_y0)` first turns "map the crop
/// rect's own local (0,0)" into "map image-local `(crop_x0, crop_y0)`" —
/// exactly `a:srcRect`'s own corner — onto `quad`'s own top-left corner,
/// with every other point following the same shift.
///
/// `None` on a degenerate crop (non-positive width or height after
/// applying `crop`'s own insets — a crop of `>=100%` combined width/
/// height, adversarial or authored, REL-REQ-5: nothing painted, never a
/// panic or a fabricated fallback rect) or a degenerate `quad`, the same
/// "nothing to paint" posture [`quad_image_transform`] already has.
fn cropped_image_transform(
    quad: &QuadPath,
    width: u32,
    height: u32,
    crop: ImageCrop,
) -> Option<Transform> {
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (width as f32, height as f32);
    let pct = |v: i32| v as f32 / 100_000.0;
    let crop_x0 = width * pct(crop.l_pct1000);
    let crop_y0 = height * pct(crop.t_pct1000);
    let crop_x1 = width * (1.0 - pct(crop.r_pct1000));
    let crop_y1 = height * (1.0 - pct(crop.b_pct1000));
    let crop_w = crop_x1 - crop_x0;
    let crop_h = crop_y1 - crop_y0;
    let base = quad_image_transform(quad, crop_w, crop_h)?;
    Some(base.pre_translate(-crop_x0, -crop_y0))
}

/// The sub-parallelogram of `quad` that an `a:srcRect` crop window's
/// **in-bounds** portion covers — PowerPoint's *decal* semantics for an
/// out-of-bounds crop (any negative `ImageCrop` inset, ECMA-376
/// `CT_RelativeRect` allowing them explicitly): the part of the window
/// hanging past the source image's own edge is left **unpainted** (the
/// paint behind the picture shows through), never filled with a
/// `SpreadMode::Pad`-style edge-clamped smear of the nearest source row/
/// column. Diagnosed against a real PowerPoint export:
/// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx` slide1 "Picture 7"
/// (`<a:srcRect t="52941" b="-17647"/>`) leaves its 17.647% bottom
/// overhang transparent — the blue rectangle shape behind it shows
/// through — where the pre-decal Pad clamp painted an opaque smear of
/// the source's white bottom row (~9,600 diff px on that one picture).
///
/// Derivation, all in the crop window's own unit source space (`[0, 1]`
/// spans the real image bounds): the window is `x0 = l, x1 = 1 - r,
/// y0 = t, y1 = 1 - b` (each inset as a fraction; a negative inset
/// pushes that edge past the source's bounds). Its in-bounds
/// intersection with `[0, 1]^2` is `(ix0..ix1, iy0..iy1)`; expressed as
/// *fractions along the window* (`fx0 = (ix0 - x0) / (x1 - x0)`, …),
/// those are exactly bilinear coordinates over `quad`'s own
/// parallelogram (`P(u, v) = TL + u*(TR - TL) + v*(BL - TL)`, the same
/// implied-fourth-corner affine frame [`quad_image_transform`] maps the
/// window onto), so the four sub-corners drop straight out. The divides
/// are safe: `ix1 > ix0` forces `x1 > x0` (`ix0 >= x0`, `ix1 <= x1`),
/// likewise for `y`.
///
/// `None` when the intersection is empty (`ix1 <= ix0` or `iy1 <= iy0`)
/// — nothing of the window overlaps the real source, so nothing paints;
/// this subsumes the degenerate `>=100%` combined-inset case
/// [`cropped_image_transform`] already returns `None` for (REL-REQ-5:
/// nothing painted, never a panic or fabricated fallback). For every
/// all-non-negative crop the fractions come out exactly `0`/`1` (IEEE:
/// `(x1 - x0) / (x1 - x0)` is exactly `1.0` for finite nonzero widths),
/// and `quad` is returned **verbatim** — bit-identical paths, zero
/// behavior change for every previously-supported crop.
fn image_decal_subquad(quad: &QuadPath, crop: ImageCrop) -> Option<QuadPath> {
    let pct = |v: i32| v as f32 / 100_000.0;
    let x0 = pct(crop.l_pct1000);
    let x1 = 1.0 - pct(crop.r_pct1000);
    let y0 = pct(crop.t_pct1000);
    let y1 = 1.0 - pct(crop.b_pct1000);
    let ix0 = x0.max(0.0);
    let ix1 = x1.min(1.0);
    let iy0 = y0.max(0.0);
    let iy1 = y1.min(1.0);
    if ix1 <= ix0 || iy1 <= iy0 {
        return None;
    }
    let fx0 = (ix0 - x0) / (x1 - x0);
    let fx1 = (ix1 - x0) / (x1 - x0);
    let fy0 = (iy0 - y0) / (y1 - y0);
    let fy1 = (iy1 - y0) / (y1 - y0);
    if fx0 == 0.0 && fy0 == 0.0 && fx1 == 1.0 && fy1 == 1.0 {
        return Some(*quad);
    }
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let at = |u: f32, v: f32| {
        (
            tlx + u * (trx - tlx) + v * (blx - tlx),
            tly + u * (try_ - tly) + v * (bly - tly),
        )
    };
    Some(QuadPath {
        corners: [at(fx0, fy0), at(fx1, fy0), at(fx1, fy1), at(fx0, fy1)],
    })
}

fn linear_gradient_shader(quad: &QuadPath, gradient: &LinearGradient) -> Option<Shader<'static>> {
    if gradient.stops.len() < 2 {
        return None;
    }
    let sk_stops: Vec<tiny_skia::GradientStop> = gradient
        .stops
        .iter()
        .map(|s| {
            let t = (s.pos.min(100_000) as f32 / 100_000.0).clamp(0.0, 1.0);
            tiny_skia::GradientStop::new(
                t,
                Color::from_rgba8(s.color.r, s.color.g, s.color.b, s.color.a),
            )
        })
        .collect();

    let (min_x, min_y, max_x, max_y) = quad.corners.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(min_x, min_y, max_x, max_y), &(x, y)| {
            (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
        },
    );
    let cx = (min_x + max_x) / 2.0;
    let cy = (min_y + max_y) / 2.0;
    let (sin_fx, cos_fx) = sincos_60kdeg(i32::try_from(gradient.angle_60000ths).unwrap_or(0));
    let dx = cos_fx as f32 / FX_ONE as f32;
    let dy = sin_fx as f32 / FX_ONE as f32;

    let corners = [
        (min_x, min_y),
        (max_x, min_y),
        (max_x, max_y),
        (min_x, max_y),
    ];
    let (mut t_min, mut t_max) = (f32::MAX, f32::MIN);
    for &(x, y) in &corners {
        let t = (x - cx) * dx + (y - cy) * dy;
        t_min = t_min.min(t);
        t_max = t_max.max(t);
    }
    let start = Point::from_xy(cx + dx * t_min, cy + dy * t_min);
    let end = Point::from_xy(cx + dx * t_max, cy + dy * t_max);
    tiny_skia::LinearGradient::new(start, end, sk_stops, SpreadMode::Pad, Transform::identity())
}

impl RasterBackend for TinySkiaBackend {
    fn begin(
        &mut self,
        width_px: u32,
        height_px: u32,
        background: Rgba8,
    ) -> Result<(), RasterError> {
        let mut pixmap = Pixmap::new(width_px, height_px).ok_or(RasterError::PixmapAllocation)?;
        pixmap.fill(Color::from_rgba8(
            background.r,
            background.g,
            background.b,
            background.a,
        ));
        self.pixmap = Some(pixmap);
        Ok(())
    }

    fn fill_path(&mut self, path: &RectPath, paint: Rgba8) {
        self.fill_shape(path, paint);
    }

    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32) {
        self.stroke_shape(path, paint, width_px);
    }

    fn fill_quad(&mut self, quad: &QuadPath, paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = quad_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_glyph_path(
        &mut self,
        path: &GlyphPath,
        paint: Rgba8,
        bold_stroke_width_px: Option<f32>,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let Some(sk_path) = glyph_sk_path(path) else {
            return;
        };
        pixmap.fill_path(
            &sk_path,
            &sk_paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // Faux bold: stroke the identical outline on top, in the same
        // color, at a caller-resolved width -- the fill above already
        // painted this glyph at its normal weight, so the stroke's own
        // inner half (which self-overlaps the fill) is invisible and
        // only its outer half actually thickens the glyph, the same
        // "embolden by growing the outline outward" technique real font
        // stacks use when no true bold face is available (this type's
        // own doc comment). `width_px <= 0.0` is treated the same as
        // `None` -- a defensive no-op, not a `tiny_skia::Stroke` panic on
        // a degenerate width.
        if let Some(width_px) = bold_stroke_width_px {
            if width_px > 0.0 {
                let stroke = Stroke {
                    width: width_px,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
            }
        }
    }

    fn stroke_quad(&mut self, quad: &QuadPath, paint: Rgba8, width_px: f32, style: StrokeStyle) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        // Hairline pixel-grid snap ([`snap_hairline_quad`]'s own doc
        // comment for the full account) — a no-op for a rotated/diagonal
        // quad or any non-hairline width, so this never changes a
        // diagonal connector's or a thick border's existing AA'd render.
        let snapped = snap_hairline_quad(quad, width_px);
        if let Some(sk_path) = quad_path(&snapped) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_ellipse(&mut self, quad: &QuadPath, paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_ellipse(
        &mut self,
        quad: &QuadPath,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(shader) = linear_gradient_shader(quad, gradient) else {
            return;
        };
        let mut paint = Paint {
            shader,
            ..Paint::default()
        };
        paint.anti_alias = true;
        if let Some(sk_path) = quad_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_ellipse_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(shader) = linear_gradient_shader(quad, gradient) else {
            return;
        };
        let mut paint = Paint {
            shader,
            ..Paint::default()
        };
        paint.anti_alias = true;
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_polygon(&mut self, quad: &QuadPath, local_points: &[(f32, f32)], paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_polygon(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_polygon_gradient(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        gradient: &LinearGradient,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(shader) = linear_gradient_shader(quad, gradient) else {
            return;
        };
        let mut paint = Paint {
            shader,
            ..Paint::default()
        };
        paint.anti_alias = true;
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_round_rect(&mut self, quad: &QuadPath, adj: i32, paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = quad_round_rect_path(quad, adj) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_round_rect(
        &mut self,
        quad: &QuadPath,
        adj: i32,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(sk_path) = quad_round_rect_path(quad, adj) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_round_rect_gradient(
        &mut self,
        quad: &QuadPath,
        adj: i32,
        gradient: &LinearGradient,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(shader) = linear_gradient_shader(quad, gradient) else {
            return;
        };
        let mut paint = Paint {
            shader,
            ..Paint::default()
        };
        paint.anti_alias = true;
        if let Some(sk_path) = quad_round_rect_path(quad, adj) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_line(
        &mut self,
        quad: &QuadPath,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        // Same hairline pixel-grid snap `stroke_quad` applies, for the
        // reason `quad_line_path`'s own doc comment records: every `line`
        // in the audited corpus is an axis-aligned zero-height connector
        // box, which is exactly the case `snap_hairline_quad` exists to
        // handle. A no-op for a diagonal segment or a non-hairline width.
        let snapped = snap_hairline_quad(quad, width_px);
        if let Some(sk_path) = quad_line_path(&snapped) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_image(&mut self, quad: &QuadPath, image: &ImagePaint) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(paint) = image_pattern_paint(quad, image) else {
            return;
        };
        // Decal semantics for an out-of-bounds `a:srcRect` window: fill
        // only the in-bounds sub-parallelogram, not the full quad — the
        // overhang of a negative crop stays unpainted instead of getting
        // the pattern's Pad-clamped edge smear ([`image_decal_subquad`];
        // the pattern transform itself is unchanged, it maps the full
        // window onto the full quad, so painting a smaller area does not
        // change which texel any covered pixel samples).
        let Some(sub_quad) = image_decal_subquad(quad, image.crop) else {
            return;
        };
        if let Some(sk_path) = quad_path(&sub_quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_ellipse_image(&mut self, quad: &QuadPath, image: &ImagePaint) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(paint) = image_pattern_paint(quad, image) else {
            return;
        };
        // Deliberately no `image_decal_subquad` clipping here yet — see
        // the trait declaration's own scope note on the ellipse variant.
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn blit_glyphs(&mut self) {}

    fn set_clip(&mut self, _active: bool) {}

    fn end(&mut self) -> Result<RgbaBuf, RasterError> {
        let pixmap = self.pixmap.take().ok_or(RasterError::PixmapAllocation)?;
        let width = pixmap.width();
        let height = pixmap.height();
        // This slice paints an opaque background then opaque strokes
        // only (source-over, alpha always 255 end to end), so
        // premultiplied RGB at alpha 255 already equals straight RGB —
        // no unpremultiply divide needed yet (documented shortcut, same
        // reasoning as `raster::render_shape_boxes_png`; a partial-alpha
        // fill in a future ticket is what makes the general B.10
        // unpremultiply formula load-bearing here).
        Ok(RgbaBuf {
            width,
            height,
            pixels: pixmap.data().to_vec(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn begin_fills_the_background() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(4, 4, Rgba8::WHITE).expect("alloc ok");
        let buf = backend.end().expect("end ok");
        assert_eq!(buf.width, 4);
        assert_eq!(buf.height, 4);
        assert!(buf
            .pixels
            .chunks_exact(4)
            .all(|p| p == [255, 255, 255, 255]));
    }

    /// `StrokeStyle` -> `tiny_skia::Stroke` mapping, checked directly
    /// (this crate's own module, so the private `sk_stroke` helper is
    /// reachable) -- a pixel-level test can't easily discriminate join
    /// kinds on a closed rectangle/quad outline (miter/round/bevel look
    /// nearly identical at a plain 90-degree corner; the visible
    /// difference needs an acute angle or an open path, neither of which
    /// this crate's shapes are), so this checks the mapping logic
    /// directly instead of inferring it from painted pixels.
    #[test]
    fn sk_stroke_maps_cap_and_join_with_a_fixed_miter_limit() {
        let s = sk_stroke(2.0, StrokeStyle::default());
        assert_eq!(s.line_cap, tiny_skia::LineCap::Butt);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Miter);
        assert_eq!(s.miter_limit, 8.0, "spec05.tex's own fixed miter-8 policy");
        assert_eq!(s.dash, None, "Solid (the default) carries no dash array");

        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: DashPattern::Solid,
            },
        );
        assert_eq!(s.line_cap, tiny_skia::LineCap::Round);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Round);
        assert_eq!(s.miter_limit, 8.0, "fixed regardless of join kind");

        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Square,
                join: LineJoin::Bevel,
                dash: DashPattern::Solid,
            },
        );
        assert_eq!(s.line_cap, tiny_skia::LineCap::Square);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Bevel);
    }

    /// `DashPattern` -> `tiny_skia::StrokeDash`: each preset's own
    /// line-width multiples ([`DashPattern::multiples`]) scaled by the
    /// call's `width_px` -- checked via `StrokeDash`'s own `PartialEq`
    /// (no public accessor exists, so equality against an independently
    /// constructed expected value is the only way to check this from
    /// outside `tiny_skia_path::dash`, and this module is not that crate,
    /// so this is exactly as much inspection as is possible).
    #[test]
    fn sk_stroke_scales_the_dash_pattern_by_the_resolved_stroke_width() {
        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Dash,
            },
        );
        assert_eq!(
            s.dash,
            StrokeDash::new(vec![8.0, 6.0], 0.0),
            "Dash's 4,3 multiples scaled by width_px=2.0"
        );

        let s = sk_stroke(
            1.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::SysDashDotDot,
            },
        );
        assert_eq!(
            s.dash,
            StrokeDash::new(vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0], 0.0),
            "SysDashDotDot's own multiples, unscaled at width_px=1.0"
        );
    }

    #[test]
    fn sk_stroke_solid_has_no_dash_array_regardless_of_width() {
        let s = sk_stroke(
            5.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Solid,
            },
        );
        assert_eq!(s.dash, None);
    }

    #[test]
    fn zero_sized_target_is_rejected_not_panicked() {
        let mut backend = TinySkiaBackend::default();
        assert_eq!(
            backend.begin(0, 4, Rgba8::WHITE),
            Err(RasterError::PixmapAllocation)
        );
    }

    #[test]
    fn stroke_path_darkens_the_outline() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        backend.stroke_path(
            &RectPath {
                x: 1.0,
                y: 1.0,
                w: 8.0,
                h: 8.0,
            },
            Rgba8::BLACK,
            1.0,
        );
        let buf = backend.end().expect("end ok");
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    /// [`snap_hairline_axis`]'s own core case, direct on the pure
    /// function: a hairline (`width_px == 1.0`) axis whose two endpoints
    /// coincide exactly on an integer pixel boundary (`min == max ==
    /// 100.0`, the [`QuadPath`]-degenerate-connector shape) snaps both
    /// ends to `100.5` — the center of pixel row/column 100 under the
    /// `[n, n+1)` half-open convention this crate's EMU->px rounding
    /// already commits to.
    #[test]
    fn snap_hairline_axis_snaps_a_boundary_centerline_to_the_pixel_center() {
        assert_eq!(snap_hairline_axis(100.0, 100.0, 1.0), (100.5, 100.5));
    }

    /// A real (non-degenerate) hairline rectangle edge: `min`/`max` each
    /// snap *independently* to their own pixel row/column's center (not a
    /// single shared centerline) — `2.3` (inside row 2) and `7.9` (inside
    /// row 7) snap to `2.5`/`7.5` respectively, each simply "round down to
    /// this coordinate's own pixel row/column, then center."
    #[test]
    fn snap_hairline_axis_snaps_each_edge_of_a_real_rectangle_independently() {
        assert_eq!(snap_hairline_axis(2.3, 7.9, 1.0), (2.5, 7.5));
    }

    /// This bug's own explicit non-goal: a non-hairline width (here,
    /// `2.0`, twice a real hairline) leaves the axis completely untouched
    /// — a 2px+ stroke already legitimately covers more than one row/
    /// column, so there is no single row to snap onto, and disabling this
    /// case's AA would be a real regression, not a fix.
    #[test]
    fn snap_hairline_axis_leaves_a_non_hairline_width_unchanged() {
        assert_eq!(snap_hairline_axis(100.0, 100.0, 2.0), (100.0, 100.0));
        assert_eq!(snap_hairline_axis(2.0, 8.0, 0.0), (2.0, 8.0));
    }

    /// [`snap_hairline_quad`]'s own axis-alignment gate: a genuinely
    /// diagonal (non-axis-aligned) quad at a hairline width must come back
    /// completely unchanged — this bug's own stated scope boundary
    /// ("diagonal strokes... should remain anti-aliased normally"), not
    /// merely "less snapped."
    #[test]
    fn snap_hairline_quad_leaves_a_diagonal_quad_unchanged() {
        let diamond = QuadPath {
            corners: [(10.0, 1.0), (19.0, 10.0), (10.0, 19.0), (1.0, 10.0)],
        };
        assert_eq!(snap_hairline_quad(&diamond, 1.0), diamond);
    }

    /// [`snap_hairline_quad`]'s target case: an axis-aligned box (a real
    /// rectangle's outline here; the degenerate zero-height/zero-width
    /// `p:cxnSp` "line" connector case is [`stroke_quad_snaps_a_hairline_
    /// horizontal_connector_line_to_a_crisp_single_row`]'s own end-to-end
    /// pixel proof below) at a hairline width snaps every corner's own
    /// `x`/`y` to its own axis' pixel-center, preserving which corner sat
    /// at which extreme.
    #[test]
    fn snap_hairline_quad_snaps_an_axis_aligned_box_at_hairline_width() {
        let quad = QuadPath {
            corners: [(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)],
        };
        let snapped = snap_hairline_quad(&quad, 1.0);
        assert_eq!(
            snapped,
            QuadPath {
                // Every corner's own coordinate is already an exact
                // integer here (pipeline-realistic — `emu_to_px_scaled`
                // rounds EMU -> px before this crate ever sees an f32), so
                // both edges on each axis snap the same "round direction"
                // (`floor(v) + 0.5`) as `v` itself: `2.0` -> `2.5`, `8.0`
                // -> `8.5`.
                corners: [(2.5, 2.5), (8.5, 2.5), (8.5, 8.5), (2.5, 8.5)],
            }
        );
    }

    /// The discriminating property that proves `fill_quad_ellipse` paints
    /// an actual ellipse, not just `fill_quad` under a different name:
    /// the bounding box's corner pixel must stay untouched (outside the
    /// inscribed ellipse), while the center must be painted. An
    /// axis-aligned quad (corners == its own bounding rect) is this
    /// method's regression case for the old bounding-box-only ellipse.
    #[test]
    fn fill_quad_ellipse_paints_the_inscribed_ellipse_not_the_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_ellipse(&axis_aligned, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        assert_eq!(
            px(0, 0),
            [255, 255, 255, 255],
            "the bounding box's corner is outside the inscribed ellipse"
        );
        assert_eq!(
            px(10, 10),
            [0, 0, 0, 255],
            "the ellipse's center must be filled"
        );
    }

    #[test]
    fn stroke_quad_ellipse_darkens_the_outline_but_not_the_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(1.0, 1.0), (19.0, 1.0), (19.0, 19.0), (1.0, 19.0)],
        };
        backend.stroke_quad_ellipse(&axis_aligned, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        let corner_i = 0usize;
        assert_eq!(
            &buf.pixels[corner_i..corner_i + 4],
            &[255, 255, 255, 255],
            "the corner sits outside even the stroked ellipse's outline"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    /// The discriminating property that a *rotated* quad's inscribed
    /// ellipse is genuinely driven by the quad's own (possibly slanted)
    /// basis vectors, not by its axis-aligned bounding box (the gap
    /// RN-REQ-16 closed for `Rect`, this test closes for `Ellipse`): a
    /// diamond-shaped quad (a square rotated 45 degrees — both basis
    /// vectors have nonzero x *and* y components, exercising the
    /// transform's off-diagonal terms) has a true inscribed ellipse that
    /// is a *smaller* circle than the one inscribed in its own AABB (the
    /// diamond's corners touch the AABB's edge midpoints, but the
    /// diamond's own sides cut well inside the AABB). Concrete pixel-
    /// buffer divergence, not a hand-derived trig oracle — same posture
    /// as `scene.rs`'s rotated-quad test.
    #[test]
    fn fill_quad_ellipse_uses_the_quads_own_basis_not_its_aabb() {
        let diamond = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse(&diamond, Rgba8::BLACK);
        let buf_diamond = backend.end().expect("end ok");

        // The diamond's own axis-aligned bounding box, as its own quad —
        // what an AABB-only (pre-RN-REQ-16-for-ellipse) implementation
        // would have painted for this shape.
        let aabb = QuadPath {
            corners: [(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse(&aabb, Rgba8::BLACK);
        let buf_aabb = backend.end().expect("end ok");

        assert_ne!(
            buf_diamond.pixels, buf_aabb.pixels,
            "a rotated quad's inscribed ellipse must differ from the ellipse \
             inscribed in its own unrotated bounding box"
        );
    }

    /// The discriminating property for `fill_quad`: a diamond (a square
    /// rotated 45 degrees, corners at the midpoints of a 20x20 bounding
    /// box's edges) must leave the *bounding box's own corners* white
    /// (outside the diamond) while its center is filled — proving a real
    /// quad painted, not the bounding rectangle under a different name.
    #[test]
    fn fill_quad_paints_the_true_quad_not_its_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let diamond = QuadPath {
            corners: [(10.0, 0.0), (20.0, 10.0), (10.0, 20.0), (0.0, 10.0)],
        };
        backend.fill_quad(&diamond, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        assert_eq!(
            px(0, 0),
            [255, 255, 255, 255],
            "the bounding box's corner is outside the diamond"
        );
        assert_eq!(px(10, 10), [0, 0, 0, 255], "the diamond's center is filled");
    }

    #[test]
    fn fill_glyph_path_paints_the_true_contour_not_its_bounding_box() {
        // A hand-built triangle, not a real font outline -- this test's
        // job is to prove `GlyphPath` -> `tiny_skia::Path` conversion
        // and the nonzero-winding fill itself, the same isolation
        // `fill_quad`'s own diamond test uses; `xenon_raster::glyph`'s
        // own tests already cover real font outline extraction.
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 20.0),
                GlyphPathCommand::LineTo(20.0, 20.0),
                GlyphPathCommand::LineTo(10.0, 0.0),
                GlyphPathCommand::Close,
            ],
        };
        backend.fill_glyph_path(&triangle, Rgba8::BLACK, None);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        assert_eq!(
            px(0, 0),
            [255, 255, 255, 255],
            "the bounding box's top-left corner is outside the triangle"
        );
        assert_eq!(
            px(10, 15),
            [0, 0, 0, 255],
            "a point well inside the triangle's own contour is filled"
        );
    }

    /// [`transform_glyph_path_into_quad`]'s regression guard for the
    /// overwhelmingly common case (no rotation anywhere in a shape's own
    /// ancestor chain): an axis-aligned `quad` that exactly matches the
    /// local frame's own box must reproduce byte-identical painted output
    /// to painting the untransformed path directly — the "identity plus
    /// zero translation" degenerate case of the general affine map.
    #[test]
    fn transform_glyph_path_into_quad_is_the_identity_on_an_axis_aligned_matching_quad() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 20.0),
                GlyphPathCommand::LineTo(20.0, 20.0),
                GlyphPathCommand::LineTo(10.0, 0.0),
                GlyphPathCommand::Close,
            ],
        };
        let axis_aligned_quad = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        let mapped = transform_glyph_path_into_quad(&axis_aligned_quad, &triangle)
            .expect("an axis-aligned quad is never degenerate");

        let mut direct = TinySkiaBackend::default();
        direct.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        direct.fill_glyph_path(&triangle, Rgba8::BLACK, None);
        let direct_buf = direct.end().expect("end ok");

        let mut via_quad = TinySkiaBackend::default();
        via_quad.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        via_quad.fill_glyph_path(&mapped, Rgba8::BLACK, None);
        let via_quad_buf = via_quad.end().expect("end ok");

        assert_eq!(
            direct_buf.pixels, via_quad_buf.pixels,
            "an axis-aligned quad must paint byte-identically to the untransformed path"
        );
    }

    /// The discriminating property for [`transform_glyph_path_into_quad`]:
    /// a genuinely rotated `quad` (a 20x20 box rotated 90 degrees
    /// clockwise about its own center — hand-derived via the exact
    /// [`shape_local_transform`]-shape rotation formula this crate's own
    /// `render.rs` doc comment cites, then independently re-derived here
    /// by direct corner-by-corner substitution, not merely asserted) must
    /// paint the same triangle *rotated with it*, not left in its own
    /// un-rotated device position — RN-REQ-16 extended to glyph outlines,
    /// the exact gap this run closes.
    #[test]
    fn transform_glyph_path_into_quad_rotates_the_outline_with_a_rotated_quad() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 20.0),  // local bottom-left
                GlyphPathCommand::LineTo(20.0, 20.0), // local bottom-right
                GlyphPathCommand::LineTo(10.0, 0.0),  // local top-middle
                GlyphPathCommand::Close,
            ],
        };
        // A 20x20 box rotated 90 degrees clockwise about its own center
        // (10, 10): local (0,0)/(20,0)/(0,20)/(20,20) map to device
        // (20,0)/(20,20)/(0,0)/(0,20) respectively (hand-derived: local
        // top-left's own vector from center, (-10,-10), rotates to
        // (10,-10), landing at device (20,0); the other three corners
        // follow the same 90-degree turn) — reordered to this crate's own
        // perimeter convention [TL, TR, BR, BL], matching exactly how
        // `xenon-raster::scene` reorders `ResolvedShape::device_corners`'
        // raw `[TL, TR, BL, BR]` output.
        let rotated_quad = QuadPath {
            corners: [(20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (0.0, 0.0)],
        };
        let mapped = transform_glyph_path_into_quad(&rotated_quad, &triangle)
            .expect("a genuinely rotated, non-degenerate quad");
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_glyph_path(&mapped, Rgba8::BLACK, None);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        // The rotated triangle's own three vertices are device (0,0),
        // (0,20), (20,10) -- see this test's own doc comment for the
        // corner-by-corner derivation. (15, 2) sits well outside that
        // rotated triangle (the same point the *un-rotated* triangle's
        // own sibling test would have found *inside* — the exact
        // discriminating property), while (5, 10) sits well inside it.
        assert_eq!(
            px(15, 2),
            [255, 255, 255, 255],
            "a point outside the *rotated* triangle's own true contour must stay unpainted"
        );
        assert_eq!(
            px(5, 10),
            [0, 0, 0, 255],
            "a point well inside the rotated triangle's own true contour must be filled"
        );
    }

    /// [`transform_glyph_path_into_quad`]/[`quad_from_local_rect`] share
    /// [`glyph_frame_transform`]'s own degenerate-case guard: a
    /// zero-width quad (all four corners collapsed onto one vertical
    /// line) has no real local frame to map from, and both functions must
    /// report that honestly as `None` rather than fabricate a plausible-
    /// looking but meaningless transform (REL-REQ-5).
    #[test]
    fn transform_glyph_path_into_quad_and_quad_from_local_rect_are_none_on_a_zero_width_quad() {
        let degenerate = QuadPath {
            corners: [(5.0, 0.0), (5.0, 0.0), (5.0, 20.0), (5.0, 20.0)],
        };
        let triangle = GlyphPath {
            commands: vec![GlyphPathCommand::MoveTo(0.0, 0.0), GlyphPathCommand::Close],
        };
        assert_eq!(transform_glyph_path_into_quad(&degenerate, &triangle), None);
        let rect = RectPath {
            x: 0.0,
            y: 0.0,
            w: 5.0,
            h: 5.0,
        };
        assert_eq!(quad_from_local_rect(&degenerate, &rect), None);
    }

    /// [`quad_from_local_rect`]'s own rotated-mapping proof, the rect
    /// sibling of [`transform_glyph_path_into_quad_rotates_the_outline_with_a_rotated_quad`]:
    /// a local axis-aligned rect (a decoration's own underline/strike
    /// bar) maps onto the same 90-degree-rotated quad as a genuinely
    /// rotated quadrilateral, not an axis-aligned rect in its own
    /// un-rotated device position.
    #[test]
    fn quad_from_local_rect_rotates_the_rect_with_a_rotated_quad() {
        let rotated_quad = QuadPath {
            corners: [(20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (0.0, 0.0)],
        };
        // A thin horizontal bar along the local frame's own bottom edge
        // (y in [18, 20], the whole local width) -- an underline's own
        // typical local-space shape.
        let local_bar = RectPath {
            x: 0.0,
            y: 18.0,
            w: 20.0,
            h: 2.0,
        };
        let mapped = quad_from_local_rect(&rotated_quad, &local_bar)
            .expect("a genuinely rotated, non-degenerate quad");
        // Using this test's own sibling's already-verified per-corner
        // rotation formula: local (0,18)->device (2,0), (20,18)->device
        // (2,20), (20,20)->device (0,20), (0,20)->device (0,0) -- a
        // thin *vertical* bar along the device frame's own left edge,
        // not a horizontal one in its own old un-rotated position.
        assert_eq!(
            mapped.corners,
            [(2.0, 0.0), (2.0, 20.0), (0.0, 20.0), (0.0, 0.0)]
        );
    }

    #[test]
    fn fill_glyph_path_with_no_commands_paints_nothing() {
        // The `glyph::glyph_path_at` "no outline" case (e.g. a space
        // character) produces an empty `GlyphPath` -- must be a real
        // no-op, not a panic or an accidental full-canvas fill.
        let mut backend = TinySkiaBackend::default();
        backend.begin(4, 4, Rgba8::WHITE).expect("alloc ok");
        backend.fill_glyph_path(&GlyphPath::default(), Rgba8::BLACK, None);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "an empty glyph path must leave the canvas untouched"
        );
    }

    /// [`RasterBackend::fill_glyph_path`]'s own `bold_stroke_width_px`
    /// parameter -- the faux-bold half of gap #2's painting slice
    /// (`docs/PROGRESS.md`'s "sixty-second run" detection-only entry):
    /// stroking the same outline on top of its own fill must paint
    /// strictly more ink than the fill alone, on the identical path.
    #[test]
    fn fill_glyph_path_with_a_bold_stroke_width_paints_strictly_more_ink_than_fill_alone() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(2.0, 18.0),
                GlyphPathCommand::LineTo(18.0, 18.0),
                GlyphPathCommand::LineTo(10.0, 2.0),
                GlyphPathCommand::Close,
            ],
        };
        let count_ink = |bold_width: Option<f32>| -> usize {
            let mut backend = TinySkiaBackend::default();
            backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
            backend.fill_glyph_path(&triangle, Rgba8::BLACK, bold_width);
            let buf = backend.end().expect("end ok");
            buf.pixels
                .chunks_exact(4)
                .filter(|p| *p != [255, 255, 255, 255])
                .count()
        };
        let plain = count_ink(None);
        let bold = count_ink(Some(3.0));
        assert!(
            plain > 0,
            "sanity: the fill-only triangle must paint some real ink"
        );
        assert!(
            bold > plain,
            "a bold stroke width must paint strictly more ink than fill alone: \
             plain={plain} bold={bold}"
        );
    }

    /// `bold_stroke_width_px <= 0.0` (the same defensive posture every
    /// other `width_px`-taking method in this module already documents)
    /// must be a no-op stroke, not a `tiny_skia::Stroke` panic on a
    /// degenerate width -- proven by exact pixel equality against the
    /// `None` case, not just "didn't panic".
    #[test]
    fn fill_glyph_path_with_a_non_positive_bold_width_paints_identically_to_none() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(2.0, 18.0),
                GlyphPathCommand::LineTo(18.0, 18.0),
                GlyphPathCommand::LineTo(10.0, 2.0),
                GlyphPathCommand::Close,
            ],
        };
        let render = |bold_width: Option<f32>| -> Vec<u8> {
            let mut backend = TinySkiaBackend::default();
            backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
            backend.fill_glyph_path(&triangle, Rgba8::BLACK, bold_width);
            backend.end().expect("end ok").pixels
        };
        assert_eq!(render(None), render(Some(0.0)));
        assert_eq!(render(None), render(Some(-1.0)));
    }

    #[test]
    fn fill_quad_image_maps_the_images_own_corners_onto_the_quads_corners() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // 2x2, one opaque color per corner: TL red, TR green, BL blue,
        // BR yellow -- the smallest image that can distinguish all four
        // corner mappings at once.
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],

            crop: ImageCrop::NONE,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        // Sampled well inside each quadrant (not at the exact texel
        // center a bilinear filter would need for a byte-exact match) --
        // a qualitative "which channel dominates" check, the same
        // posture this file's own stroke-color test already takes for
        // anti-aliased/filtered paint.
        let tl = px(2, 2);
        let tr = px(37, 2);
        let bl = px(2, 37);
        let br = px(37, 37);
        assert!(
            tl[0] > tl[1] && tl[0] > tl[2],
            "top-left quadrant must be red-dominant (image's own top-left texel): {tl:?}"
        );
        assert!(
            tr[1] > tr[0] && tr[1] > tr[2],
            "top-right quadrant must be green-dominant: {tr:?}"
        );
        assert!(
            bl[2] > bl[0] && bl[2] > bl[1],
            "bottom-left quadrant must be blue-dominant: {bl:?}"
        );
        assert!(
            br[0] > br[2] && br[1] > br[2],
            "bottom-right quadrant must be yellow (red+green high, blue low): {br:?}"
        );
    }

    /// The discriminating property for `a:srcRect` cropping
    /// ([`ImagePaint::crop`]/[`cropped_image_transform`]): a crop that
    /// keeps only the top-left quadrant (`r`/`b` each 50%) must paint the
    /// *entire* target quad red-dominant -- if the crop math silently did
    /// nothing (the pre-this-feature behavior), the same quad would show
    /// all four colors in their own quadrant, exactly like
    /// [`fill_quad_image_maps_the_images_own_corners_onto_the_quads_corners`]'s
    /// own uncropped case one test up. Proven load-bearing by sabotage-
    /// then-revert: temporarily forcing `image_pattern_paint` back to the
    /// uncropped `quad_image_transform` call makes this exact test fail
    /// (green/blue/yellow reappear in their own quadrants) while leaving
    /// every other image test green.
    #[test]
    fn fill_quad_image_respects_an_a_src_rect_crop_to_one_quadrant() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // Same 2x2 corner-per-color image as the uncropped test (TL red,
        // TR green, BL blue, BR yellow), cropped to keep only its own
        // top-left texel: r/b each 50% (ST_Percentage Pct1000).
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],
            crop: ImageCrop {
                l_pct1000: 0,
                t_pct1000: 0,
                r_pct1000: 50_000,
                b_pct1000: 50_000,
            },
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        for &(x, y, label) in &[
            (2u32, 2u32, "top-left"),
            (37, 2, "top-right"),
            (2, 37, "bottom-left"),
            (37, 37, "bottom-right"),
        ] {
            let p = px(x, y);
            assert!(
                p[0] > p[1] && p[0] > p[2],
                "{label} quadrant must be red-dominant under a top-left-only crop, got {p:?}"
            );
        }
    }

    /// Decal semantics for an *out-of-bounds* `a:srcRect` window
    /// (RN-REQ-16 fidelity, diagnosed against a real PowerPoint export):
    /// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx` slide1
    /// "Picture 7" authors `<a:srcRect t="52941" b="-17647"/>` -- the
    /// negative `b` stretches the crop window 17.647% *past* the source
    /// image's own bottom edge, and PowerPoint leaves that overhang
    /// region **unpainted** (the blue rectangle shape behind the picture
    /// shows through), while Xenon's `SpreadMode::Pad` pattern clamp
    /// repeated the source's bottom row across it (white, covering the
    /// shape behind -- ~9,600 diff px measured on that fixture from this
    /// alone; the in-bounds rows matched essentially pixel-perfectly).
    ///
    /// This test is that fixture reduced to its smallest discriminating
    /// shape: a 2x2 image with *distinct rows* (top red, bottom green),
    /// `b = -100%` (window = 2x the image's own height, entire bottom
    /// half overhang), filled onto a 40x40 quad over a white canvas. The
    /// image's real content must map onto the quad's top half (red then
    /// green -- same in-bounds mapping as ever), and the overhang bottom
    /// half must stay *white* (unpainted -- decal). Pre-fix, Pad clamping
    /// painted the whole bottom half with the repeated green bottom row,
    /// which is exactly what the white assertions catch.
    #[test]
    fn fill_quad_image_leaves_a_negative_crops_out_of_bounds_overhang_unpainted() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // 2x2, one opaque color per ROW: top row red, bottom row green --
        // the smallest image whose rows are distinguishable, so the
        // in-bounds mapping and the overhang are independently checkable.
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 255, 0, 255, //
            ],
            crop: ImageCrop {
                l_pct1000: 0,
                t_pct1000: 0,
                r_pct1000: 0,
                b_pct1000: -100_000, // window extends 100% past the bottom edge
            },
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        // In-bounds content: the real 2 image rows land on canvas rows
        // 0..20 (the window's top half), red over green.
        let top = px(20, 4);
        assert!(
            top[0] > top[1] && top[0] > top[2],
            "in-bounds top of the window must still paint the image's own red \
             top row: {top:?}"
        );
        let mid = px(20, 15);
        assert!(
            mid[1] > mid[0] && mid[1] > mid[2],
            "in-bounds bottom of the image must still paint its own green \
             bottom row: {mid:?}"
        );
        // The overhang (canvas rows 20..40 sample past the source's own
        // bottom edge): decal semantics, nothing painted, canvas stays
        // white -- NOT the Pad-clamped repeat of the green bottom row.
        let over = px(20, 30);
        assert!(
            over[0] > 200 && over[1] > 200 && over[2] > 200,
            "the out-of-bounds overhang must stay white/unpainted (decal), \
             not the Pad-repeated bottom row: {over:?}"
        );
        for y in 21..40u32 {
            for x in 0..40u32 {
                assert_eq!(
                    px(x, y),
                    [255, 255, 255, 255],
                    "overhang pixel ({x}, {y}) must stay exactly white -- the \
                     out-of-bounds region of a negative crop is never painted"
                );
            }
        }
    }

    /// The other side of the same feature: a crop rectangle that collapses
    /// to zero width or height (adversarial or authored `l`/`r`, or `t`/
    /// `b`, summing to `>=100%`) must paint nothing at all, never panic
    /// (REL-REQ-5) -- the same "degenerate input, `None`, no fabricated
    /// fallback rect" posture [`cropped_image_transform`]'s own doc
    /// comment states.
    #[test]
    fn fill_quad_image_paints_nothing_for_a_fully_degenerate_crop() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
            ],
            crop: ImageCrop {
                l_pct1000: 60_000,
                t_pct1000: 0,
                r_pct1000: 60_000, // l + r > 100% => negative/zero width
                b_pct1000: 0,
            },
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "a degenerate (>=100% combined) crop must paint nothing, canvas must stay white"
        );
    }

    /// The discriminating property for `fill_quad_image` under rotation
    /// -- mirroring [`fill_quad_ellipse_uses_the_quads_own_basis_not_its_aabb`]'s
    /// own posture for the ellipse case: `quad_image_transform` claims to
    /// map onto a quad's *true* (possibly rotated) parallelogram, not
    /// just its axis-aligned bounding box, but every other
    /// `fill_quad_image` test up to this point only ever used
    /// axis-aligned corners, which cannot distinguish a correct
    /// general-parallelogram transform from a buggy one that silently
    /// only handles the axis-aligned case (e.g. a sign error in the
    /// shear terms that happens to cancel out at 0 degrees). This test
    /// uses a diamond (a square rotated 45 degrees) and checks two
    /// independent properties: (1) each of the image's own four corners
    /// lands at the *correct* rotated vertex, not swapped/mirrored; (2)
    /// the bounding box's own corner (well outside the diamond) stays
    /// unpainted, proving the image is clipped to the true rotated
    /// parallelogram, not painted across its AABB.
    #[test]
    fn fill_quad_image_maps_correctly_onto_a_rotated_quad_not_just_its_aabb() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        // Same 2x2 corner-per-color image as the axis-aligned test.
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],

            crop: ImageCrop::NONE,
        };
        // A diamond: corners in [top-vertex, right-vertex, bottom-vertex,
        // left-vertex] order -- the same [TL, TR, BR, BL] perimeter-order
        // convention `QuadPath` always uses (confirmed against
        // `quad_ellipse_transform`'s own destructuring), just applied to
        // a rotated shape instead of an axis-aligned rectangle. So the
        // image's own TL(red)/TR(green)/BR(yellow)/BL(blue) corners must
        // land at the top/right/bottom/left vertices respectively.
        let diamond = QuadPath {
            corners: [(10.0, 0.0), (20.0, 10.0), (10.0, 20.0), (0.0, 10.0)],
        };
        backend.fill_quad_image(&diamond, &image);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        assert_eq!(
            px(0, 0),
            [255, 255, 255, 255],
            "the bounding box's own corner, well outside the diamond, must stay \
             unpainted -- the image is clipped to the true rotated quad, not \
             painted across its AABB"
        );
        let top = px(10, 2);
        let right = px(17, 10);
        let bottom = px(10, 17);
        let left = px(3, 10);
        assert!(
            top[0] > top[1] && top[0] > top[2],
            "near the top vertex (image's own top-left corner) must be \
             red-dominant: {top:?}"
        );
        assert!(
            right[1] > right[0] && right[1] > right[2],
            "near the right vertex (image's own top-right corner) must be \
             green-dominant: {right:?}"
        );
        assert!(
            bottom[0] > bottom[2] && bottom[1] > bottom[2],
            "near the bottom vertex (image's own bottom-right corner) must be \
             yellow: {bottom:?}"
        );
        assert!(
            left[2] > left[0] && left[2] > left[1],
            "near the left vertex (image's own bottom-left corner) must be \
             blue-dominant: {left:?}"
        );
    }

    #[test]
    fn fill_quad_image_with_a_zero_sized_image_paints_nothing() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(4, 4, Rgba8::WHITE).expect("alloc ok");
        let degenerate = ImagePaint {
            width: 0,
            height: 0,
            premultiplied_rgba: vec![],
            crop: ImageCrop::NONE,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)],
        };
        backend.fill_quad_image(&quad, &degenerate);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "a degenerate zero-sized image must be a real no-op, not a panic \
             or a division-by-zero-driven garbage fill"
        );
    }

    #[test]
    fn stroke_quad_darkens_the_outline_but_not_the_bounding_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let diamond = QuadPath {
            corners: [(10.0, 1.0), (19.0, 10.0), (10.0, 19.0), (1.0, 10.0)],
        };
        backend.stroke_quad(&diamond, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        let corner_i = 0usize;
        assert_eq!(
            &buf.pixels[corner_i..corner_i + 4],
            &[255, 255, 255, 255],
            "the bounding box's corner sits outside the stroked diamond"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    /// End-to-end pixel proof of the confirmed hairline-dilution bug's
    /// fix, real-PowerPoint-COM-automation root-caused against
    /// `Test_Examples/pptx/poi_shapes.pptx`'s "Straight Connector 5" (a
    /// `p:cxnSp` `prstGeom prst="line"` with `cy="0"` — a horizontal
    /// line, which `xenon_layout::scene::ResolvedShape::device_corners`
    /// represents as a fully collapsed zero-height box, exactly mirrored
    /// here by a `QuadPath` whose all-four corners share one `y`):
    /// PowerPoint itself paints this as one crisp, fully-opaque device-
    /// pixel row; before this fix, tiny-skia's unconditional
    /// analytic-coverage AA split a centerline sitting exactly on an
    /// integer pixel-row boundary across the two neighboring rows at
    /// ~50% coverage each (diluted gray, neither row fully painted) —
    /// this test failed for exactly that reason before [`snap_hairline_
    /// quad`] existed (`assert_eq!` on row 5: left `[128, 128, 128,
    /// 255]`ish, right `[0, 0, 0, 255]`), confirmed red-then-green by
    /// temporarily reverting `stroke_quad`'s call site back to painting
    /// `quad` directly instead of `&snap_hairline_quad(quad, width_px)`.
    #[test]
    fn stroke_quad_snaps_a_hairline_horizontal_connector_line_to_a_crisp_single_row() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        // The degenerate "line" shape's own quad shape (all 4 corners
        // share `y = 5.0`, exactly on the row-4/row-5 pixel boundary) —
        // [`xenon_raster::scene::build_scene_with_kinds_and_scale`]'s own
        // reordered-perimeter-order output for a real `cy="0"` connector.
        let line = QuadPath {
            corners: [(2.0, 5.0), (8.0, 5.0), (8.0, 5.0), (2.0, 5.0)],
        };
        backend.stroke_quad(&line, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for x in 4..7 {
            assert_eq!(
                px(&buf, x, 5),
                [0, 0, 0, 255],
                "row 5 (the pixel row the snapped centerline now falls \
                 fully inside) must be crisp, fully-opaque black at x={x}"
            );
            assert_eq!(
                px(&buf, x, 4),
                [255, 255, 255, 255],
                "row 4 must stay completely untouched, not diluted gray, \
                 at x={x}"
            );
            assert_eq!(
                px(&buf, x, 6),
                [255, 255, 255, 255],
                "row 6 must stay completely untouched at x={x}"
            );
        }
    }

    /// [`stroke_quad_snaps_a_hairline_horizontal_connector_line_to_a_
    /// crisp_single_row`]'s vertical sibling — root-caused against the
    /// same fixture's "Straight Arrow Connector 7" (`prstGeom
    /// prst="straightConnector1"`, `cx="0"`, `flipV="1"`): a vertical
    /// line whose centerline sits exactly on an integer pixel-*column*
    /// boundary must snap to one crisp, fully-opaque column instead of
    /// diluting across two.
    #[test]
    fn stroke_quad_snaps_a_hairline_vertical_connector_line_to_a_crisp_single_column() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let line = QuadPath {
            corners: [(5.0, 2.0), (5.0, 2.0), (5.0, 8.0), (5.0, 8.0)],
        };
        backend.stroke_quad(&line, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for y in 4..7 {
            assert_eq!(
                px(&buf, 5, y),
                [0, 0, 0, 255],
                "column 5 must be crisp, fully-opaque black at y={y}"
            );
            assert_eq!(
                px(&buf, 4, y),
                [255, 255, 255, 255],
                "column 4 must stay completely untouched at y={y}"
            );
            assert_eq!(
                px(&buf, 6, y),
                [255, 255, 255, 255],
                "column 6 must stay completely untouched at y={y}"
            );
        }
    }

    /// The discriminating property that proves dashing is genuinely
    /// applied to the painted pixels, not just carried as unused
    /// metadata: `stroke_quad`'s top edge (`quad.corners[0]` ->
    /// `corners[1]`, a straight horizontal run — the same edge
    /// [`quad_path`] draws first, so the dash phase starts exactly at
    /// `corners[0]`) with `DashPattern::Dash` (4-on/3-on multiples,
    /// `width_px = 2.0` -> 8px-on/6px-off device pattern) must leave a
    /// real gap partway along that edge where a solid stroke of the same
    /// width would paint continuously — checked by comparing the same
    /// sample point under `DashPattern::Solid` (painted) against
    /// `DashPattern::Dash` (unpainted at that same point, which the
    /// solid case proves *would* have been painted if dashing weren't
    /// real).
    #[test]
    fn stroke_quad_dash_leaves_a_real_gap_a_solid_stroke_would_have_painted() {
        let quad = QuadPath {
            corners: [(2.0, 10.0), (38.0, 10.0), (38.0, 38.0), (2.0, 38.0)],
        };
        // Offset 12 along the top edge from corners[0] (x = 2.0 + 12.0 =
        // 14.0) sits inside the dash pattern's first "off" run (8px on,
        // then off for x in [10.0, 16.0) relative to the path start at
        // x=2.0) but well inside the shape's own solid-stroke footprint.
        let sample_x = 14u32;
        let sample_y = 10u32;
        let px = |buf: &RgbaBuf, x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };

        let mut solid_backend = TinySkiaBackend::default();
        solid_backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        solid_backend.stroke_quad(
            &quad,
            Rgba8::BLACK,
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Solid,
            },
        );
        let solid_buf = solid_backend.end().expect("end ok");
        assert_ne!(
            px(&solid_buf, sample_x, sample_y),
            [255, 255, 255, 255],
            "sanity check: a solid stroke paints this sample point"
        );

        let mut dash_backend = TinySkiaBackend::default();
        dash_backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        dash_backend.stroke_quad(
            &quad,
            Rgba8::BLACK,
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Dash,
            },
        );
        let dash_buf = dash_backend.end().expect("end ok");
        assert_eq!(
            px(&dash_buf, sample_x, sample_y),
            [255, 255, 255, 255],
            "the same sample point must be a real gap under Dash, not painted"
        );
    }

    fn px(buf: &RgbaBuf, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * buf.width + x) * 4) as usize;
        [
            buf.pixels[i],
            buf.pixels[i + 1],
            buf.pixels[i + 2],
            buf.pixels[i + 3],
        ]
    }

    #[test]
    fn linear_gradient_shader_none_for_fewer_than_two_stops() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        };
        let one_stop = LinearGradient {
            stops: vec![GradientStop {
                pos: 0,
                color: Rgba8::BLACK,
            }],
            angle_60000ths: 0,
        };
        assert!(linear_gradient_shader(&quad, &one_stop).is_none());
        let no_stops = LinearGradient {
            stops: vec![],
            angle_60000ths: 0,
        };
        assert!(linear_gradient_shader(&quad, &no_stops).is_none());
    }

    #[test]
    fn fill_quad_gradient_paints_a_real_left_to_right_transition_at_angle_zero() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8 {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 255,
                        g: 255,
                        b: 255,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0, // 3 o'clock = left to right
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_gradient(&quad, &gradient);
        let buf = backend.end().expect("end ok");

        let left = px(&buf, 1, 10);
        let mid = px(&buf, 20, 10);
        let right = px(&buf, 38, 10);
        assert!(
            left[0] < mid[0] && mid[0] < right[0],
            "left({left:?}) < mid({mid:?}) < right({right:?}): a real left-to-right \
             gradient, not a flat fill or a single averaged color"
        );
        assert!(left[0] < 40, "left edge is near-black: {left:?}");
        assert!(right[0] > 215, "right edge is near-white: {right:?}");
    }

    #[test]
    fn fill_quad_gradient_at_90_degrees_transitions_top_to_bottom_not_left_to_right() {
        // spec05.tex's own worked example: ang=5400000 (90 degrees) =>
        // vertical top-to-bottom, not horizontal.
        let quad = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8 {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 255,
                        g: 255,
                        b: 255,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 5_400_000,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_gradient(&quad, &gradient);
        let buf = backend.end().expect("end ok");

        let top = px(&buf, 10, 1);
        let bottom = px(&buf, 10, 38);
        assert!(
            top[0] < bottom[0],
            "top({top:?}) must be darker than bottom({bottom:?}) at ang=90deg"
        );
        // Same y, different x -- must be (near-)identical, since the
        // gradient is purely vertical, not horizontal.
        let left_mid = px(&buf, 1, 20);
        let right_mid = px(&buf, 18, 20);
        assert!(
            left_mid[0].abs_diff(right_mid[0]) <= 2,
            "no meaningful horizontal variation at ang=90deg: \
             left({left_mid:?}) vs right({right_mid:?})"
        );
    }

    #[test]
    fn fill_quad_ellipse_gradient_paints_only_inside_the_inscribed_ellipse() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 128,
                        g: 128,
                        b: 128,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse_gradient(&quad, &gradient);
        let buf = backend.end().expect("end ok");

        assert_ne!(
            px(&buf, 20, 20),
            [255, 255, 255, 255],
            "the ellipse's own center must be painted"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, outside the inscribed ellipse, stays unpainted"
        );
    }

    /// [`fill_quad_ellipse_gradient_paints_only_inside_the_inscribed_
    /// ellipse`]'s own image-fill sibling: closes the "picture shape
    /// marked `prstGeom=\"ellipse\"` paints as a full rectangle" gap
    /// [`RasterBackend::fill_quad_image`]'s own doc comment names —
    /// [`RasterBackend::fill_quad_ellipse_image`] must sample the
    /// identical image content (same corner-mapped `Pattern`) but clip it
    /// to the inscribed ellipse, not the raw quad.
    #[test]
    fn fill_quad_ellipse_image_paints_only_inside_the_inscribed_ellipse() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
            ],
            crop: ImageCrop::NONE,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse_image(&quad, &image);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 20, 20),
            [255, 0, 0, 255],
            "the ellipse's own center must be painted with the image's own color"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, outside the inscribed ellipse, stays unpainted \
             -- proves this is genuinely clipped, not the full rectangular quad \
             fill_quad_image itself paints"
        );
    }

    /// The discriminating property that `fill_quad_round_rect` paints a
    /// genuinely *rounded* rectangle and not the full quad under a new
    /// name: on a 100x100 square at the preset's own default `adj`
    /// (16667 -> radius 16.667px), the extreme corner pixel is outside
    /// every corner arc and must stay unpainted, while both the center
    /// and the *edge* midpoints -- which a wrongly-inset shape (e.g. one
    /// that shrank the whole rect instead of only rounding its corners)
    /// would miss -- must be painted.
    #[test]
    fn fill_quad_round_rect_rounds_the_corners_but_keeps_the_full_edges() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(100, 100, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect(&quad, crate::scene::ROUND_RECT_DEFAULT_ADJ, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the extreme corner is outside the corner arc and must stay unpainted"
        );
        assert_eq!(px(&buf, 50, 50), [0, 0, 0, 255], "the center must be filled");
        assert_eq!(
            px(&buf, 50, 1),
            [0, 0, 0, 255],
            "the top edge's own midpoint is on the straight segment between \
             the two top corner arcs -- a shape that inset the whole \
             rectangle rather than only rounding its corners would miss it"
        );
        assert_eq!(
            px(&buf, 1, 50),
            [0, 0, 0, 255],
            "same for the left edge's own midpoint"
        );
        // 16.667px radius: the arc's own center is at (16.667, 16.667), so
        // (3, 3) is ~19.3px from it -- comfortably outside -- while
        // (10, 10) is ~9.4px away, comfortably inside. Checking a point
        // well inside the corner *region* on both sides of the arc pins
        // the radius itself, not just "some rounding happened".
        assert_eq!(
            px(&buf, 3, 3),
            [255, 255, 255, 255],
            "well outside the default-radius corner arc"
        );
        assert_eq!(
            px(&buf, 10, 10),
            [0, 0, 0, 255],
            "well inside the default-radius corner arc"
        );
    }

    /// `adj = 0` must degenerate to a plain sharp-cornered rectangle
    /// (radius zero), and `adj = 50000` on a square to a circle -- the
    /// two endpoints of the preset's own `pin 0 adj 50000` range. Pins
    /// that the adjust value genuinely drives the geometry rather than
    /// being read and discarded.
    #[test]
    fn fill_quad_round_rect_honors_the_adjust_value_at_both_ends_of_its_range() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)],
        };
        let mut sharp = TinySkiaBackend::default();
        sharp.begin(100, 100, Rgba8::WHITE).expect("alloc ok");
        sharp.fill_quad_round_rect(&quad, 0, Rgba8::BLACK);
        let sharp_buf = sharp.end().expect("end ok");
        assert_eq!(
            px(&sharp_buf, 0, 0),
            [0, 0, 0, 255],
            "adj=0 is a zero radius, i.e. an ordinary sharp-cornered rect"
        );

        let mut round = TinySkiaBackend::default();
        round.begin(100, 100, Rgba8::WHITE).expect("alloc ok");
        round.fill_quad_round_rect(&quad, crate::scene::ROUND_RECT_MAX_ADJ, Rgba8::BLACK);
        let round_buf = round.end().expect("end ok");
        assert_eq!(
            px(&round_buf, 50, 50),
            [0, 0, 0, 255],
            "adj=50000 on a square is the inscribed circle -- center filled"
        );
        assert_eq!(
            px(&round_buf, 8, 8),
            [255, 255, 255, 255],
            "...and (8,8) is ~59.4px from the center, outside the 50px \
             inscribed circle, so it must be unpainted -- a shape still \
             rounding by only the default radius would have painted it"
        );
    }

    /// **The anisotropy property**, and the reason this path builds
    /// quarter *ellipses* in the shared `[-1,1]^2` local frame rather
    /// than reusing one radius fraction for both axes: `roundRect`'s
    /// radius is a fraction of `ss = min(w, h)`, so on a 200x50 shape
    /// the corner rounding must be the *same number of device pixels*
    /// horizontally and vertically (a circular arc), not the same
    /// fraction of each side (which would give a visibly stretched,
    /// elliptical corner). At adj=50000 on a 200x50 quad the radius is
    /// 25px in *both* directions: (2, 25) sits on the left edge at the
    /// corner arcs' own vertical midpoint and must be painted, while
    /// (2, 2) is ~32.5px from that arc's center (27, 25) and must not be.
    /// A naive per-axis implementation would have rounded 25px
    /// vertically but 100px horizontally and painted neither.
    #[test]
    fn fill_quad_round_rect_corner_radius_is_circular_not_stretched_on_a_wide_shape() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (200.0, 0.0), (200.0, 50.0), (0.0, 50.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(200, 50, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect(&quad, crate::scene::ROUND_RECT_MAX_ADJ, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 1, 25),
            [0, 0, 0, 255],
            "the left edge at the corner arcs' vertical midpoint: with a \
             25px circular radius this is the arc's own leftmost extent \
             and is painted; a per-axis (100px horizontal) radius would \
             leave it blank"
        );
        assert_eq!(
            px(&buf, 2, 2),
            [255, 255, 255, 255],
            "diagonally outside the 25px circular corner arc"
        );
        assert_eq!(
            px(&buf, 100, 25),
            [0, 0, 0, 255],
            "the middle of the wide shape is unaffected by corner rounding"
        );
        assert_eq!(
            px(&buf, 100, 1),
            [0, 0, 0, 255],
            "the long top edge's own midpoint stays on the straight segment"
        );
    }

    /// REL-REQ-5: no `adj` value, however hostile, may panic or paint
    /// outside the quad -- the clamp runs before any arithmetic.
    #[test]
    fn quad_round_rect_path_never_panics_on_adversarial_adjust_values() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        for adj in [i32::MIN, -1, 0, 50_000, 100_000, i32::MAX] {
            let mut backend = TinySkiaBackend::default();
            backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
            backend.fill_quad_round_rect(&quad, adj, Rgba8::BLACK);
            let buf = backend.end().expect("end ok");
            assert_eq!(
                px(&buf, 20, 20),
                [0, 0, 0, 255],
                "adj={adj} must still fill the center (clamped into range)"
            );
        }
        // A degenerate (zero-area) quad yields no path rather than
        // dividing by zero.
        let flat = QuadPath {
            corners: [(0.0, 0.0), (0.0, 0.0), (0.0, 40.0), (0.0, 40.0)],
        };
        assert!(
            quad_round_rect_path(&flat, crate::scene::ROUND_RECT_DEFAULT_ADJ).is_none(),
            "a zero-width quad has nothing to inscribe"
        );
    }

    /// `roundRect` must honour RN-REQ-16 the same way every other kind
    /// does: on a rotated quad the geometry follows the quad's own basis
    /// rather than its axis-aligned bounding box. Uses a 45-degree
    /// diamond-oriented quad -- its AABB corners are far outside the
    /// rotated shape, so an implementation that quietly used the AABB
    /// would paint them.
    #[test]
    fn fill_quad_round_rect_uses_the_quads_own_basis_not_its_aabb() {
        // A square rotated 45 degrees inside a 40x40 buffer.
        let quad = QuadPath {
            corners: [(20.0, 0.0), (40.0, 20.0), (20.0, 40.0), (0.0, 20.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect(&quad, crate::scene::ROUND_RECT_DEFAULT_ADJ, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 20, 20),
            [0, 0, 0, 255],
            "the rotated shape's own center is filled"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the AABB's top-left corner is far outside the rotated shape"
        );
        assert_eq!(
            px(&buf, 38, 38),
            [255, 255, 255, 255],
            "...and so is the AABB's bottom-right corner"
        );
    }

    const DIAMOND_POINTS: [(f32, f32); 4] = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
    const RIGHT_TRIANGLE_POINTS: [(f32, f32); 3] = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
    const TRIANGLE_POINTS: [(f32, f32); 3] = [(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

    /// The discriminating property that `fill_quad_polygon` paints an
    /// actual diamond, not the full quad under a different name: the
    /// bounding box's own corner, *and* a point well inside the corner
    /// region diagonally (`(2,2)`, Manhattan distance 16 from the
    /// diamond's own center at radius 10 — comfortably outside the
    /// diamond's edge, unlike a naive "just check the exact pixel
    /// corner" test a slightly-too-generous wrong shape could still
    /// pass), stay unpainted, while the true center is painted.
    #[test]
    fn fill_quad_polygon_diamond_paints_the_rhombus_not_the_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_polygon(&axis_aligned, &DIAMOND_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the bounding box's corner is outside the diamond"
        );
        assert_eq!(
            px(&buf, 2, 2),
            [255, 255, 255, 255],
            "well inside the top-left corner region, still outside the \
             diamond's own edge"
        );
        assert_eq!(
            px(&buf, 10, 10),
            [0, 0, 0, 255],
            "the diamond's center must be filled"
        );
    }

    #[test]
    fn stroke_quad_polygon_darkens_the_outline_but_not_the_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(1.0, 1.0), (19.0, 1.0), (19.0, 19.0), (1.0, 19.0)],
        };
        backend.stroke_quad_polygon(
            &axis_aligned,
            &DIAMOND_POINTS,
            Rgba8::BLACK,
            1.0,
            StrokeStyle::default(),
        );
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the corner sits outside even the stroked diamond's outline"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    /// RN-REQ-16 extended to the new polygon kinds: a diamond-shaped quad
    /// (the quad itself already rotated 45 degrees) must produce a
    /// genuinely different result than the same local points mapped onto
    /// that quad's own unrotated AABB — same posture as `fill_quad_ellipse_
    /// uses_the_quads_own_basis_not_its_aabb`.
    #[test]
    fn fill_quad_polygon_uses_the_quads_own_basis_not_its_aabb() {
        let rotated = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon(&rotated, &RIGHT_TRIANGLE_POINTS, Rgba8::BLACK);
        let buf_rotated = backend.end().expect("end ok");

        let aabb = QuadPath {
            corners: [(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon(&aabb, &RIGHT_TRIANGLE_POINTS, Rgba8::BLACK);
        let buf_aabb = backend.end().expect("end ok");

        assert_ne!(
            buf_rotated.pixels, buf_aabb.pixels,
            "a rotated quad's polygon must differ from the identical local \
             points mapped onto its own unrotated bounding box"
        );
    }

    /// The discriminating property for `PathKind::RightTriangle`: half of
    /// the bounding box (the corner diagonally opposite the right angle)
    /// must stay unpainted, proving a genuine triangle rather than the
    /// full quad.
    #[test]
    fn fill_quad_polygon_right_triangle_leaves_the_far_corner_unpainted() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_polygon(&axis_aligned, &RIGHT_TRIANGLE_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        // RIGHT_TRIANGLE_POINTS = top-left, bottom-left, bottom-right --
        // the top-right corner is the one corner outside the triangle.
        assert_eq!(
            px(&buf, 19, 0),
            [255, 255, 255, 255],
            "the top-right corner, opposite the triangle's hypotenuse, must \
             stay unpainted"
        );
        assert_eq!(
            px(&buf, 1, 18),
            [0, 0, 0, 255],
            "near the bottom-left (inside the triangle) must be painted"
        );
    }

    /// The discriminating property for `PathKind::Triangle` (apex-center):
    /// both top corners (outside the triangle — only the apex touches the
    /// top edge) stay unpainted, while the apex area and the base are.
    #[test]
    fn fill_quad_polygon_triangle_leaves_both_top_corners_unpainted() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_polygon(&axis_aligned, &TRIANGLE_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the top-left corner is outside the apex-centered triangle"
        );
        assert_eq!(
            px(&buf, 19, 0),
            [255, 255, 255, 255],
            "the top-right corner is outside the apex-centered triangle"
        );
        assert_eq!(
            px(&buf, 10, 18),
            [0, 0, 0, 255],
            "the base's own center (near the bottom edge) must be painted"
        );
    }

    #[test]
    fn fill_quad_polygon_gradient_paints_only_inside_the_polygon() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 128,
                        g: 128,
                        b: 128,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_gradient(&quad, &DIAMOND_POINTS, &gradient);
        let buf = backend.end().expect("end ok");

        assert_ne!(
            px(&buf, 20, 20),
            [255, 255, 255, 255],
            "the diamond's own center must be painted"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, outside the diamond, stays unpainted"
        );
    }

    /// The "overwriting an already-populated value" test-coverage
    /// discipline this project's own standing rules require, applied here:
    /// paint the *full quad* a distinct color first (simulating some
    /// earlier paint step this shape's own polygon fill must correctly
    /// composite over), then fill the inscribed diamond in a second
    /// color — the region *inside* the diamond must show the new color
    /// (a real overwrite, not merely "paints onto a blank/background
    /// canvas"), while the region *outside* the diamond but still inside
    /// the quad must keep showing the first color untouched.
    #[test]
    fn fill_quad_polygon_overwrites_already_painted_pixels_inside_but_not_outside() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let quad = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        let red = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        backend.fill_quad(&quad, red);
        backend.fill_quad_polygon(&quad, &DIAMOND_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 10, 10),
            [0, 0, 0, 255],
            "inside the diamond, the second fill must overwrite the first \
             (red) fill with black, not leave the old color showing through"
        );
        assert_eq!(
            px(&buf, 0, 0),
            [255, 0, 0, 255],
            "the corner, outside the diamond but inside the quad, must \
             keep showing the first fill's red — the polygon fill must not \
             touch pixels outside its own true outline"
        );
    }

    /// [`unit_circle_polyline`] is the geometric substrate of every
    /// ellipse this backend paints, so its two load-bearing properties
    /// are pinned directly rather than only through rendered pixels: it
    /// lies on the unit circle, and it encloses the circle's own area.
    ///
    /// The area check is the one that matters for fidelity. An inscribed
    /// polygon under-covers, and `push_oval`'s conic-to-quad flattening
    /// mis-covers by up to 0.074 px of radius (see
    /// [`unit_circle_polyline`]'s own table) -- both large enough to move
    /// pixels past the fidelity score's anti-aliasing threshold.
    #[test]
    fn unit_circle_polyline_lies_on_the_circle_and_encloses_its_exact_area() {
        let p = unit_circle_polyline();
        assert_eq!(p.len(), ELLIPSE_POLYLINE_VERTS);
        // Every vertex is within the vertex-scaling factor of radius 1.
        for &(x, y) in &p {
            let r = f64::from(x).hypot(f64::from(y));
            assert!(
                (r - 1.0).abs() < 1.0e-4,
                "vertex ({x}, {y}) has radius {r}, not ~1"
            );
        }
        // Shoelace area == pi to well inside the sagitta this vertex
        // count leaves behind.
        let mut twice = 0.0f64;
        for i in 0..p.len() {
            let (ax, ay) = p[i];
            let (bx, by) = p[(i + 1) % p.len()];
            twice += f64::from(ax) * f64::from(by) - f64::from(bx) * f64::from(ay);
        }
        let area = 0.5 * twice;
        assert!(
            (area - core::f64::consts::PI).abs() < 1.0e-6,
            "polyline area {area} must equal pi -- an inscribed polygon \
             would under-cover, which is exactly the bias the rescale in \
             `unit_circle_polyline` removes"
        );
        // The four axis points are exact seeds, so the table is
        // symmetric under the quarter-turn that generated it.
        let quarter = ELLIPSE_POLYLINE_VERTS / 4;
        for i in 0..quarter {
            let (x, y) = p[i];
            let (rx, ry) = p[i + quarter];
            assert!(
                (rx + y).abs() < 1.0e-6 && (ry - x).abs() < 1.0e-6,
                "vertex {i} and vertex {} must be a quarter turn apart",
                i + quarter
            );
        }
    }

    /// The measured PowerPoint sub-pixel bias ([`PP_AA_BIAS`]) must reach
    /// the ellipse outline of an ordinary *upright* shape -- that is where
    /// PowerPoint's own curves sit, and it is what moved the corpus's
    /// ellipses onto their references.
    #[test]
    fn upright_ellipse_outline_carries_the_measured_powerpoint_bias() {
        let quad = QuadPath {
            corners: [(10.0, 20.0), (110.0, 20.0), (110.0, 80.0), (10.0, 80.0)],
        };
        let path = quad_ellipse_path(&quad).expect("upright ellipse path");
        let b = path.bounds();
        let (bx, by) = PP_AA_BIAS;
        assert!(bx > 0.0 && by > 0.0, "the bias must be a real displacement");
        // The polyline touches the four axis extremes exactly, so its
        // bounds are the biased ellipse box to within the vertex scale.
        for (got, want, axis) in [
            (b.left(), 10.0 + bx, "left"),
            (b.right(), 110.0 + bx, "right"),
            (b.top(), 20.0 + by, "top"),
            (b.bottom(), 80.0 + by, "bottom"),
        ] {
            // The residual is [`unit_circle_polyline`]'s own
            // area-preserving rescale — `1 + 5e-5` of the semi-axis, so
            // 0.0025 px on this 100 px-wide quad. Deliberate, and an
            // order of magnitude below the bias being asserted.
            assert!(
                (got - want).abs() < 5.0e-3,
                "{axis} edge is {got}, expected {want} (snapped box plus \
                 PP_AA_BIAS)"
            );
        }
    }

    /// ...and must **not** reach it twice on a rotated quad, whose
    /// corners already carry the bias from
    /// `crate::render::device_quad_f32`. Double-applying it would put
    /// every rotated ellipse twice as far from PowerPoint as leaving it
    /// out entirely.
    #[test]
    fn rotated_ellipse_outline_does_not_double_apply_the_bias() {
        // A 45-degree quad: its corners are the four axis extremes, so
        // it is unambiguously not axis-aligned.
        let quad = QuadPath {
            corners: [(50.0, 0.0), (100.0, 50.0), (50.0, 100.0), (0.0, 50.0)],
        };
        assert!(!quad_is_axis_aligned(&quad));
        assert_eq!(
            curve_aa_bias(&quad),
            (0.0, 0.0),
            "a rotated quad's bias belongs on its corners, not here"
        );
        let b = quad_ellipse_path(&quad).expect("rotated ellipse path").bounds();
        // The inscribed ellipse of this quad is a circle of radius
        // 50/sqrt(2) about (50, 50).
        let r = 50.0 / 2.0f32.sqrt();
        assert!(
            (b.left() - (50.0 - r)).abs() < 1.0e-2 && (b.top() - (50.0 - r)).abs() < 1.0e-2,
            "rotated ellipse bounds {b:?} must be unbiased"
        );
    }

    /// A `roundRect`'s straight sides are axis-aligned, and PowerPoint
    /// snaps those to the pixel grid -- so the bias may move the corner
    /// arcs but must leave all four sides exactly where they were.
    /// Measured on `gslides_009` s1, whose four sides land on integer
    /// columns and rows in PowerPoint's own export while its four corners
    /// do not.
    #[test]
    fn round_rect_biases_its_corner_arcs_but_never_its_straight_sides() {
        let quad = QuadPath {
            corners: [(20.0, 30.0), (140.0, 30.0), (140.0, 110.0), (20.0, 110.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(160, 140, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect(&quad, crate::scene::ROUND_RECT_DEFAULT_ADJ, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        // Sampled at each side's midpoint, where the shape *is* its
        // straight edge: fully opaque up to the snapped edge, pure white
        // immediately past it, with no anti-aliased column between. That
        // is exactly what PowerPoint's own export shows on all four sides
        // of `gslides_009` slide 1's roundRect.
        for (inside, outside, axis) in [
            ((20u32, 70u32), (19u32, 70u32), "left"),
            ((139, 70), (140, 70), "right"),
            ((80, 30), (80, 29), "top"),
            ((80, 109), (80, 110), "bottom"),
        ] {
            assert_eq!(
                px(&buf, inside.0, inside.1),
                [0, 0, 0, 255],
                "{axis} side: the last pixel inside the snapped edge must \
                 be fully covered"
            );
            assert_eq!(
                px(&buf, outside.0, outside.1),
                [255, 255, 255, 255],
                "{axis} side: the first pixel outside the snapped edge \
                 must be untouched — biasing a straight edge would leave \
                 an anti-aliased fringe here"
            );
        }
        // The arcs *did* move: control points sitting exactly one bias
        // beyond the snapped box on each axis prove it reached them.
        let path = quad_round_rect_path(&quad, crate::scene::ROUND_RECT_DEFAULT_ADJ)
            .expect("round rect path");
        let (bx, by) = PP_AA_BIAS;
        let pts = path.points();
        assert!(
            pts.iter().any(|p| (p.x - (140.0 + bx)).abs() < 1.0e-4)
                && pts.iter().any(|p| (p.y - (30.0 + by)).abs() < 1.0e-4),
            "no control point carries PP_AA_BIAS — the corner arcs did \
             not move at all"
        );
    }

}
