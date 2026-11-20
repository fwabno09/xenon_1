//! End-to-end SPEC-05 driver for this slice: [`xenon_layout::scene::ResolvedScene`]
//! -> retained scene graph ([`crate::scene`]) -> [`crate::backend::TinySkiaBackend`]
//! -> pinned PNG bytes (App K B.10; RN-A1's reference pipeline, geometry/
//! paint half only — no `Glyph`/`Clip` node kind exists in this slice's
//! retained scene graph, so `RN-A1`'s `match node` only ever takes the
//! `Path` arm; [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs`]'s
//! own `glyph_runs` parameter paints text as a side channel keyed by
//! shape id, not as a scene-graph node, the same "resolved paint
//! parameter, not a new node kind" posture `gradients`/`styles` already
//! established).

use xenon_layout::color::{apply_color_transforms, ColorTransformOp};
use xenon_layout::math::{
    emu_to_px_scaled, emu_to_subpx_scaled, round_emu, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE,
    SUBPX_UNITS_PER_PX,
};
use xenon_layout::scene::{ObjectId, ResolvedScene};

use crate::backend::{
    quad_polygon_device_points, BgFillRect, BgTileInfo, Duotone, GlowPaint, GlyphPath,
    GlyphPathCommand, GlyphRunPaint, GlyphZones, GradientStop, ImageCrop, ImagePaint, ImageTilePx,
    LineEndArrows, LinearGradient, PathGradient, QuadPath, RasterBackend, RectPath,
    ReflectionPaint, ReflectionRamp, Rgba8, RgbaBuf, ShadowPaint, SoftEdgePaint, StrokeStyle,
    SymbolBulletOutline, TextDecoration, TinySkiaBackend, SYMBOL_BULLET_UNITS_PER_EM,
};
use crate::image::ImageDensity;
use crate::light3d::{LitGeometry, Shape3dPaint};
use crate::raster::RasterError;
use crate::scene::{
    build_scene_with_kinds_and_scale, paint_order, CustomPath, PathFillMode, PathKind, SceneNode,
};

/// Render one resolved slide to PNG bytes under the pinned encoder
/// settings (App K B.10): RGBA8, bit depth 8, filter `None`, compression
/// level 6, chunk order IHDR->IDAT->IEND, no ancillary chunks. Render
/// scale fixed at 1.0 — `px = round_emu(emu, 9525)` at 96 DPI; see
/// [`render_scene_png_with_fills_kinds_strokes_and_scale`] for
/// RN-INV-2's decimal-string `k` knob. Every shape is stroked
/// outline-only, never filled, and painted as a rectangle — see
/// [`render_scene_png_with_fills`] and
/// [`render_scene_png_with_fills_and_kinds`] for the richer siblings.
pub fn render_scene_png(resolved: &ResolvedScene) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        &[],
        &[],
        &[],
        &[],
        &[],
        SCALE_FX_ONE,
        Rgba8::WHITE,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like [`render_scene_png`], but paints a solid fill under each shape's
/// outline when `fills` has an entry for its `ObjectId` (linear scan —
/// expected shape counts are small; a `HashMap` would violate the
/// determinism guardrails, App K B.2). Unresolved-color shapes (no entry
/// in `fills`) render exactly as [`render_scene_png`] would: outline
/// only, no fill. Fill-then-stroke paint order (RN-REQ-17: within one
/// shape, not across shapes — z-order across shapes is unaffected).
pub fn render_scene_png_with_fills(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        &[],
        &[],
        &[],
        &[],
        SCALE_FX_ONE,
        Rgba8::WHITE,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like [`render_scene_png_with_fills`], but shapes whose `ObjectId`
/// appears in `kinds` paint as that [`PathKind`] (an inscribed ellipse,
/// diamond, right triangle, or apex-centered triangle) instead of a
/// rectangle — see [`crate::scene::build_scene_with_kinds`]'s docs for
/// the exact (still tiny, honest) scope: only five `prstGeom` presets
/// are distinguished, everything else still renders as its bounding box.
pub fn render_scene_png_with_fills_and_kinds(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        &[],
        &[],
        &[],
        SCALE_FX_ONE,
        Rgba8::WHITE,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like [`render_scene_png_with_fills_and_kinds`], but shapes whose
/// `ObjectId` appears in `strokes` are outlined in that resolved
/// `Rgba8` (`a:ln/a:solidFill`/`p:style/a:lnRef`, SPEC-04 LR-A1's
/// combined fill/line/effect property category) — a shape absent from
/// `strokes` (no resolvable line color of its own) paints no stroke at
/// all, so this is behavior-identical to
/// [`render_scene_png_with_fills_and_kinds`] whenever `strokes` is
/// empty. Stroke *width* is unaffected (still the hardcoded 1px
/// hairline when a stroke *is* painted; only the color category, and
/// whether to paint at all, is resolved here).
pub fn render_scene_png_with_fills_kinds_and_strokes(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        &[],
        &[],
        SCALE_FX_ONE,
        Rgba8::WHITE,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like [`render_scene_png_with_fills_kinds_and_strokes`], but the
/// EMU-to-pixel mapping applies `scale_fx` (App K B.10/B.52's render
/// scale `k`, Q16.16 fixed point — [`xenon_layout::math::parse_scale_fx`]
/// produces one from the documented decimal-string grammar) instead of
/// the fixed 1.0 every other function in this module still uses,
/// including the *output canvas dimensions* (`slide_w_emu`/
/// `slide_h_emu` scale too, not just shape coordinates — RN-INV-2's "no
/// other scaling anywhere" posture applies uniformly). `scale_fx =
/// `[`SCALE_FX_ONE`]` is byte-identical to
/// [`render_scene_png_with_fills_kinds_and_strokes`] (both call through
/// the same `emu_to_px_scaled` equivalence this crate's and
/// `xenon-layout`'s own tests already pin). Stroke *width* still does
/// not resolve per-shape here (see
/// [`render_scene_png_with_fills_kinds_strokes_widths_and_scale`]) — the
/// flat hairline default now scales with `k` (it is itself just
/// `EMU_PER_PX_AT_SCALE_1` run through the same scale-aware mapping),
/// closing the "hairline doesn't scale" gap the previous run left open.
pub fn render_scene_png_with_fills_kinds_strokes_and_scale(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    scale_fx: i64,
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        &[],
        &[],
        scale_fx,
        Rgba8::WHITE,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like [`render_scene_png_with_fills_kinds_strokes_and_scale`], but
/// shapes whose `ObjectId` appears in `widths` stroke at that resolved
/// EMU width (`a:ln@w`/`p:style/a:lnRef`'s referenced `a:lnStyleLst`
/// entry's own `@w`; `spec05.tex`'s own table: `a:ln@w` "0/absent =
/// hairline rule: 9525 EMU") instead of the flat
/// `EMU_PER_PX_AT_SCALE_1` hairline default every other function in this
/// module still uses for every shape — mapped through the same
/// `scale_fx`-aware `emu_to_px_scaled` every coordinate already uses, so
/// a 2pt line at scale 2.0 renders visibly thicker than a 2pt line at
/// scale 1.0, not a flat device-px constant. A shape absent from
/// `widths` keeps the scaled hairline default, so this is
/// behavior-identical to
/// [`render_scene_png_with_fills_kinds_strokes_and_scale`] whenever
/// `widths` is empty. Group-scale composition (App K B.60: stroke width
/// scales by the geometric mean of a rotated/scaled ancestor group's own
/// axis scales) is **not implemented** — every width here is the
/// shape's own resolved EMU value mapped through the render's single
/// global `scale_fx` only, a documented, narrower gap than the ancestor-
/// transform-aware quad/ellipse geometry already has.
pub fn render_scene_png_with_fills_kinds_strokes_widths_and_scale(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    scale_fx: i64,
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        widths,
        &[],
        scale_fx,
        Rgba8::WHITE,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like [`render_scene_png_with_fills_kinds_strokes_widths_and_scale`],
/// but the canvas's own base layer -- what every previous function in
/// this module painted opaque white, unconditionally -- is `background`
/// instead (SPEC-04's own chain: slide `p:bg` -> layout `p:bg` -> master
/// `p:bg` -> default white, resolved by
/// `xenon_core::theme::resolve_slide_background` before reaching this
/// crate; this crate has no XML awareness and just paints whatever color
/// it is handed). `background = `[`Rgba8::WHITE`]` is byte-identical to
/// [`render_scene_png_with_fills_kinds_strokes_widths_and_scale`].
pub fn render_scene_png_with_fills_kinds_strokes_widths_scale_and_background(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    scale_fx: i64,
    background: Rgba8,
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        widths,
        &[],
        scale_fx,
        background,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like
/// [`render_scene_png_with_fills_kinds_strokes_widths_scale_and_background`],
/// but shapes whose `ObjectId` appears in `styles` stroke with that
/// resolved [`StrokeStyle`] (`a:ln@cap` + `a:ln`'s join choice child —
/// `spec05.tex`'s own data table: `"@cap: flat,round,sq -> butt/round/
/// square caps"`, `"a:round/bevel/miter -> join, miter limit 8.0 fixed"`)
/// instead of the default butt-cap/miter-join every other function in
/// this module still uses for every shape. A shape absent from `styles`
/// keeps that default, so this is behavior-identical to
/// [`render_scene_png_with_fills_kinds_strokes_widths_scale_and_background`]
/// whenever `styles` is empty. `StrokeStyle` also carries the resolved
/// dash preset (`a:prstDash`, [`crate::backend::DashPattern`]) — a
/// shape whose `StrokeStyle` resolves a non-`Solid` dash paints with
/// real on/off gaps, scaled by the shape's own resolved stroke width,
/// not just a solid line regardless of the authored pattern.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_and_background(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        &[],
        &[],
        &[],
        &[],
    )
}

/// Like
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_and_background`],
/// but shapes whose `ObjectId` appears in `gradients` paint a real linear
/// gradient (`a:gradFill`/`a:lin`, App K's `EG_ShadeProperties` choice's
/// `a:lin` branch — spec05.tex's own gradient worked example) instead of
/// `fills`' plain solid color. `fills` and `gradients` are mutually
/// exclusive per shape by construction (`EG_FillProperties` is a choice
/// group — a shape's fill is never both a solid color and a gradient);
/// when a shape's `ObjectId` appears in both tables (a malformed caller
/// input this function does not itself validate against), `gradients`
/// wins. A shape absent from `gradients` renders exactly as
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_and_background`]
/// would, so this is behavior-identical whenever `gradients` is empty.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_and_gradients(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        &[],
        &[],
        &[],
    )
}

/// Like
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_and_gradients`],
/// but shapes whose `ObjectId` appears in `glyph_runs` additionally paint
/// their own resolved text (`xenon_core::text::resolve_slide_text_runs`
/// — SPEC-04 LR-A3's shaping step, SPEC-16 FONT-REQ-1's bundled Carlito
/// font) on top of their fill/stroke, painted last (RN-REQ-17: within
/// one shape, fill then stroke then text — z-order across shapes is
/// unaffected). **`glyph_runs` is a plain `Vec`, not a map keyed
/// uniquely by `ObjectId` — a shape may have more than one entry (one
/// per resolved text line, [`GlyphRunPaint::line_index`]), and every
/// matching entry paints**, not just the first (a real multi-paragraph
/// `p:txBody` routinely produces several entries sharing one shape's
/// id). `font_bytes` is this call's own shared/default bundled engine font
/// (`xenon_core::fonts::CARLITO_REGULAR` — this crate has no font asset of
/// its own, ARCH-REQ-1's layering keeps bundled assets in `xenon-core`, so
/// the caller supplies the bytes) — used only for a `glyph_runs` entry
/// whose own [`GlyphRunPaint::font_bytes`] is `None`. Every real entry
/// `xenon_core::render::text_run_to_glyph_run` produces instead populates
/// its own `font_bytes` with the real matching Carlito weight
/// (`font-intake-002-carlito-weights.md`), so this shared parameter is, in
/// practice, only ever this crate's own tests' fallback, not what a real
/// production render actually shapes/paints against — see
/// [`paint_glyph_run`]'s own doc comment for the exact per-run resolution
/// rule.
///
/// Positioning is a **documented, narrow-first-slice simplification,
/// not SPEC-04's full line-box/baseline model**: the *first* `glyph_runs`
/// entry painted for a given shape/`line_index` starts its pen at that
/// shape's resolved top-left device-px corner (`quad_px[0]` — no
/// `a:bodyPr` inset, no anchor, no wrapping), with the baseline placed
/// `(line_index + 1)` resolved ems (that *first* entry's own `sz_centipt`,
/// scaled by `scale_fx`) below that corner — `line_index` 0 (a shape's
/// first, or only, line) is exactly one em down, `line_index` 1 two ems
/// down, and so on; see [`paint_glyph_run`]'s own doc comment for why
/// this is each line's own *first run's* size, not a running sum across
/// heterogeneous per-line sizes. A common, honest approximation, not a
/// real ascent-metric-based baseline ([`crate::glyph::font_summary`],
/// this crate's own font metadata reader, does not yet expose
/// ascent/descent).
///
/// **Multiple runs per line, pen continuation + one shared baseline**: a
/// shape's paragraph with more than one run (`xenon_core::text::
/// ResolvedTextRun::run_index` — real per-run size/color/bold/italic, not
/// a paragraph-first-run-only simplification) now produces several
/// consecutive `glyph_runs` entries sharing one `line_index`. Every
/// *subsequent* entry sharing the immediately preceding entry's own
/// `line_index` (a) continues painting from that preceding entry's own
/// final pen position, rather than resetting to the shape's own left
/// corner, and (b) reuses that preceding entry's own already-computed
/// baseline `y`, rather than recomputing one from its own (possibly
/// different) `sz_centipt` — see [`paint_glyph_run`]'s own doc comment
/// for the real-file bug this second part fixes (a differently sized run
/// sharing a line with an earlier one used to land on a visibly different
/// row, as if it had wrapped, when it had not). Together, several runs
/// belonging to one paragraph paint as one continuous line of text at one
/// shared baseline — a larger run's glyphs simply extend further above
/// that baseline, not several independently left-aligned, vertically
/// staggered fragments. A new `line_index` (a different paragraph) still
/// resets both the pen and the baseline computation to the shape's own
/// left corner / that new line's own first run. This relies on
/// `glyph_runs` entries for one shape/line_index appearing
/// **consecutively, in document order** — true for every real caller
/// today ([`xenon_core`]'s own resolution pipeline preserves
/// shape-then-paragraph-then-run document order end to end) but not
/// independently enforced by this function: a caller that interleaved a
/// different shape's or a different line's entry between two same-line
/// entries would only see the pen/baseline continue across the two that
/// ended up immediately adjacent in the given slice, not re-sorted by
/// `line_index` first.
///
/// A shape absent from `glyph_runs` renders exactly as
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_and_gradients`]
/// would, so this is behavior-identical whenever `glyph_runs` is empty.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved,
        fills,
        kinds,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        &[],
    )
}

/// Like
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs`],
/// but shapes whose `ObjectId` appears in `images` additionally paint
/// their own resolved raster image (`p:pic`'s own `a:blipFill`/
/// `a:blip@r:embed` — SPEC-17 MEDIA-REQ-1's raster-image row, promoted
/// from "not decoded" to "decoded" for **PNG**, then **JPEG**, then
/// **GIF**, `docs/decisions/media-intake-001-png-raster-decode.md`,
/// `docs/decisions/media-intake-002-jpeg-raster-decode.md`, and
/// `docs/decisions/media-intake-004-gif-raster-decode.md`) painted
/// **before** that shape's own fill/stroke/text (RN-REQ-17: a picture's
/// own image content sits where a shape's `fill` would, with its own
/// stroke — a border — painted on top, same relative order fill-then-
/// stroke already established; in practice a `p:pic` never has a `fills`/
/// `gradients` entry of its own, so this ordering choice rarely has
/// anything to actually layer against). `images` entries are each shape's
/// own **raw, still-encoded** bytes; this function tries
/// `crate::image::decode_png` first, then, only if that returns `None`,
/// `crate::image::decode_jpeg`, then, only if that also returns `None`,
/// `crate::image::decode_gif`, then, only if that also returns `None`,
/// `crate::wmf::decode_wmf`, all on the same raw bytes (decoded here, at
/// paint time, per shape — the same "resolve bytes upstream, decode/paint
/// at this layer" split `glyph_runs`/`font_bytes` already establish for
/// glyph outlines) — no format sniffing/magic-byte detection for any of
/// the four attempts themselves, just "try PNG, then JPEG, then GIF, then
/// WMF," the dispatch shape `media-intake-002-jpeg-raster-decode.md`'s own
/// "Not yet wired" section originally named, extended by one more link per
/// `media-intake-004-gif-raster-decode.md`'s own "Wire it in" section, and
/// again by `docs/decisions/media-intake-005-wmf-vector-decode.md`'s own
/// "Wire it in" section.
///
/// **SPEC-17 MEDIA-REQ-3 / MEDIA-REQ-5**: if *all four* decoders fail
/// (`crate::wmf::decode_wmf` failing covers both "not a WMF at all" and "a
/// WMF using a record the module's own disclosed allowlist does not
/// cover" — see that module's own doc comment), the same raw bytes are
/// checked against [`crate::placeholder::sniff_metafile`] — a small,
/// fixed, bounded header read (never a decode attempt) recognizing the
/// EMF/WMF container signatures. When recognized,
/// [`crate::placeholder::metafile_placeholder`]'s deterministic hatch
/// paints instead of nothing, closing the "poster honesty" gap MEDIA-REQ-3
/// names: before the first of these two additions, an EMF/WMF-backed
/// `p:pic` was byte-for-byte indistinguishable, in the rendered output,
/// from a `p:pic` with no resolvable image at all — both painted a fully
/// blank interior. EMF is untouched by `decode_wmf` (a WMF-only decoder,
/// by design — see that module's own doc comment for why EMF stays out of
/// scope) and so still always reaches this hatch fallback. Any other
/// still-genuinely-unrecognized bytes (a truncated file, a BMP/TIFF/WebP
/// raster sub-format not yet promoted past MEDIA-REQ-1's "not decoded"
/// posture, or anything else) fall through exactly as before: nothing
/// painted, never a panic, never a fabricated placeholder for a format
/// this function does not actually recognize.
/// Always the resulting image's own full rectangular source rect mapped
/// onto the shape's own resolved quad, regardless of `PathKind`/any
/// `a:srcRect` crop — see [`RasterBackend::fill_quad_image`]'s own doc
/// comment for that scope note. A shape absent from `images` renders
/// exactly as
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs`]
/// would, so this is behavior-identical whenever `images` is empty.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(
        resolved, fills, kinds, strokes, widths, styles, scale_fx, background, gradients,
        glyph_runs, font_bytes, images,
    )
}

/// The direct JPEG sibling of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]
/// — identical parameters, identical paint pipeline (geometry, fills,
/// strokes, gradients, glyph runs, images all resolve and paint exactly
/// the same way; [`paint_scene`] is the one shared implementation both
/// this function and that one call), diverging only at the final encode
/// call: [`encode_jpeg`]'s pinned settings (App K B.10-analogous engine
/// policy, `docs/decisions/dep-intake-010-jpeg-encoder.md` /
/// `docs/decisions/media-intake-003-jpeg-raster-encode.md`) instead of
/// [`encode_png`]'s. Since JPEG has no alpha channel, the shared
/// [`RgbaBuf`]'s straight-alpha RGBA8 pixels reach `encode_jpeg` with
/// their alpha byte simply dropped per pixel — every pixel this pipeline
/// ever produces is fully opaque already (every canvas starts from an
/// opaque `background` fill, source-over composited throughout, same
/// "alpha is always 255 in practice" posture
/// [`crate::backend::TinySkiaBackend::end`]'s own doc comment already
/// establishes for the PNG path), so this is a lossless truncation, not
/// a silent alpha-blending approximation.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_jpeg_core(
        resolved, fills, kinds, strokes, widths, styles, scale_fx, background, gradients,
        glyph_runs, font_bytes, images,
    )
}

/// The shared "raw, still-encoded shape bytes -> paintable [`ImagePaint`]"
/// decode dispatch, factored out of what used to be [`paint_scene`]'s own
/// per-shape `images` lookup closure so its own OLE/embedded-object
/// preview branch (see that branch's own comment on why it needs this
/// exact chain, not a drifting second copy) can decode a resolved
/// legacy-VML preview identically to how any ordinary `p:pic` decodes.
/// PNG first, then, only on PNG failure, JPEG, then, only if both of
/// those fail, GIF (`media-intake-004-gif-raster-decode.md`'s own
/// dispatch order) on the same raw bytes — no format sniffing/magic-byte
/// detection for any of those three, just the decoders in sequence. Only
/// if *all three* fail does a fourth, distinct check run: SPEC-17
/// MEDIA-REQ-3's metafile placeholder — a recognized EMF/WMF signature
/// paints the fixed deterministic hatch instead of leaving the shape
/// blank; anything still unrecognized returns `None`, painting nothing
/// for the caller's own per-shape fallback logic to decide.
///
/// `crop`'s `l`/`t`/`r`/`b` insets apply to every one of the three real-
/// decode arms (`a:srcRect` only ever describes a real decoded image's
/// own bounds), never to the synthetic metafile hatch fallback (that
/// placeholder's own doc comment: it is never cropped); `crop.grayscale`
/// applies once, to freshly-decoded pixels only, the same real-decode-
/// arms-only scope.
///
/// `crop.tile` (ECMA-376 `a:blipFill/a:tile`, authored) is resolved here
/// -- and only here -- into [`ImagePaint::tile_px`], this render's own
/// device-pixel repeat period, because this is the one place that has
/// all three inputs at once: the decoded image's pixel size, the raw
/// bytes (for [`crate::image::image_density`], since ECMA's tile period
/// is the image's *native* size, not its pixel count at an assumed 96
/// DPI -- the same correction [`paint_tiled_background`] applies for a
/// slide background), and the caller's `scale_fx`. A tile that resolves
/// to a non-positive period on either axis is dropped back to `None`,
/// leaving the shape on the ordinary stretch path rather than painting a
/// degenerate grid (REL-REQ-5). Never applied to the metafile-hatch
/// fallback, the same real-decode-arms-only scope as `crop`'s insets.

/// Feather a picture's own decoded alpha for `a:softEdge`, in place --
/// see [`crate::image::feather_premultiplied_edges`] for the falloff and
/// why it is the same one [`paint_soft_edge_fill`] paints.
///
/// **Axis-aligned quads only.** The feather distance has to be converted
/// from device px into image px per axis, and for a rotated quad the two
/// axes are not the image's own; rather than compute an edge length (a
/// `sqrt` this module deliberately avoids, see
/// [`crate::backend::pattern_filter_quality`]'s own determinism note) and
/// still get the corners wrong, a rotated soft-edged picture keeps its
/// crisp edge. No picture in this corpus is both.
fn feather_image_soft_edge(image: &mut ImagePaint, quad: &QuadPath, rad_emu: i64, scale_fx: i64) {
    let [a, b, _c, d] = quad.corners;
    if (b.1 - a.1).abs() > 0.01 || (d.0 - a.0).abs() > 0.01 {
        return;
    }
    let dev_w = (b.0 - a.0).abs();
    let dev_h = (d.1 - a.1).abs();
    if !(dev_w > 0.0) || !(dev_h > 0.0) {
        return;
    }
    let rad_px = emu_to_px_subpixel(rad_emu, scale_fx);
    if !(rad_px > 0.0) {
        return;
    }
    // The visible source region, in image px -- the same `a:srcRect`
    // fractions the pattern map already honours.
    let edge = |full: u32, pct1000: i32| -> f32 {
        (full as f32) * (pct1000 as f32) / 100_000.0
    };
    let x0 = edge(image.width, image.crop.l_pct1000).max(0.0);
    let x1 = (image.width as f32) - edge(image.width, image.crop.r_pct1000);
    let y0 = edge(image.height, image.crop.t_pct1000).max(0.0);
    let y1 = (image.height as f32) - edge(image.height, image.crop.b_pct1000);
    if !(x1 > x0) || !(y1 > y0) {
        return;
    }
    // Device px -> image px, per axis.
    let feather_x = rad_px * (x1 - x0) / dev_w;
    let feather_y = rad_px * (y1 - y0) / dev_h;
    crate::image::feather_premultiplied_edges(
        &mut image.premultiplied_rgba,
        image.width,
        image.height,
        (x0 as u32, y0 as u32, x1 as u32, y1 as u32),
        feather_x,
        feather_y,
    );
}

/// How many device pixels wide and high `quad` is, when a picture will be shown 1:1 in it: an axis-aligned quad and a picture with no `a:srcRect`
/// crop. A WMF is then decoded AT that size ([`crate::wmf::decode_wmf_at`]) so it is played back at the resolution it is displayed in, as GDI does for
/// PowerPoint's own export. `None` for anything else (a rotated quad, a cropped picture), which keeps the fixed canvas and the exact drawing.
fn picture_device_size(quad: &QuadPath, crop: &ImageCrop) -> Option<(u32, u32)> {
    if crop.l_pct1000 != 0 || crop.t_pct1000 != 0 || crop.r_pct1000 != 0 || crop.b_pct1000 != 0 {
        return None;
    }
    let [a, b, c, d] = quad.corners;
    let upright = (b.1 - a.1).abs() < 0.01
        && (d.0 - a.0).abs() < 0.01
        && (c.0 - b.0).abs() < 0.01
        && (c.1 - d.1).abs() < 0.01;
    if !upright {
        return None;
    }
    let (w, h) = ((b.0 - a.0).abs().round(), (d.1 - a.1).abs().round());
    if !(w >= 1.0 && h >= 1.0) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((w as u32, h as u32))
}

fn decode_paintable_image(
    raw_bytes: &[u8],
    crop: ImageCrop,
    scale_fx: i64,
    metafile_faces: &dyn crate::wmf::WmfFaces,
    device: Option<(u32, u32)>,
) -> Option<ImagePaint> {
    decode_real_image(raw_bytes, crop, scale_fx, metafile_faces, device).or_else(|| {
        crate::placeholder::sniff_metafile(raw_bytes)
            .map(|_kind| crate::placeholder::metafile_placeholder())
    })
}

/// [`decode_paintable_image`] **without** its closing metafile-hatch
/// fallback: every real decoder in the same order, and `None` -- not a
/// placeholder -- when none of them can read the bytes.
///
/// Split out for the OLE-preview branch, which needs to tell "we really
/// decoded this preview" apart from "we recognized it as a metafile we
/// cannot read". Both are `Some` from [`decode_paintable_image`], and an
/// OLE frame that conflates them paints the *metafile* hatch where its
/// own [`crate::placeholder::ole_object_placeholder`] grid belongs. See
/// that branch's own comment for the measurement.
fn decode_real_image(
    raw_bytes: &[u8],
    crop: ImageCrop,
    scale_fx: i64,
    metafile_faces: &dyn crate::wmf::WmfFaces,
    device: Option<(u32, u32)>,
) -> Option<ImagePaint> {
    crate::image::decode_png(raw_bytes)
        .or_else(|| crate::image::decode_jpeg(raw_bytes))
        .or_else(|| crate::image::decode_gif(raw_bytes))
        // TIFF sits after the three common formats and before the
        // metafile fallback: its own signature check (`II* `/`MM *`)
        // is four bytes, so trying it costs nothing for the
        // overwhelming majority of media parts that are not TIFF, and a
        // TIFF reaching the `sniff_metafile` fallback below would paint
        // the deterministic hatch placeholder instead of the real photo.
        .or_else(|| crate::image::decode_tiff(raw_bytes))
        // The caller's own face resolver reaches the WMF decoder
        // here, and this is the ONLY place a decoded metafile's
        // pixels are ever produced -- so whatever decides that a
        // metafile is paintable elsewhere (`xenon_core::render`'s own
        // ActiveX-control gate calls `decode_wmf` a second time, to
        // decide whether to place the shape at all) must be handed
        // the same resolver, or the two would disagree and a control
        // whose label the gate could paint would land on the hatch
        // placeholder instead.
        .or_else(|| crate::wmf::decode_wmf_at(raw_bytes, metafile_faces, device))
        // EMF sits beside WMF and before the metafile-hatch fallback,
        // the same position and for the same reason: a real decode of
        // the record stream beats a deterministic placeholder, and each
        // decoder re-validates its own container signature so the order
        // between the two is free of cross-talk.
        .or_else(|| crate::emf::decode_emf(raw_bytes, metafile_faces))
        .map(|mut img| {
            img.tile_px = crop
                .tile
                .and_then(|tile| resolve_tile_px(raw_bytes, &img, tile, scale_fx));
            img.crop = crop;
            if crop.grayscale {
                crate::image::apply_grayscale(&mut img.premultiplied_rgba);
            }
            // `a:alphaModFix` last, after any colour transform: it is an
            // opacity scale, so it commutes with grayscale in principle,
            // but applying it once, at the end, keeps "each decoded pixel
            // is transformed exactly once" a property of this call site
            // rather than an accident of ordering.
            crate::image::apply_alpha_mod_fix(&mut img.premultiplied_rgba, crop.alpha_pct1000);
            img
        })
}

/// One shape-level `a:tile`'s authored repeat parameters -> this render's
/// own device-pixel period and phase, in the 1/256-px units
/// [`ImageTilePx`] carries.
///
/// Shares its whole derivation with the slide-background tile path:
/// native size from the image's own declared physical resolution
/// ([`crate::image::image_density`], falling back to
/// [`native_emu_at_96_dpi`] for bytes that declare none), scaled by
/// `a:tile@sx`/`@sy` through [`tile_dim_emu`], then EMU -> device via the
/// same `scale_fx` pipeline every other quantity in this module uses --
/// at a 1/256-px quantum here rather than whole pixels, because a tiled
/// *shape* fill is repeated by the shader from a single affine map, so
/// the period never accumulates and a fractional one costs nothing.
///
/// `None` on a non-positive period on either axis: a zero/negative
/// authored `sx`/`sy`, or an image so small at this render scale that
/// its tile rounds away entirely.
fn resolve_tile_px(
    raw_bytes: &[u8],
    img: &ImagePaint,
    tile: BgTileInfo,
    scale_fx: i64,
) -> Option<ImageTilePx> {
    let density = crate::image::image_density(raw_bytes);
    let w_emu = tile_dim_emu(
        density.map_or(native_emu_at_96_dpi(img.width), |d| d.native_x_emu(img.width)),
        tile.sx_pct1000,
    );
    let h_emu = tile_dim_emu(
        density.map_or(native_emu_at_96_dpi(img.height), |d| {
            d.native_y_emu(img.height)
        }),
        tile.sy_pct1000,
    );
    let (w_subpx, h_subpx) = (
        emu_to_subpx_scaled(w_emu, scale_fx),
        emu_to_subpx_scaled(h_emu, scale_fx),
    );
    if w_subpx <= 0 || h_subpx <= 0 {
        return None;
    }
    Some(ImageTilePx {
        w_subpx,
        h_subpx,
        tx_subpx: emu_to_subpx_scaled(tile.tx_emu, scale_fx),
        ty_subpx: emu_to_subpx_scaled(tile.ty_emu, scale_fx),
    })
}

/// A tiled picture fill on **text** repeats at a whole number of device pixels: the resolved period rounded to the nearest pixel, the picture
/// resampled to that size once, the phase kept.
///
/// A shape's tiled fill keeps the period its physical size works out to ([`resolve_tile_px`], in 1/256 px) and a slide background steps by
/// exact EMU positions; both match PowerPoint's export. A run of text does not.
/// `Test_Examples/pptx/lo_oox_tdf139618_WordArtBitmapFill.pptx` fills "Happy Birthday" with a 94 px picture that declares 150 DPI, so its tile is
/// `94 / 150 * 96 = 60.16` px; PowerPoint's own export repeats it every **60.0** (the correlation of the glyph interiors with a trial period
/// peaks at 60.000, `0.3644`, against `0.3547` at 60.125) and the pattern is the picture resampled to 60 x 60, laid on the shape's exact
/// top-left (75.60, 75.55). Against that export the glyph interiors are 8.4 code values off with the picture repeated at 60.16, 5.5 repeated at
/// 60.0, and 1.8 with the tile resampled to 60 x 60 first. At 60.16 the pattern drifts a whole tile in six, so by the right-hand glyphs
/// another part of it is painted. The kernel is a tent ([`crate::image::resample_tent`]); a cubic and a Hamming window are within 0.1 blur of
/// it on that slide, so the simplest is used.
///
/// **The grid starts at the shape's EXACT top-left, not at the whole-pixel corner its quad is drawn at.** The same fit puts PowerPoint's
/// origin at (15.625, 15.625) mod 60, the shape's own (75.60, 75.55) less one tile; this engine's quad sits at (76, 76), 0.4 px away, so
/// `anchor_sub` -- the exact corner's offset from the quad's, in 1/256 px ([`shape_left_frac_sub`], [`shape_top_frac_sub`]) -- is added to the
/// authored phase. A rotated shape's corner offset is not along its own axes, so it is passed as zero there. The phase's whole pixels move the
/// grid; its fraction is **baked into the tile's pixels** ([`crate::image::shift_tile_phase`]), because the shader samples a 1:1 translate-only
/// pattern with the nearest texel and would round a fractional origin away (the first version of this changed no pixel).
///
/// One fixture, so the rule is stated as far as it was measured: a period that rounds to nothing is a pixel, a tile larger than
/// [`MAX_TEXT_TILE_PX`] keeps its fractional period (nothing to resample into), and an untiled fill is returned as it came.
fn whole_pixel_text_tile(mut img: ImagePaint, anchor_sub: (i64, i64)) -> ImagePaint {
    let Some(tile) = img.tile_px else {
        return img;
    };
    let whole = |subpx: i64| {
        (subpx + SUBPX_UNITS_PER_PX / 2)
            .div_euclid(SUBPX_UNITS_PER_PX)
            .max(1)
    };
    let (w, h) = (whole(tile.w_subpx), whole(tile.h_subpx));
    let (Ok(dst_w), Ok(dst_h)) = (u32::try_from(w), u32::try_from(h)) else {
        return img;
    };
    if w > MAX_TEXT_TILE_PX || h > MAX_TEXT_TILE_PX {
        return img;
    }
    if (dst_w, dst_h) != (img.width, img.height) {
        let Some(pixels) = crate::image::resample_tent(
            &img.premultiplied_rgba,
            img.width,
            img.height,
            dst_w,
            dst_h,
        ) else {
            return img;
        };
        img.premultiplied_rgba = pixels;
        img.width = dst_w;
        img.height = dst_h;
    }
    let (tx, ty) = (tile.tx_subpx + anchor_sub.0, tile.ty_subpx + anchor_sub.1);
    let (frac_x, frac_y) = (
        tx.rem_euclid(SUBPX_UNITS_PER_PX),
        ty.rem_euclid(SUBPX_UNITS_PER_PX),
    );
    if frac_x != 0 || frac_y != 0 {
        if let (Ok(fx), Ok(fy)) = (u32::try_from(frac_x), u32::try_from(frac_y)) {
            if let Some(pixels) = crate::image::shift_tile_phase(
                &img.premultiplied_rgba,
                img.width,
                img.height,
                fx,
                fy,
            ) {
                img.premultiplied_rgba = pixels;
            }
        }
    }
    img.tile_px = Some(ImageTilePx {
        w_subpx: w * SUBPX_UNITS_PER_PX,
        h_subpx: h * SUBPX_UNITS_PER_PX,
        tx_subpx: tx - frac_x,
        ty_subpx: ty - frac_y,
    });
    img
}

/// The largest whole-pixel period [`whole_pixel_text_tile`] resamples a picture into, per axis.
const MAX_TEXT_TILE_PX: i64 = 4096;

/// Runs the whole paint pipeline (geometry resolution through every
/// shape's own fill/gradient/stroke/glyph-run/image paint, RN-REQ-17
/// z-order) and hands back the finalized straight-alpha RGBA8 pixel
/// buffer — the exact point "pixels are finalized"
/// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]'s
/// own doc comment names as where the PNG and JPEG paths diverge.
/// Factored out of what used to be `render_scene_png_core`'s own body so
/// [`render_scene_png_core`]/[`render_scene_jpeg_core`] share this one
/// real implementation (not two copies that could silently drift apart)
/// and differ only in which encoder they call on the result.
///
/// **`ole_placeholders` (added this round)**: shapes whose `ObjectId`
/// appears in this list paint SPEC-17's own OLE/embedded-object "framed
/// placeholder" ([`crate::placeholder::ole_object_placeholder`]) across
/// their own resolved bounds and skip every other paint step entirely —
/// no `fill`/`gradient`/`images` lookup, no stroke, no `glyph_runs` (see
/// the call site's own comment for why a `GraphicFrame` node must never
/// fall through to the default stroke [`crate::shape_kind`]'s "unpaintable"
/// discipline names, at `xenon-core`, for graphic frames generally).
/// [`render_scene_png_core`]/[`render_scene_jpeg_core`] both pass `&[]`
/// here (their own callers — every existing public wrapper in this module
/// — never had an OLE-placeholder concept to plumb through); only the
/// two dedicated `..._and_ole_placeholders` entry points below pass a real
/// list, so this is the one and only place the new behavior actually
/// lives — every one of this module's existing ~12 call sites into
/// [`render_scene_png_core`]/[`render_scene_jpeg_core`] keeps its exact
/// pre-existing signature and behavior, unchanged.
///
/// `background_image` (`xenon_core::image::resolve_slide_background_image`,
/// SPEC-04's own background chain, applied to the picture-fill
/// (`a:blipFill`) choice `background`/`Rgba8` above never covers) is the
/// identical "new parameter lives one layer down" pattern
/// `ole_placeholders` just above already established: [`render_scene_png_core`]/
/// [`render_scene_jpeg_core`] (and, by extension, every one of this
/// module's pre-existing public wrappers, including the two
/// `..._and_ole_placeholders` entry points) pass `None`, unchanged
/// behavior; only [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image`]
/// and its JPEG sibling below pass a real value.
///
/// `background_tile` (`xenon_core::theme::bg_blip_fill_tile`) is
/// `background_image`'s own further-resolved paint-mode detail, not an
/// independent new capability — same `None`-by-default posture, same two
/// real callers, see [`paint_tiled_background`]'s own doc comment for the
/// full account of the grid this builds when it is `Some`.
///
/// **`shadows`** (`a:outerShdw`, resolved by `xenon_core::theme::
/// resolve_slide_shadows` — direct `p:spPr/a:effectLst` or the theme's
/// `a:effectStyleLst` via `p:style/a:effectRef`): a shape whose id has an
/// entry paints [`paint_outer_shadow`]'s onion-skin ring stack immediately
/// *before* its own image/fill/stroke, so the opaque shape covers the
/// rings' inner half — PowerPoint-equivalent occlusion for free (an outer
/// shadow never tints the shape's own interior). Painted per shape, in
/// z-order, exactly where that shape itself paints — a later shape's own
/// fill correctly covers an earlier shape's shadow, matching real
/// PowerPoint's per-shape compositing. Every pre-existing entry point
/// passes `&[]` (behavior-identical); only the two dedicated
/// `..._and_shadows` entry points below pass a real list.
///
/// **`soft_edges`** (`a:softEdge`, resolved by `xenon_core::theme::
/// resolve_slide_soft_edges` — the identical direct-`p:spPr/a:effectLst`-
/// or-theme-`a:effectStyleLst`-via-`p:style/a:effectRef` resolution
/// `shadows` just above already has, minus the color tier this effect has
/// none of): a shape whose id has an entry with `rad_emu > 0`, a solid
/// (non-gradient, non-image) resolved `fill`, and a supported `kind`
/// (`Rect`/`Ellipse`/the straight-edge polygon group — see
/// [`paint_soft_edge_fill`]'s own doc comment for the exact list and the
/// disclosed `RoundRect`/arrow-preset gap) paints [`paint_soft_edge_fill`]'s
/// own inward-fading ring stack **instead of** (not before/after) its
/// ordinary crisp fill — the ring stack *is* the fill for that shape, not
/// a separate layer under/over it, unlike `shadows`. The shape's own
/// stroke, if any, still paints afterward, unaffected (a disclosed v1
/// scope gap: real PowerPoint feathers the whole shape, line included).
/// Every pre-existing entry point passes `&[]` (behavior-identical); only
/// the richest `..._line_ends_and_shadows` entry points below (extended in
/// place, the same "exactly two real callers" posture that pair's own
/// `line_ends`/`background_tile` doc comments already establish for
/// themselves) pass a real list.
///
/// **`path_gradients`** (`a:gradFill`/`a:path`, `xenon_core::theme::
/// resolve_slide_path_gradient_fills` — `gradients`' own `a:path` sibling,
/// v1 `path="circle"` only): a shape whose id has an entry here paints
/// [`RasterBackend::fill_quad_path_gradient`]/
/// [`RasterBackend::fill_quad_ellipse_path_gradient`] instead of its
/// ordinary fill, same "wins over `fills`, mutually exclusive with
/// `gradients`" posture the `gradient` lookup just above already has for
/// `a:lin` (a shape's own `a:gradFill` is either `a:lin` or `a:path`,
/// never both, so a given shape id never appears in both `gradients` and
/// this table). Reaches [`PathKind::Rect`]/[`PathKind::Ellipse`] only —
/// the same "extend the two most common kinds first" incremental order
/// `gradients` itself originally shipped with before later runs added the
/// straight-edge-polygon/`RoundRect` arms; extending those to
/// `path_gradients` too is a disclosed, not-yet-done follow-up. Every
/// pre-existing entry point passes `&[]` (behavior-identical); only the
/// richest `..._line_ends_and_shadows` entry points below (extended in
/// place, same posture as `soft_edges` just above) pass a real list.
#[allow(clippy::too_many_arguments)]
fn paint_scene(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    custom_paths: &[(ObjectId, CustomPath)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    glows: &[(ObjectId, GlowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
    // How an embedded WMF's own `META_CREATEFONTINDIRECT` face
    // names resolve to real font bytes
    // (`crate::wmf::WmfFaces`). This crate bundles no fonts, so a
    // metafile carrying a text record can only be painted with a
    // resolver the caller supplies; the narrower
    // `render_scene_png_with_*` entry points, which have no font
    // parameter of their own to derive one from, pass
    // `crate::wmf::NoFaces` and therefore leave such a metafile on
    // the hatch placeholder.
    metafile_faces: &dyn crate::wmf::WmfFaces,
    background_path_gradient: Option<&PathGradient>,
    // Shapes under `a:scene3d` (`xenon_core::theme::resolve_slide_shape3d`): each paints its own fill and outline into a layer that is lit by its rig, material and bevel
    // ([`crate::light3d`]) before it is laid over the canvas. Its text is drawn afterwards, unlit, as PowerPoint draws it.
    shape3d: &[(ObjectId, Shape3dPaint)],
) -> Result<RgbaBuf, RasterError> {
    let w = px_dimension(resolved.slide_w_emu, scale_fx).ok_or(RasterError::InvalidDimensions)?;
    let h = px_dimension(resolved.slide_h_emu, scale_fx).ok_or(RasterError::InvalidDimensions)?;
    // SPEC-14 "render pixels" ceiling (16384px/edge, 2^28px area,
    // `pixel_cap`) — checked against the *resolved* device-pixel size,
    // before the scene is even built, let alone before
    // `TinySkiaBackend::begin` allocates the real pixel buffer. See
    // `crate::raster::check_pixel_cap`'s own doc comment for the full
    // account of why this was previously unguarded (App H A10).
    crate::raster::check_pixel_cap(w, h)?;

    let scene = build_scene_with_kinds_and_scale(resolved, kinds, scale_fx);
    // A slide whose height the export rounds up draws its shapes' edges on PowerPoint's staircase ([`odd_height_row_offset`]).
    let odd_height_up = canvas_rounds_height_up(resolved.slide_h_emu, h, scale_fx);
    let mut backend = TinySkiaBackend::default();
    backend.begin(w, h, background)?;
    // `p:bg/p:bgPr/a:gradFill` (`xenon_core::theme::
    // resolve_slide_background_gradient`, SPEC-04's own background chain
    // applied to the gradient-fill choice instead of the solid-color one)
    // — painted immediately after `begin`'s own solid `background` fill
    // and, deliberately, *before* `background_image` just below: a
    // background image, when present, still paints on top of (and, being
    // an opaque full-canvas stretch/tile, effectively replaces) this
    // gradient — the same "image is the topmost of the three background
    // layers" priority `xenon_core::render::SlideSceneWithFills::
    // background_gradient`'s own doc comment already states. Reuses
    // [`RasterBackend::fill_quad_gradient`] unchanged, no new backend
    // primitive needed — the exact same full-canvas axis-aligned
    // `QuadPath` `background_image`'s own untiled stretch path builds
    // just below, handed to the identical per-shape gradient-fill
    // primitive a shape's own `a:gradFill` already paints with (`gradient`
    // further down this function's own paint loop): the gradient axis
    // spans that quad's own device-space AABB (here, the whole canvas)
    // projected along the gradient's own `angle_60000ths`, so a
    // `90`-degree (`5_400_000`) axis paints exactly the top-to-bottom
    // transition ECMA-376 describes.
    if let Some(gradient) = background_gradient {
        #[allow(clippy::cast_precision_loss)]
        let (w_f32, h_f32) = (w as f32, h as f32);
        let full_canvas = QuadPath {
            corners: [(0.0, 0.0), (w_f32, 0.0), (w_f32, h_f32), (0.0, h_f32)],
        };
        backend.fill_quad_gradient(&full_canvas, gradient);
    }
    // `background_gradient`'s own `a:path path="circle"` sibling, at the
    // identical point in the paint order and on the identical full-canvas
    // quad — only the backend primitive differs
    // ([`RasterBackend::fill_quad_path_gradient`] instead of
    // `fill_quad_gradient`), exactly the way a *shape's* own `a:path`
    // gradient already reuses that primitive further down this same paint
    // loop. `xenon_core` guarantees at most one of the two is `Some`
    // (`CT_GradientFillProperties`' `EG_ShadeProperties` is a choice, and
    // both fields come from one chain walk returning one enum — see
    // `xenon_core::render::SlideSceneWithFills::background_path_gradient`),
    // so these two blocks can never double-paint the canvas; they are
    // written as two independent `if let`s rather than an `else` so that
    // guarantee lives in one place (the resolver) instead of being
    // re-asserted here.
    if let Some(gradient) = background_path_gradient {
        #[allow(clippy::cast_precision_loss)]
        let (w_f32, h_f32) = (w as f32, h as f32);
        let full_canvas = QuadPath {
            corners: [(0.0, 0.0), (w_f32, 0.0), (w_f32, h_f32), (0.0, h_f32)],
        };
        backend.fill_quad_path_gradient(&full_canvas, gradient);
    }
    // `p:bg/p:bgPr/a:blipFill` (`xenon_core::image::
    // resolve_slide_background_image`, SPEC-04's own background chain
    // applied to the picture-fill choice instead of the solid-color
    // one) — painted immediately after `begin`'s own solid `background`
    // fill and before any shape, exactly like a picture shape's own
    // `images` entry (see this function's own sibling entry point's doc
    // comment): decode PNG first, JPEG on PNG failure, same two-decoder
    // dispatch. Undecodable bytes (neither format recognized, or a
    // decode failure) simply leave `background`'s own solid fill as the
    // base layer — never a panic, never a partially-painted canvas.
    // `background_tile` (`xenon_core::theme::bg_blip_fill_tile`'s own
    // `a:tile` read, `None` for the ordinary `a:stretch`/absent case)
    // switches this to a repeating grid of tiles instead of one
    // full-canvas-quad stretch — see [`paint_tiled_background`]'s own doc
    // comment for the full account (`tl`-alignment only, `flip` ignored,
    // a defensive tile-count cap). `paint_tiled_background` itself falls
    // back to `false` on any degenerate input (zero/negative tile size,
    // too many tiles), in which case this still runs the stretch branch
    // below — `fill_quad_image`'s own affine map onto [`bg_fill_rect_quad`]'s
    // own resolved quad is exactly ECMA-376's "stretch to fill" background
    // semantics (`a:stretch/a:fillRect`), including that element's own
    // `l`/`t`/`r`/`b` inset (`background_fill_rect`,
    // `xenon_core::theme::bg_blip_fill_fill_rect`/
    // `bg_style_slot_blip_fill_rect`, `None`/absent defaulting to
    // [`BgFillRect::ZERO`] — the pre-existing, unconditional full-canvas
    // stretch, unchanged for every background that authors no `a:fillRect`
    // inset at all).
    if let Some(bg_bytes) = background_image {
        if let Some(mut image) =
            crate::image::decode_png(bg_bytes).or_else(|| crate::image::decode_jpeg(bg_bytes))
        {
            // `a:blip/a:duotone` (ECMA-376 §20.1.8.23, resolved to its own
            // two endpoint colors by `xenon_core::theme::
            // bg_style_slot_blip_duotone`) — a whole-image recolor onto the
            // source's own luminance ramp, applied once here, immediately
            // after decode and *before* either paint branch below, so the
            // stretch and tile paths recolor identically and each decoded
            // pixel is transformed exactly once regardless of how many
            // tiles it is later painted into. This is the exact call-site
            // shape `ImageCrop::grayscale` -> `apply_grayscale` already has
            // for a picture shape's own `a:grayscl` (further down this same
            // function's paint loop): resolve in `xenon-core`, carry a
            // typed value, apply to the decoded premultiplied buffer at
            // paint time. `None` — the overwhelmingly common case, every
            // background whose blip authors no `a:duotone` at all — leaves
            // the decoded pixels untouched, REL-REQ-5.
            if let Some(duotone) = background_duotone {
                crate::image::apply_duotone(&mut image.premultiplied_rgba, duotone);
            }
            // `a:blip/a:alphaModFix@amt` (`xenon_core::theme::
            // bg_blip_fill_alpha_mod_fix`) -- the background image's own
            // opacity, applied here for the same reason `background_duotone`
            // is: once, immediately after decode and before either paint
            // branch, so the stretch and tile paths agree and each decoded
            // pixel is transformed exactly once no matter how many tiles it
            // is later painted into. Ordered *after* the duotone recolor,
            // matching `decode_paintable_image`'s own "colour transform
            // first, opacity last" order for a `p:pic`/shape fill blip.
            // `None` -- every background that authors no `a:alphaModFix` --
            // leaves the decoded pixels untouched, REL-REQ-5.
            if let Some(pct1000) = background_alpha_pct1000 {
                crate::image::apply_alpha_mod_fix(&mut image.premultiplied_rgba, pct1000);
            }
            // ECMA-376 `a:tile`'s repeat period is the image's own
            // *native* size, which is what its bytes declare as their
            // physical resolution (PNG `pHYs` / JPEG JFIF density) --
            // not its pixel count at an assumed 96 DPI. Read from the
            // undecoded bytes, since neither decoder carries the field
            // through; `None` (no such metadata, or metadata declaring
            // no physical unit) keeps the previous 96-DPI assumption.
            // See `crate::image::ImageDensity` for the measurement that
            // motivates this.
            let density = crate::image::image_density(bg_bytes);
            let tiled = background_tile.is_some_and(|tile| {
                paint_tiled_background(&mut backend, w, h, &image, tile, scale_fx, density)
            });
            if !tiled {
                // ECMA-376 `a:stretch/a:fillRect` (`background_fill_rect`,
                // `None`/absent defaulting to `BgFillRect::ZERO`, exactly
                // this crate's own pre-existing unconditional full-canvas
                // stretch): the whole, uncropped image stretches to fill
                // the canvas shrunk by `fill_rect`'s own four percentages,
                // not the full canvas itself -- see [`bg_fill_rect_quad`]'s
                // own doc comment for the exact quad and clamping.
                let fill_rect = background_fill_rect.copied().unwrap_or(BgFillRect::ZERO);
                let quad = bg_fill_rect_quad(w, h, &fill_rect);
                backend.fill_quad_image(&quad, &image);
            }
        }
    }
    for node in paint_order(&scene) {
        let SceneNode::Path {
            quad_px,
            quad_subpx,
            src,
            kind,
            ..
        } = node
        else {
            continue; // no other node kind is ever built in this slice
        };
        backend.end_shape_fills();
        backend.end_lit_layer();
        let Some(corners) = quad_f32(quad_px) else {
            continue; // degenerate/out-of-range coordinates
        };
        let quad = QuadPath { corners };
        // A picture is placed by its own rounding, not by the staircase ([`odd_height_row_offset`]): remember where it goes.
        let unshifted_quad = quad;
        let quad = if odd_height_up {
            odd_height_quad(&quad)
        } else {
            quad
        };
        // The same box at its true fractional device position, used for
        // *stroke* geometry and only when the shape's own resolved
        // [`StrokeStyle::subpixel_position`] asks for it (see that
        // field's doc comment for the real-PowerPoint evidence, and
        // [`quad_subpx_f32`] for the conversion). Falls back to the
        // whole-pixel `quad` if any coordinate is out of f32's exact
        // range — the same defensive posture `quad_f32` itself takes,
        // never a silently imprecise stroke.
        // **Strokes only, and that is measured, not conservatism.**
        // Extending this quad to the ELLIPSE arm's own fills -- image,
        // gradient, path-gradient and solid alike -- was A/B'd over all
        // 3 383 ground-truth points and costs **`+1.7103`**: 306 points
        // move, and the handful that improve are worth hundredths where
        // the many that worsen are worth hundredths each as well.
        // `lo_sd_crop-to-shape`, the fixture that motivated it, gains
        // only `-0.054` of its `0.440`.
        //
        // The reading that motivated it is real and still is: that
        // slide's ellipse box is `593.71px` tall and this whole-pixel
        // quad makes it `594`, which at the ellipse's flat top and
        // bottom moves the edge up to 3px sideways -- measured against
        // that deck's own export, this engine's left edge sits `1.16px`
        // outside PowerPoint's on average where LibreOffice's sits
        // within `0.05px`. What the A/B says is that PowerPoint snaps a
        // filled shape to the pixel grid far more often than it does
        // not, so paying 3px on one slide's ellipse buys less than
        // whole-pixel snapping earns everywhere else. A fix for that
        // slide has to be narrower than "fills go subpixel".
        let subpixel_quad = quad_subpx_f32(quad_subpx).map_or(quad, |c| QuadPath { corners: c });
        // **A shape rotated by anything but a multiple of 90 degrees is not on the pixel grid at all.** PowerPoint does not snap it (an axis-aligned
        // one does) and draws it a fixed `(+3/32, +5/32)` px from its exact geometry: see [`slanted_shape_quad`]. Fills, outlines and arrowheads all
        // follow the quad, so they get the exact corners, moved.
        let slanted = slanted_shape_quad(&subpixel_quad);
        let image_quad = slanted.unwrap_or(unshifted_quad);
        let (quad, subpixel_quad) = match slanted {
            Some(placed) => (placed, placed),
            None => (quad, subpixel_quad),
        };
        // SPEC-17 OLE/embedded-object "framed placeholder": checked
        // before any of `fill`/`gradient`/`images`/`stroke`/`glyph_runs`
        // and, when it matches, replaces every one of them for this node
        // — a `p:graphicFrame` (the only node type ever placed in
        // `ole_placeholders`, `xenon_core::shape_kind::
        // slide_ole_object_ids`) has no `p:spPr` at all, so unlike a
        // picture's own `image_painted` (which still falls through to the
        // shared default stroke below), there is no legitimate fallback
        // paint step to run afterward for one of these nodes — `continue`
        // skips the rest of this node's own loop body outright, same
        // "nothing else about this node's paint is real" posture
        // `crate::shape_kind::slide_unpaintable_ids`'s own doc comment
        // already established for why a `GraphicFrame` must never reach
        // the ordinary per-shape paint logic unfiltered.
        //
        // **A resolved legacy-VML preview wins over the deterministic
        // grid tile, this round** (SPEC-17 MEDIA-REQ-3's own "poster
        // honesty" placeholder, scoped correctly to the genuinely-no-
        // preview case): `images` now carries a real entry for exactly
        // the OLE frames `xenon_core::image::
        // resolve_slide_ole_preview_images` resolved a `vmlDrawing`
        // preview for (that function's own doc comment has the full
        // mechanism) — checked here, via the identical
        // [`decode_paintable_image`] dispatch an ordinary `p:pic` decodes
        // through (a real WMF-format legacy preview, `Test_Examples/pptx/
        // poi_45541_Footer.pptx` slide8's own `ppt/media/image2.wmf`,
        // must reach the same metafile-hatch fallback a plain `p:pic`
        // with identical bytes would, not some OLE-specific alternative).
        // An id in `ole_placeholders` with no `images` entry at all, or
        // one whose bytes [`decode_paintable_image`] itself cannot make
        // sense of, still falls through to `ole_object_placeholder`'s
        // grid tile exactly as before this addition.
        //
        // **Only a *real* decode counts as a preview here**
        // ([`decode_real_image`], not [`decode_paintable_image`]). The
        // difference is the metafile-hatch fallback: a resolved preview
        // whose bytes are a metafile no decoder in this crate can read
        // would otherwise arrive as `Some(metafile_placeholder())`, and
        // this branch would paint SPEC-17 MEDIA-REQ-3's saturated orange
        // *metafile* hatch over an OLE frame whose own honest
        // placeholder is `ole_object_placeholder`'s pale grid.
        //
        // Which of the two is right is measured, not argued.
        // `poi_bug64693.pptx` is an OLE package icon whose VML preview is
        // exactly such an undecodable metafile; against PowerPoint's own
        // render of it, the grid scores blurred mean absolute error 1.012
        // and the hatch 1.157 -- PowerPoint draws a small icon on white,
        // and the pale grid is simply closer to that than a block of
        // orange stripes. The grid is also the more accurate statement:
        // "an OLE object we did not render", which is what the frame is,
        // rather than "a metafile we could not read", which describes
        // only the preview we went looking for.
        //
        // This is deliberately scoped to the OLE branch. An ordinary
        // `p:pic` whose blip is an unreadable metafile has no OLE frame
        // to describe and keeps the hatch exactly as before.
        if ole_placeholders.contains(&src.id) {
            let preview = images
                .iter()
                .find(|(id, _, _)| *id == src.id)
                    .and_then(|(_, raw_bytes, crop)| {
                        decode_real_image(
                            raw_bytes,
                            *crop,
                            scale_fx,
                            metafile_faces,
                            picture_device_size(&quad, crop),
                        )
                    });
            match &preview {
                Some(image) => backend.fill_quad_image(&image_quad, image),
                None => backend
                    .fill_quad_image(&image_quad, &crate::placeholder::ole_object_placeholder()),
            }
            continue;
        }
        let fill = fills.iter().find(|(id, _)| *id == src.id).map(|&(_, f)| f);
        // `EG_FillProperties` is a choice group — a shape's fill is never
        // both a solid color and a gradient — so a `gradients` entry, if
        // present, always wins over `fills` rather than the two being
        // composed or independently checked.
        let gradient = gradients
            .iter()
            .find(|(id, _)| *id == src.id)
            .map(|(_, g)| g);
        // `a:path` sibling of `gradient` just above -- mutually exclusive
        // with it per shape (see this function's own `path_gradients` doc
        // comment), so no precedence rule is needed between the two; both
        // are checked below wherever `gradient` already is.
        let path_gradient = path_gradients
            .iter()
            .find(|(id, _)| *id == src.id)
            .map(|(_, g)| g);
        // No `map_or(Rgba8::BLACK, ...)` fallback (the pre-fix behavior):
        // a shape absent from `strokes` (no resolvable line color at any
        // inheritance level -- direct `a:ln`, `p:style/a:lnRef`, or
        // placeholder-chain line) now paints no stroke at all, the same
        // "absent = no paint, never a fabricated default" posture `fill`
        // just above already has. Real PowerPoint never draws a border
        // for a shape with no authored line either (ECMA-376: absence of
        // `a:ln` at every level means no line, not a default one) -- see
        // `xenon-core::render::SlideSceneWithFills::strokes`'s own doc
        // comment for the full account of the visual bug this closes.
        let stroke = strokes
            .iter()
            .find(|(id, _)| *id == src.id)
            .map(|&(_, s)| s);
        let width_emu = widths
            .iter()
            .find(|(id, _)| *id == src.id)
            .map_or(EMU_PER_PX_AT_SCALE_1, |&(_, w)| w);
        // A pen is a whole number of device pixels, except on a shape turned off the grid: PowerPoint draws that outline as a polygon of the pen's exact width, never under one pixel
        // (`gen_stroke_decks.py`'s squares at 5 to 85 degrees fit the nominal 1.333 / 2.667 px best, and a 0.25, 0.5 or 0.75 pt pen is 1.00 px of ink in `gen_stroke_thin_decks.py`'s,
        // where an unturned shape's 1 pt pen is 1 px and its 2 pt pen 3).
        #[allow(clippy::cast_precision_loss)]
        let width_px = if slanted.is_some() && width_emu > 0 {
            ((width_emu as f64 * scale_fx as f64
                / (EMU_PER_PX_AT_SCALE_1 as f64 * SCALE_FX_ONE as f64)) as f32)
                .max(1.0)
        } else {
            emu_to_px_scaled(width_emu, scale_fx) as f32
        };
        let style = styles
            .iter()
            .find(|(id, _)| *id == src.id)
            .map_or(StrokeStyle::default(), |&(_, s)| s);
        // Which geometry this shape's *stroke* paints on: the whole-pixel
        // `quad` (the default — real PowerPoint snaps an ordinary shape
        // outline onto the pixel grid) or the fractional `subpixel_quad`
        // (what PowerPoint does to a table's grid lines). See
        // [`StrokeStyle::subpixel_position`] for the measured evidence
        // behind both. Fills, images, gradients, text and shadows are
        // unaffected either way — they keep the whole-pixel `quad`.
        let stroke_quad_path = if style.subpixel_position {
            subpixel_quad
        } else {
            quad
        };
        // Painted before fill/stroke (a picture's own image content sits
        // where a shape's `fill` would; its own stroke, if any, is still
        // a border painted on top by the `match kind` block below) —
        // decoded here, per shape, from the shape's own raw bytes via the
        // shared [`decode_paintable_image`] dispatch (see this function's
        // own sibling entry point's doc comment for why decode happens at
        // this layer, not upstream, and that helper's own doc comment for
        // the exact PNG/JPEG/GIF/metafile-hatch dispatch order). `image`
        // then gates `fill`/`gradient` below out entirely wherever it is
        // `Some`: today a shape's `images`/`fills`/`gradients` entries
        // never actually coexist in practice (`xenon-core::theme`'s own
        // fill/gradient collectors explicitly skip `ShapeNode::Picture`,
        // and gate a direct `a:blipFill` shape out of fill/gradient
        // resolution too), but that is an invariant enforced in a
        // *different crate*, not by this function's own logic — this
        // explicit skip makes "an image (real or placeholder), if
        // resolved, always wins over a fill/gradient for the same shape"
        // a real property of this code, not merely an accident of what
        // today's only caller happens to ever supply. Decoded once,
        // painted per-`PathKind` arm below (not eagerly here) so
        // `PathKind::Ellipse` can route to [`RasterBackend::
        // fill_quad_ellipse_image`], every straight-edge polygon/arrow
        // kind can route to [`RasterBackend::fill_quad_polygon_image`],
        // and `PathKind::RoundRect` can route to [`RasterBackend::
        // fill_quad_round_rect_image`], instead of the always-rectangular
        // [`RasterBackend::fill_quad_image`] that only `PathKind::Rect`
        // still uses unconditionally (`fill_quad_image`'s own doc comment
        // names it as the one kind with no narrower outline to clip to).
        let image = images
            .iter()
            .find(|(id, _, _)| *id == src.id)
            .and_then(|(_, raw_bytes, crop)| {
                decode_paintable_image(
                    raw_bytes,
                    *crop,
                    scale_fx,
                    metafile_faces,
                    picture_device_size(&quad, crop),
                )
            })
            .map(|mut img| {
                // `a:softEdge` on a PICTURE: the ring stack below is a
                // solid-fill model and cannot express this, so the
                // image's own alpha is attenuated instead, on the same
                // eight bands -- see `feather_image_soft_edge`.
                if let Some((_, se)) = soft_edges.iter().find(|(id, _)| *id == src.id) {
                    if se.rad_emu > 0 {
                        feather_image_soft_edge(&mut img, &quad, se.rad_emu, scale_fx);
                    }
                }
                img
            });
        // Outer drop shadow (`a:outerShdw`): painted immediately BEFORE
        // this shape's own image/fill/stroke, so the opaque shape covers
        // the ring stack's inner half — PowerPoint-equivalent occlusion
        // for free (an outer shadow never shows through the shape's own
        // interior). Gated on the shape actually painting some interior
        // of its own (image/gradient/fill): an unfilled outline-only
        // shape would otherwise show the rings' inner half through its
        // own transparent interior, which real PowerPoint never does
        // (its outline-only shadow silhouette is a deliberately narrower
        // case this v1 slice does not paint at all).
        if let Some((_, shadow)) = shadows.iter().find(|(id, _)| *id == src.id) {
            if image.is_some() || gradient.is_some() || path_gradient.is_some() || fill.is_some() {
                paint_outer_shadow(
                    &mut backend,
                    &quad,
                    *kind,
                    shadow,
                    scale_fx,
                    src.local_ext,
                    custom_paths,
                    // A drop shadow is the silhouette blurred in place -- the silhouette of
                    // the fill AND its line: PowerPoint's shadow of a SmartArt box with a
                    // 4 px white line has its edge `dist` past the line's OUTER edge, so
                    // the silhouette grows by half the line's width.
                    if stroke.is_some() {
                        width_px / 2.0
                    } else {
                        0.0
                    },
                );
            }
        }
        // Glow (`a:glow`): painted in exactly the same place and for
        // exactly the same reason as the drop shadow just above -- before
        // this shape's own image/fill/stroke, so the opaque shape covers
        // the stack's inner half and the halo only ever shows outside the
        // silhouette, which is what PowerPoint draws. Gated the same way
        // too: a shape that paints no interior of its own would otherwise
        // show the halo's inner half through itself.
        if let Some((_, glow)) = glows.iter().find(|(id, _)| *id == src.id) {
            if image.is_some() || gradient.is_some() || path_gradient.is_some() || fill.is_some() {
                paint_glow(
                    &mut backend,
                    &quad,
                    *kind,
                    glow,
                    scale_fx,
                    src.local_ext,
                    custom_paths,
                );
            }
        }
        // A shape under `a:scene3d` is LIT ([`crate::light3d`]). Its shadow and glow are already on the canvas; from here to the end of the `match` its own fill and outline go into a layer
        // of their own, which is lit and laid over the canvas before the shape's text is drawn. The lights turn with the shape (a shape turned half way round has its dark edge on top in
        // PowerPoint's export) and a flip moves nothing, so the turn is read off the quad's top edge, with a horizontal flip taken back out.
        if let Some((_, lit)) = shape3d.iter().find(|(id, _)| *id == src.id) {
            let top = (
                quad.corners[1].0 - quad.corners[0].0,
                quad.corners[1].1 - quad.corners[0].1,
            );
            let turn = top.1.atan2(top.0).to_degrees() + if src.flip_h { 180.0 } else { 0.0 };
            let bevel = lit.bevel.map(|b| {
                (
                    b.preset,
                    emu_to_px_subpixel(b.width_emu, scale_fx),
                    emu_to_px_subpixel(b.height_emu, scale_fx),
                )
            });
            backend.begin_lit_layer(
                *lit,
                LitGeometry {
                    bevel,
                    shape_turn_deg: turn,
                    solid_base: image.is_none() && gradient.is_none() && path_gradient.is_none(),
                },
            );
        }
        // Soft edges (`a:softEdge`): unlike `shadows` just above, this
        // *replaces* the shape's own ordinary crisp fill rather than
        // painting alongside it — see `paint_scene`'s own doc comment for
        // the full account and `paint_soft_edge_fill`'s own doc comment
        // for the ring-stack technique. Gated the same defensive way
        // every other resolved-paint-parameter lookup in this function
        // already is (`rad_emu > 0`: an authored-but-zero radius is a
        // real, if degenerate, "no visible blur" case, not a bug), plus
        // `image.is_none() && gradient.is_none()`: only a solid-color
        // fill's own ring stack is built here (a disclosed v1 scope gap —
        // gradient/image soft edges still paint their old crisp fill,
        // unblurred, since feathering those needs an alpha-aware backend
        // primitive this slice does not add).
        let soft_edge_fill = if image.is_none() && gradient.is_none() && path_gradient.is_none() {
            soft_edges
                .iter()
                .find(|(id, _)| *id == src.id)
                .filter(|(_, se)| se.rad_emu > 0)
                .and_then(|(_, se)| fill.map(|f| (f, se.rad_emu)))
        } else {
            None
        };
        // From here to the end of the `match`, the fills are this shape's own interior: they take PowerPoint's edge sampling ([`crate::gdip`]) from the shape's exact geometry, which is
        // the quad with the placement shift of a slanted shape taken back out. **Not on a slide whose canvas is taller than the slide** ([`odd_height_row_offset`]): that staircase of
        // quarter-pixel row offsets was measured and tuned against `tiny_skia`'s coverage, and the sampler (which already rounds an edge up to the next quarter row of its own) puts
        // `lo_oox_tdf144742_funnel`'s curved edges a further 0.07 units off.
        // **Nor a chart's own line segment**: PowerPoint's chart renderer draws it at its float position with an exact pen, not the shape pipeline's whole-pixel pen centred on pixel centres
        // (`poi_line-chart`: +0.020 with it).
        if odd_height_up || matches!(kind, PathKind::ChartLineSegment { .. }) {
            backend.end_shape_fills();
        } else {
            backend.begin_shape_fills(if slanted.is_some() {
                (SLANT_OFFSET_X, SLANT_OFFSET_Y)
            } else {
                (0.0, 0.0)
            });
        }
        match kind {
            PathKind::Rect => {
                // The true (possibly rotated/flipped) quad, not the AABB
                // (RN-REQ-16): a shape with no rotation anywhere in its
                // ancestor chain has quad_px == rect_px's four corners,
                // so this renders identically to the old rect path in
                // that (common) case and correctly slanted otherwise.
                if let Some((fill, rad_emu)) = soft_edge_fill {
                    paint_soft_edge_fill(
                        &mut backend,
                        &quad.corners,
                        fill,
                        rad_emu,
                        scale_fx,
                        false,
                    );
                } else if let Some(image) = &image {
                    backend.fill_quad_image(&image_quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_gradient(&quad, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_path_gradient(&quad, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad(&quad, fill);
                }
                if let Some(stroke) = stroke {
                    // `stroke_quad_path`, not `quad`: a stroke paints at
                    // its true fractional device position (this run's
                    // subpixel-stroke slice — see `quad_subpx_f32`). The
                    // fill above deliberately keeps the whole-pixel
                    // `quad`; the two differ by at most half a device
                    // pixel, which a >=1px stroke centred on the true
                    // edge covers either way.
                    backend.stroke_quad(&stroke_quad_path, stroke, width_px, style);
                    // Connector arrowheads (`a:ln/a:headEnd`/`a:tailEnd`,
                    // [`LineEndArrows`]'s own v1 scope) -- only reachable
                    // here, `PathKind::Rect`, since that is the only kind
                    // a connector ever resolves to (no dedicated `PathKind`
                    // exists for a line/connector preset). `quad.corners[0]`
                    // (`TL`) and `quad.corners[2]` (`BR`) are exactly the
                    // `straightConnector1` preset's own local `(0,0)`/
                    // `(w,h)` line endpoints mapped through this shape's
                    // full resolved transform (RN-REQ-16: correct under
                    // rotation, not just the axis-aligned case), same
                    // "already-baked-in ancestor transform" posture every
                    // other `quad`-based paint step in this match already
                    // relies on -- painted in the shape's own `stroke`
                    // color (never a fabricated default), same "absent =
                    // no paint" posture the color/gradient/image lookups
                    // above already have.
                    if let Some(&(_, ends)) = line_ends.iter().find(|(id, _)| *id == src.id) {
                        let head_tip = quad.corners[0];
                        let tail_tip = quad.corners[2];
                        if ends.head {
                            if let Some(tri) =
                                arrowhead_triangle_points(head_tip, tail_tip, width_px)
                            {
                                backend.fill_triangle(tri, stroke);
                            }
                        }
                        if ends.tail {
                            if let Some(tri) =
                                arrowhead_triangle_points(tail_tip, head_tip, width_px)
                            {
                                backend.fill_triangle(tri, stroke);
                            }
                        }
                    }
                }
            }
            PathKind::Ellipse => {
                // The ellipse inscribed in quad's true parallelogram
                // (RN-REQ-16 extended to this preset) — an unrotated
                // shape's quad equals its AABB corners, so this renders
                // identically to the old bounding-box-only ellipse path
                // in that (common) case and correctly slanted otherwise.
                if let Some((fill, rad_emu)) = soft_edge_fill {
                    paint_soft_edge_fill(
                        &mut backend,
                        &quad.corners,
                        fill,
                        rad_emu,
                        scale_fx,
                        true,
                    );
                } else if let Some(image) = &image {
                    backend.fill_quad_ellipse_image(&image_quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_ellipse_gradient(&quad, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_ellipse_path_gradient(&quad, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_ellipse(&quad, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_ellipse(&quad, stroke, width_px, style);
                }
            }
            PathKind::Diamond
            | PathKind::RightTriangle
            | PathKind::FlowChartInputOutput
            | PathKind::FlowChartManualOperation
            | PathKind::FlowChartPreparation
            | PathKind::FlowChartManualInput
            | PathKind::Dodecagon
            | PathKind::Pentagon
            | PathKind::Heptagon
            | PathKind::Decagon
            | PathKind::FlowChartOffpageConnector
            | PathKind::FlowChartPunchedCard
            | PathKind::FlowChartMerge
            | PathKind::FlowChartCollate => {
                // The straight-edge polygon inscribed in `quad`'s true
                // parallelogram (RN-REQ-16 extended to these presets the
                // same way it already covers `Ellipse`) — `polygon_points`
                // is `None` for `Rect`/`Ellipse`/`RoundRect` and for every
                // `adj`-bearing kind (`triangle` joined that set when it
                // stopped discarding its adjustment), none of which reach
                // this arm -- each has its own arm above/below. An empty
                // slice degrades to painting nothing rather than
                // panicking, which is precisely how listing a kind in two
                // arms fails: silently, and only in the render, since the
                // geometry accessors keep returning the right vertices.
                let points = kind.polygon_points().unwrap_or(&[]);
                if let Some((fill, rad_emu)) = soft_edge_fill {
                    // The straight-edge polygon's own *true* device-space
                    // vertices (`quad_polygon_device_points`, the identical
                    // affine map `fill_quad_polygon` itself uses for
                    // `points` below) — not `quad`'s bounding corners — so
                    // e.g. a diamond's soft edge follows its own diagonal
                    // silhouette, not a rectangular approximation of it.
                    let device_points = quad_polygon_device_points(&quad, points);
                    paint_soft_edge_fill(
                        &mut backend,
                        &device_points,
                        fill,
                        rad_emu,
                        scale_fx,
                        false,
                    );
                } else if let Some(image) = &image {
                    // The straight-edge polygon inscribed in `quad`, not
                    // the full rectangular quad — closes the "picture fill
                    // still uses the always-rectangular `fill_quad_image`"
                    // gap for this whole `PathKind` group
                    // ([`RasterBackend::fill_quad_polygon_image`]'s own
                    // doc comment), the fill-category counterpart of the
                    // `fill_quad_polygon_gradient` call just below.
                    backend.fill_quad_polygon_image(&quad, points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    // The same gap the inset-polygon arm below documents,
                    // closed here too: this whole group silently dropped
                    // an `a:path` radial to the shape's solid colour.
                    // Latent rather than observed — no fixture in this
                    // corpus pairs one of these presets with a path
                    // gradient — but it is the identical one-branch
                    // omission, and leaving it would mean knowingly
                    // shipping a defect just characterized next door.
                    backend.fill_quad_polygon_path_gradient(&quad, points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, points, stroke, width_px, style);
                }
            }
            PathKind::RoundRect { radius_pct1000 } => {
                // The rounded rectangle inscribed in `quad`'s true
                // parallelogram (RN-REQ-16 extended to this preset, same
                // as `Ellipse` above — see `crate::backend::
                // quad_round_rect_path`'s own doc comment for the full
                // rotation-correctness argument). `radius_pct1000` is the
                // shape's own resolved `adj` guide, ECMA's raw
                // `0..=100000` Pct1000 units (`xenon_core::shape_kind::
                // prst_geom_kind`'s own extraction) — converted to a
                // plain `adj/100000` fraction here, the one place in this
                // codebase OOXML Pct1000 units get resolved into a bare
                // float for a geometry parameter (mirrors `crate::
                // backend`'s own `let pct = |v: i32| v as f32 /
                // 100_000.0;` gradient-stop conversion), before crossing
                // into `RasterBackend`, which never sees raw OOXML units
                // for any other kind either (`local_points` above is
                // already resolved the same way).
                #[allow(clippy::cast_precision_loss)]
                let radius_pct = *radius_pct1000 as f32 / 100_000.0;
                if let Some(image) = &image {
                    // The rounded rectangle inscribed in `quad`, not the
                    // full rectangular quad -- closes the "picture fill
                    // still uses the always-rectangular `fill_quad_image`"
                    // gap for this preset too, using `quad_round_rect_path`
                    // (a genuinely different clip-path builder than
                    // `quad_polygon_path`) via
                    // [`RasterBackend::fill_quad_round_rect_image`], the
                    // fill-category counterpart of
                    // `fill_quad_round_rect_gradient` just below -- same
                    // already-resolved `radius_pct` fraction every other
                    // arm of this match already uses for this shape.
                    backend.fill_quad_round_rect_image(&quad, radius_pct, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_round_rect_gradient(&quad, radius_pct, gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_round_rect(&quad, radius_pct, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_round_rect(&quad, radius_pct, stroke, width_px, style);
                }
            }
            PathKind::RightArrow { .. } | PathKind::LeftArrow { .. } => {
                // A real per-shape `w`/`h` formula, not a fixed point
                // list (`PathKind::arrow_points`'s own doc comment has
                // the full fetched-formula derivation). Pre-rotation,
                // pre-flip: the AABB derived from `quad`'s own corners
                // would be wrong here for a rotated arrow, since rotation
                // is folded into `quad` and not into the extent.
                // `arrow_points` is `None` only for a degenerate non-
                // positive extent (or a kind other than these two, which
                // never reaches this arm) — falls back to a zero-area
                // point list, painting nothing, same "degrade, don't
                // panic" posture the polygon arm's own empty-slice
                // fallback above already has.
                //
                // **`device_ext`, not `local_ext`: the box the shape
                // actually occupies, after any ancestor group's
                // child-space remap.** These formulas turn on `ss =
                // min(w, h)`, and that is the one term a remap can
                // change the meaning of. A UNIFORM remap cannot: `ss` and
                // `w` scale together, so the head's own `ss * a2 / (100000
                // * w)` share of the width is identical either way, and
                // every arrow outside a remapping group is likewise
                // unaffected (`device_ext` returns the authored extent
                // unchanged for one). A NON-UNIFORM remap can, and
                // PowerPoint resolves it against the remapped box.
                //
                // Measured on `Test_Examples/pptx/poi_63200.pptx`, whose
                // group stretches its children 14.86x in x against
                // 10.17x in y. Its `rightArrow` authors no `a:avLst`, so
                // both adjusts are the 50000 default. Against the
                // authored 353445x243949 box the head is `ss/w * 0.5` =
                // 34.5% of the width; against the remapped box it is
                // 23.6%. On the 96-DPI export that places the head's own
                // notch at x 1077 and x 1137 respectively: PowerPoint
                // puts it at 1138, LibreOffice at 1137, and this engine
                // put it at 1077.
                let (w, h) = resolved.device_ext(src.id).unwrap_or(src.local_ext);
                let points = kind.arrow_points(w, h).unwrap_or([(0.0, 0.0); 7]);
                if let Some(image) = &image {
                    // The arrow outline inscribed in `quad`, not the full
                    // rectangular quad — the exact same
                    // `fill_quad_polygon_image` primitive the polygon-kind
                    // arm above now uses; `points` here just comes from
                    // the real per-shape `arrow_points` formula instead of
                    // a fixed vertex list, but both already share the
                    // identical centered `[-1,1]^2` local frame
                    // `fill_quad_polygon_image` expects.
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::CurvedConnector2
            | PathKind::CurvedConnector3 { .. }
            | PathKind::CurvedConnector4 { .. }
            | PathKind::CurvedConnector5 { .. }
            // Round 10: `bentConnector3`/`bentConnector5` join this arm
            // unchanged. Their paths are straight-segment polylines, but
            // `PathKind::curve_points` emits them in the identical cubic
            // encoding (a line is exactly a cubic with control points at
            // the one-third/two-thirds marks), and their own real
            // `<a:path fill="none">` gives them the same never-filled,
            // stroke-plus-arrowheads contract this arm already
            // implements -- so they need no separate arm and no new
            // backend entry point.
            | PathKind::BentConnector3 { .. }
            | PathKind::BentConnector5 { .. }
            // `rightBrace` joins this arm on exactly the same terms as
            // the connectors above, and for the same two reasons: its own
            // real `<a:path fill="none">` makes it never-filled no matter
            // how the shape's fill resolved, and `PathKind::curve_points`
            // hands it over in the identical polyline-of-exact-cubics
            // encoding. What it *stops* doing is what the confirmed bug
            // was: routed through `PathKind::Rect` below it stroked the
            // brace's bounding box, painting a rectangle for a brace
            // (`PathKind::RightBrace`'s own doc comment names the
            // fixture). It is not a connector, so it never appears in
            // `line_ends` and the arrowhead block below is simply not
            // entered for it — the same way a `bentConnector*` with no
            // authored `a:headEnd`/`a:tailEnd` already skips it.
            | PathKind::RightBrace { .. }
            // Round 11: `line`/`straightConnector1` join this arm
            // on the same terms. Their path is the degenerate case
            // of `bentConnector*`'s polyline -- one straight
            // segment, `(l,t)` to `(r,b)` -- carried in the
            // identical cubic encoding, and their own real
            // `<a:path fill="none">` gives them the identical
            // never-filled, stroke-plus-arrowheads contract. What
            // changes is what they *stop* doing: routed through
            // `PathKind::Rect` below they were stroking the box's
            // four edges, painting a rectangle for a line (see
            // `PathKind::Line`'s own doc comment for the confirmed
            // fixture). The arrowhead handling here is a strict
            // improvement on that arm's too: `quad.corners[0]`/
            // `[2]` were already the right tips, and for a
            // straight segment the tangent construction below
            // reduces to exactly the corner-to-corner direction
            // that arm used, so nothing regresses.
            | PathKind::Line => {
                // The confirmed bug this round fixes (`Test_Examples/pptx/
                // lo_oox_curvedConnectors.pptx` slide1's two `p:cxnSp`
                // connectors): real per-shape cubic-Bezier control points
                // (`PathKind::curve_points`'s own doc comment has the full
                // fetched-formula derivation), not the `PathKind::Rect`
                // bounding-box fallback these two presets previously fell
                // through to. `local_ext` (not `quad`'s own AABB) for the
                // identical reason the arrow arm above already states.
                //
                // Deliberately never filled: every `curvedConnector*`
                // preset's own real `<a:pathLst><a:path fill="none">`
                // declares no fill sub-path at all (`PathKind::
                // CurvedConnector2`'s own doc comment) — so `image`/
                // `gradient`/`fill`, however resolved for this shape, are
                // simply never reached here, unlike every other arm in
                // this match.
                let (w, h) = src.local_ext;
                if let Some(points) = kind.curve_points(w, h) {
                    if let Some(stroke) = stroke {
                        backend.stroke_quad_curve(&quad, &points, stroke, width_px, style);
                        // Connector arrowheads: `quad.corners[0]`/
                        // `quad.corners[2]` are still the right *tip*
                        // points (every `curvedConnector*` preset's own
                        // fetched path starts its `moveTo` at local `(l,t)`
                        // and ends its final segment at `(r,b)`, byte-
                        // identical to the straight-connector case the
                        // `PathKind::Rect` arm above uses) -- but unlike
                        // that arm, the *direction* the arrowhead points
                        // along must **not** reuse the straight corner-to-
                        // corner approximation: for a genuinely curved
                        // path the tangent at each endpoint generally
                        // differs from the straight line between the two
                        // endpoints (confirmed bug, `Test_Examples/pptx/
                        // lo_oox_curvedConnectors.pptx` slide1's two
                        // `curvedConnector3`/`curvedConnector5` tail
                        // arrows: a rotated-looking triangle plus a stray
                        // stroke "stem" poking out past it, both explained
                        // by the wrong direction leaving the curve's own
                        // terminal stroke pixels uncovered). Instead, use
                        // the curve's own adjacent control point --
                        // `points[1]` for the head end (`points[0]` is the
                        // start), `points[len-2]` for the tail end
                        // (`points[len-1]` is the end) -- which is exactly
                        // the standard cubic-Bezier tangent-at-endpoint
                        // construction (tangent at t=0 is `P1-P0`, at t=1
                        // is `P3-P2`), mapped into device space through
                        // `quad_polygon_device_points` (the identical
                        // local-to-device affine map `quad_curve_path`
                        // itself used to stroke this same curve just
                        // above, an affine map sends a Bezier's own
                        // tangent line to the mapped curve's tangent line
                        // exactly, so this is not an approximation).
                        if let Some(&(_, ends)) = line_ends.iter().find(|(id, _)| *id == src.id) {
                            let head_tip = quad.corners[0];
                            let tail_tip = quad.corners[2];
                            let device_points = quad_polygon_device_points(&quad, &points);
                            if ends.head {
                                if let Some(&other) = device_points.get(1) {
                                    if let Some(tri) =
                                        arrowhead_triangle_points(head_tip, other, width_px)
                                    {
                                        backend.fill_triangle(tri, stroke);
                                    }
                                }
                            }
                            if ends.tail {
                                let other = device_points
                                    .len()
                                    .checked_sub(2)
                                    .and_then(|i| device_points.get(i));
                                if let Some(&other) = other {
                                    if let Some(tri) =
                                        arrowhead_triangle_points(tail_tip, other, width_px)
                                    {
                                        backend.fill_triangle(tri, stroke);
                                    }
                                }
                            }
                        }
                    }
                } else if *kind == PathKind::Line {
                    // A `line`/`straightConnector1` in a zero-width
                    // or zero-height box -- how every perfectly
                    // horizontal or vertical connector is authored.
                    // `curve_points` returns `None` there (see its
                    // own `PathKind::Line` arm for the measured
                    // reason), and for this one kind that must not
                    // mean "paint nothing" the way it does for the
                    // curved and bent members above: the line is
                    // real and PowerPoint draws it. For a flattened
                    // box the bounding rectangle *is* the segment,
                    // so `PathKind::Rect`'s own whole-pixel stroke is
                    // exact rather than a fabricated outline -- and
                    // it is also crisper than the curve stroker,
                    // which would split a 1px rule across two rows
                    // at half intensity where PowerPoint snaps it to
                    // one. Same `stroke_quad_path`/corner-to-corner
                    // arrowhead pair that arm uses, for the same
                    // reasons its own comments give.
                    if let Some(stroke) = stroke {
                        backend.stroke_quad(&stroke_quad_path, stroke, width_px, style);
                        if let Some(&(_, ends)) =
                            line_ends.iter().find(|(id, _)| *id == src.id)
                        {
                            let head_tip = quad.corners[0];
                            let tail_tip = quad.corners[2];
                            if ends.head {
                                if let Some(tri) =
                                    arrowhead_triangle_points(head_tip, tail_tip, width_px)
                                {
                                    backend.fill_triangle(tri, stroke);
                                }
                            }
                            if ends.tail {
                                if let Some(tri) =
                                    arrowhead_triangle_points(tail_tip, head_tip, width_px)
                                {
                                    backend.fill_triangle(tri, stroke);
                                }
                            }
                        }
                    }
                }
            }
            PathKind::Snip1Rect { .. } | PathKind::Snip2SameRect { .. } => {
                // App K B.9's confirmed bug (`Test_Examples/pptx/
                // lo_oox_curvedConnectors.pptx` slide1's "Rectangle: Top
                // Corners Snipped 1", `snip2SameRect`): real per-shape
                // straight-line corner-cut vertices (`PathKind::
                // snip_points`'s own doc comment has the full fetched-
                // formula derivation), not the `PathKind::Rect` bounding-
                // box fallback this preset previously fell through to.
                // `local_ext` (not `quad`'s own AABB) for the identical
                // reason the arrow/curve arms above already state. Unlike
                // `curvedConnector*`, both these presets' own real
                // `<a:pathLst>` fills the region normally -- routed
                // through the exact same `fill_quad_polygon`/
                // `stroke_quad_polygon` primitives the arrow arm above
                // uses, `points` here just coming from a variable-length
                // `Vec` (5 vertices for `Snip1Rect`, 8 for
                // `Snip2SameRect`) instead of a fixed 7-element array —
                // both already share the identical centered `[-1,1]^2`
                // local frame every polygon-painting arm in this match
                // expects.
                let (w, h) = src.local_ext;
                let points = kind.snip_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            // Batch 13: `star8` joins unchanged — same contract, sixteen
            // vertices instead of ten or eight, and verified separable on
            // both axes (`PathKind::Star8`'s own doc comment).
            PathKind::Star5 { .. } | PathKind::Star4 { .. } | PathKind::Star8 { .. } => {
                // Round 9's second confirmed bug (`Test_Examples/
                // google_slides/gslides_003_shape_gallery_5sl.pptx`
                // slide 4's "Shape 5"): a five-pointed star, not the
                // `PathKind::Rect` bounding-box fallback this preset
                // previously fell through to (measured 27_966px in a
                // 235x236 bbox against a real PowerPoint export, where
                // the star covers ~32.6% of its box).
                //
                // Needs no `local_ext`, unlike the `Hexagon` arm below:
                // every `star5` guide is a fraction of `w` or of `h`
                // independently, with no `ss = min(w,h)` cross term
                // (`PathKind::Star5`'s own doc comment records the
                // check), so there is no per-shape `w`/`h` formula to
                // evaluate -- only the preset's own `adj`, which
                // `star_points` already carries.
                let points = kind.star_points().unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Parallelogram { .. }
            | PathKind::Corner { .. }
            | PathKind::DiagStripe { .. }
            | PathKind::HalfFrame { .. }
            | PathKind::NotchedRightArrow { .. }
            // Batch 10: `mathNotEqual` joins this arm unchanged. It is
            // one straight-edge contour like the rest, just a
            // 20-vertex one that weaves through both bars and the
            // slash rather than tracing a simple inset.
            | PathKind::MathNotEqual { .. }
            // Batch 15: `triangle` moves here from the generic
            // `polygon_points` arm. It is aspect-ratio independent, but
            // it carries an `adj` this engine used to discard, and this
            // arm is where `adj`-bearing straight-edge polygons live.
            //
            // One disclosed consequence of the move: the generic arm
            // above paints `soft_edge_fill` and this one does not, so a
            // `triangle` carrying `a:softEdge` would lose that blur. It
            // joins the `RoundRect`/arrow-preset soft-edge gap this
            // module already documents rather than opening a new one, and
            // it is unreachable on this corpus -- 0 of 135
            // triangle/arrow shapes across 5834 slide, layout and master
            // parts carry `a:softEdge`. Measured, not assumed.
            | PathKind::Triangle { .. }
            // Batch 13: `bentUpArrow` joins unchanged — one nine-vertex
            // straight-edge contour, and `ss`-dependent on *both* axes,
            // which is exactly what this arm's `local_ext` is for.
            | PathKind::BentUpArrow { .. } => {
                // Corpus sweep phase 2 batch 4 (`lo_sd_tdf114848.pptx`
                // slide 6's "L-Shape 11", "Diagonal Stripe 12", "Half
                // Frame 10", "Notched Right Arrow 18" and slide 3's
                // "Parallelogramm 6"): five straight-edge presets whose
                // vertices are `adj`-driven insets from the box edges.
                // All five previously painted their bounding box.
                //
                // `local_ext` for the usual reason, and it is not
                // optional here: four of the five inset by a fraction of
                // `ss = min(w,h)`, so their local-frame vertices move
                // with the aspect ratio (`PathKind::inset_polygon_points`
                // has the per-preset derivation, including which single
                // member is separable and why it still takes `w`/`h`).
                let (w, h) = src.local_ext;
                let points = kind.inset_polygon_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    // `lo_sd_tdf114848.pptx` slide 3's "Parallelogramm 6"
                    // is filled with an `a:gradFill`/`a:path` radial, and
                    // needs this branch specifically: without it the
                    // shape falls through to its plain solid and paints
                    // grey where PowerPoint paints green. The `Rect`
                    // fallback this preset used to take handled path
                    // gradients, so omitting it here would have traded a
                    // geometry fix for a colour regression.
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Hexagon { .. } => {
                // Round 9's confirmed bug (`Test_Examples/google_slides/
                // gslides_003_shape_gallery_5sl.pptx` slide 3's "Shape
                // 5"): the real six-vertex silhouette, not the
                // `PathKind::Rect` bounding-box fallback this preset
                // previously fell through to. `local_ext` (not `quad`'s
                // own AABB) for the identical reason the arrow/curve/
                // snip arms above already state -- `hexagon`'s own
                // `x1 = ss*a/100000` guide needs the shape's true
                // pre-rotation `w`/`h`, and `PathKind::hexagon_points`
                // returns the same centered `[-1,1]^2` local frame every
                // polygon-painting arm in this match expects.
                let (w, h) = src.local_ext;
                let points = kind.hexagon_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Teardrop { .. } => {
                // Corpus sweep phase 2 batch 8 (`lo_sd_tdf114848.pptx`
                // slide 6's "Teardrop 8"). One contour mixing three
                // quarter arcs with two flattened `quadBezTo`s, so it
                // routes through the ordinary single-contour polygon
                // primitives — no curve primitive needed, since the
                // backend takes vertex lists (`PathKind::teardrop_points`).
                let (w, h) = src.local_ext;
                let points = kind.teardrop_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Can { .. } => {
                // Corpus sweep phase 2 batch 8 (`lo_sd_tdf114848.pptx`
                // slide 6's "Can 14"): body then `fill="lighten"` lid.
                //
                // Three separate `<a:path>` **elements**, so these are
                // independent overlays painted as separate backend calls
                // — the technique `FlowChartMagneticDisk` uses — and
                // emphatically *not* `fill_quad_polygon_multi`, under
                // which the lid would subtract from the body instead of
                // covering it (`PathKind::can_faces` states the rule).
                //
                // The lid inherits whatever fill the shape resolved, and
                // on the driving fixture that is a **gradient** from the
                // theme style, not a solid — hence `path_shade_gradient`
                // beside `path_shade_fill`. Measured: PowerPoint paints
                // that lid `#C3DC91` where the body gradient is `#9BC547`
                // at the same height, which is exactly `lighten` of it.
                let (w, h) = src.local_ext;
                if let Some(faces) = kind.can_faces(w, h) {
                    const TIERS: [PathShadeTier; 2] =
                        [PathShadeTier::Norm, PathShadeTier::Lighten];
                    for (face, tier) in faces.iter().zip(TIERS) {
                        if let Some(image) = &image {
                            backend.fill_quad_polygon_image(&quad, face, image);
                        } else if let Some(gradient) = gradient {
                            backend.fill_quad_polygon_gradient(
                                &quad,
                                face,
                                &path_shade_gradient(gradient, tier),
                            );
                        } else if let Some(fill) = fill {
                            backend.fill_quad_polygon(&quad, face, path_shade_fill(fill, tier));
                        }
                    }
                    if let Some(stroke) = stroke {
                        // Sub-path 3 is stroke-only and traces both rims
                        // plus the two sides; stroking each face gives
                        // the same visible outline.
                        for face in &faces {
                            backend.stroke_quad_polygon(&quad, face, stroke, width_px, style);
                        }
                    }
                }
            }
            PathKind::Bevel { .. } => {
                // Corpus sweep phase 2 batch 7 (`lo_sd_tdf114848.pptx`
                // slide 6's "Bevel 15"): the first preset whose sub-paths
                // differ by **shading** rather than geometry. Five filled
                // faces from one arm — the several-backend-calls
                // technique the disk/smiley arms already use — each
                // paired with the `ST_PathFillMode` tier its own
                // sub-path declares.
                //
                // The pairing is positional and `bevel_faces` fixes the
                // order, so the tiers are listed here in exactly the
                // order that preset's `<a:pathLst>` declares them:
                // centre face unshaded, then top, bottom, left, right.
                let (w, h) = src.local_ext;
                if let Some(faces) = kind.bevel_faces(w, h) {
                    const TIERS: [PathShadeTier; 5] = [
                        PathShadeTier::Norm,
                        PathShadeTier::LightenLess,
                        PathShadeTier::DarkenLess,
                        PathShadeTier::Lighten,
                        PathShadeTier::Darken,
                    ];
                    for (face, tier) in faces.iter().zip(TIERS) {
                        // Gradient/image fills fall back to the shape's
                        // solid for the shaded faces: a per-face gradient
                        // would need each face's own sub-quad, and no
                        // fixture in this corpus pairs `bevel` with one.
                        // Disclosed, and strictly closer than the
                        // bounding box this preset painted before.
                        if let Some(fill) = fill {
                            backend.fill_quad_polygon(&quad, face, path_shade_fill(fill, tier));
                        }
                    }
                    if let Some(stroke) = stroke {
                        // Sub-path 6 is stroke-only: the outer rectangle
                        // and the inner face's own outline. The four
                        // mitre diagonals fall out of stroking each face.
                        for face in &faces {
                            backend.stroke_quad_polygon(&quad, face, stroke, width_px, style);
                        }
                    }
                }
            }
            PathKind::StripedRightArrow { .. }
            | PathKind::Sun { .. }
            // Batch 14: `cloudCallout` joins unchanged — four disjoint
            // pieces (body plus three tail bubbles) that arrive as four
            // separate `<a:path>` elements rather than as several
            // `moveTo`, which this arm does not need to distinguish.
            | PathKind::CloudCallout { .. } => {
                // Batch 13 (`poi_backgrounds.pptx` slide 3's sun, 10.4%
                // of that slide, and `poi_keyframes.pptx` slide 1's
                // "Loading…" arrow): both previously painted their
                // bounding box.
                //
                // Several `moveTo`s in one `<a:path>`, but **disjoint**
                // pieces rather than a hole, so this issues one
                // independent backend call per contour — the `Can`/
                // `Bevel` technique — instead of the winding-rule
                // `fill_quad_polygon_multi` the `Donut` arm below needs.
                //
                // For the fills that actually occur the two routes are
                // equivalent; the split exists because the accessors mean
                // different things (`shadow_outline` treats
                // `ring_contours`' first contour as the silhouette, which
                // for `sun` would be one ray triangle) and because this
                // route degrades gracefully if an image fill ever appears.
                // `PathKind::disjoint_contours` documents both, including
                // the picture-fill rationale that was claimed here
                // earlier and turned out to be false.
                let (w, h) = src.local_ext;
                if let Some(contours) = kind.disjoint_contours(w, h) {
                    for contour in &contours {
                        if let Some(image) = &image {
                            backend.fill_quad_polygon_image(&quad, contour, image);
                        } else if let Some(gradient) = gradient {
                            backend.fill_quad_polygon_gradient(&quad, contour, gradient);
                        } else if let Some(path_gradient) = path_gradient {
                            backend.fill_quad_polygon_path_gradient(&quad, contour, path_gradient);
                        } else if let Some(fill) = fill {
                            backend.fill_quad_polygon(&quad, contour, fill);
                        }
                    }
                    if let Some(stroke) = stroke {
                        // The source closes every sub-path, so each piece
                        // is outlined independently — a stroked
                        // `stripedRightArrow` shows both stripe outlines,
                        // not just the arrow's.
                        for contour in &contours {
                            backend.stroke_quad_polygon(&quad, contour, stroke, width_px, style);
                        }
                    }
                }
            }
            PathKind::BlockArc { .. }
            | PathKind::Plaque { .. }
            // Batch 12: `wedgeRoundRectCallout` joins unchanged — one
            // contour of four corner arcs and 15 straight segments. Its
            // tail deliberately reaches outside the box, which the
            // polygon primitives handle without special-casing.
            | PathKind::WedgeRoundRectCallout { .. }
            // Corpus sweep (`lo_sd_tdf114848.pptx` slide5, via its own
            // `slideLayout4.xml`): `wedgeRectCallout` is the rounded
            // callout above with square corners and shares its guide
            // evaluation outright, so it shares this arm too -- including
            // the tail that reaches far outside the box, which the
            // polygon primitives already handle unclamped. Without it the
            // leader line from the callout to the cylinder is simply
            // missing. `flowChartPunchedTape` is one flattened-arc
            // contour of exactly this arm's kind.
            | PathKind::WedgeRectCallout { .. }
            | PathKind::FlowChartPunchedTape => {
                // Corpus sweep phase 2 batch 5 (`lo_sd_tdf114848.pptx`
                // slide 6's "Block Arc 17" and "Plaque 13"): both
                // previously painted their bounding box.
                //
                // Single-contour despite appearances — `blockArc` walks
                // its inner arc backwards inside one outline and
                // `plaque`'s corner bites are concavities, so neither is
                // a hole and neither routes through the multi-contour
                // fill (`PathKind::arc_outline_points` says why).
                let (w, h) = src.local_ext;
                let points = kind.arc_outline_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Pie { .. } => {
                // Corpus sweep phase 2 batch 2 (`Test_Examples/pptx/
                // lo_sd_tdf114848.pptx` slide 3's "Torte 8" *and* slide
                // 6's "Pie 7" — the only preset gap appearing on both
                // ground-truth slides): a real sector wedge, not the
                // `PathKind::Rect` bounding-box fallback this preset
                // previously fell through to.
                //
                // Needs `local_ext` like the hexagon arm below, and for a
                // subtler reason than a `ss = min(w,h)` guide: `stAng` is
                // a *true* direction, which the preset's own `cat2`/
                // `sat2` guides convert to the inscribed ellipse's
                // parametric angle through a `w`/`h` cross term
                // (`PathKind::Pie`'s own doc comment). Both real fixtures
                // are non-square, so a fixed vertex list would misplace
                // both of the wedge's straight cut edges.
                //
                // One closed contour — arc chords then the apex — so it
                // routes through the same single-contour
                // `fill_quad_polygon`/`stroke_quad_polygon` primitives
                // every polygon arm above uses, unlike the `Donut`/
                // `Frame` arm below.
                let (w, h) = src.local_ext;
                let points = kind.pie_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Chevron { .. } => {
                // `Test_Examples/pptx/lo_sd_tdf125551.pptx` slide 1's own
                // SmartArt "Diagram 5": six `prst="chevron"` nodes that
                // previously fell through to the `PathKind::Rect`
                // bounding-box fallback and painted as plain blue
                // squares where PowerPoint draws interlocking arrows.
                // `local_ext` (not `quad`'s own AABB) for the identical
                // reason the arrow/curve/snip arms state -- and it
                // matters more here than anywhere: these nodes are
                // rotated 90 degrees, so the AABB's own w/h are swapped
                // relative to the shape's true local box, which would
                // invert `ss`'s cross term. Routed through the same
                // `fill_quad_polygon`/`stroke_quad_polygon` primitives
                // the snip arm above uses, sharing the identical
                // centered `[-1,1]^2` local frame.
                let (w, h) = src.local_ext;
                let points = kind.chevron_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::HomePlate { .. } => {
                // The pentagon at the head of `poi_45541_Footer.pptx`
                // slide3's four-step arrow row, whose other three steps
                // are the chevrons handled just above. It previously
                // fell through to the `PathKind::Rect` bounding-box
                // fallback and painted a plain square in front of a row
                // of arrows. Same `local_ext`-not-AABB reasoning, and
                // the same quad-polygon primitives, as that arm.
                let (w, h) = src.local_ext;
                let points = kind.home_plate_points(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                }
            }
            PathKind::Donut { .. }
            | PathKind::Frame { .. }
            | PathKind::NoSmoking { .. }
            | PathKind::Funnel => {
                // Corpus sweep phase 2 batch 2 (`Test_Examples/pptx/
                // lo_sd_tdf114848.pptx` slide 6's "Donut 16" and "Frame
                // 9"): the first two presets in this engine whose fill
                // has a **hole** in it. Both previously painted a solid
                // bounding box. Batch 3 adds `noSmoking` (slide 3),
                // which needed no new arm at all — three contours
                // instead of two, through the identical primitive, which
                // is the payoff for having built it generally.
                //
                // Unlike the `FlowChartMagneticDisk`/`SmileyFace` arms
                // below — which stand in for a multi-sub-path
                // `<a:pathLst>` by issuing several *independent* backend
                // calls — a hole cannot be assembled that way at all:
                // nonzero winding is a property of one whole path, so the
                // inner contour has to reach the rasterizer as a sub-path
                // of the same path as the outer one, wound the other way.
                // Hence the one genuinely new backend primitive this
                // round adds, `fill_quad_polygon_multi`; both its own doc
                // comment and `PathKind::ring_contours`'s state the
                // winding contract it depends on.
                //
                // `local_ext` for the usual reason: both presets inset by
                // a fraction of `ss = min(w,h)` from all four edges, so
                // the hole's two local-frame radii differ on a non-square
                // box.
                let (w, h) = src.local_ext;
                let contours = kind.ring_contours(w, h).unwrap_or_default();
                if let Some(image) = &image {
                    // Image fill still paints the **outer** contour only:
                    // `fill_quad_polygon_image` takes a single contour,
                    // and no multi-contour image sibling exists yet. A
                    // disclosed partial — a picture-filled `donut` gets
                    // its true round silhouette but no hole, which is
                    // strictly closer than the bounding box it painted
                    // before, and neither real fixture uses one.
                    if let Some(outer) = contours.first() {
                        backend.fill_quad_polygon_image(&quad, outer, image);
                    }
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_multi_gradient(&quad, &contours, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    // The one arm the path-gradient pass could not reach
                    // by adding a branch: every other arm had a
                    // single-contour primitive to delegate to, this
                    // family had none, so a holed preset authoring
                    // `a:gradFill`/`a:path` fell through to its solid
                    // colour. Latent on this corpus -- no fixture pairs
                    // the two -- so this must move no pixel today.
                    backend.fill_quad_polygon_multi_path_gradient(
                        &quad,
                        &contours,
                        path_gradient,
                    );
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon_multi(&quad, &contours, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon_multi(&quad, &contours, stroke, width_px, style);
                }
            }
            PathKind::FlowChartMagneticDisk => {
                // Round 8's confirmed bug (`Test_Examples/pptx/
                // lo_oox_ThemeShapesReference.pptx` slide 1's "Flowchart:
                // Magnetic Disk 3"): the real cylinder silhouette, not
                // the `PathKind::Rect` bounding-box fallback this preset
                // previously fell through to. Unlike every arm above,
                // this preset's own `<a:pathLst>` has *three* sub-paths
                // — and this arm paints all three, by issuing several
                // backend calls from one arm (the technique the
                // `PathKind::Rect` arm's own connector-arrowhead branch
                // already uses), not by teaching any single path builder
                // to emit multiple contours.
                //
                // Needs no `local_ext`: every coordinate is a fixed
                // fraction of `w` or of `h` independently, with no `ss =
                // min(w, h)` cross term (verified against the fetched
                // definition — `PathKind::FlowChartMagneticDisk`'s own
                // doc comment), so unlike the arrow/curve/snip arms above
                // there is no per-shape formula to evaluate.
                let points = kind.disk_points().unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    // Sub-path 3: the silhouette's own stroke, the same
                    // geometry just filled.
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                    // Sub-path 2: the stroke-only near lip of the top
                    // disk face — an *open* curve, so it routes through
                    // `stroke_quad_curve` (the primitive
                    // `curvedConnector*` already uses) rather than the
                    // closing `stroke_quad_polygon` above. Without it the
                    // shape reads as a rounded rectangle, not a drum.
                    if let Some(lip) = kind.disk_lip_points() {
                        backend.stroke_quad_curve(&quad, &lip, stroke, width_px, style);
                    }
                }
            }
            PathKind::FlowChartMagneticDrum => {
                // Corpus sweep (`lo_sd_tdf114848.pptx` slide5, via its
                // own `slideLayout4.xml`): the disk arm above, a quarter
                // turn over. Same three sub-paths, same several-backend-
                // calls-from-one-arm technique, same "no `local_ext`
                // needed" fact -- every coordinate is a fixed fraction of
                // one axis (`PathKind::FlowChartMagneticDrum`'s own doc
                // comment records the measurement against PowerPoint's
                // export, including the lip's own position).
                let points = kind.drum_points().unwrap_or_default();
                if let Some(image) = &image {
                    backend.fill_quad_polygon_image(&quad, &points, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_polygon_gradient(&quad, &points, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_polygon_path_gradient(&quad, &points, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
                    // Sub-path 2: the stroke-only near lip of the
                    // right-hand cap -- an *open* curve, so
                    // `stroke_quad_curve`, exactly as the disk's is.
                    // Without it the shape reads as a rounded rectangle.
                    if let Some(lip) = kind.drum_lip_points() {
                        backend.stroke_quad_curve(&quad, &lip, stroke, width_px, style);
                    }
                }
            }
            PathKind::SmileyFace { .. } => {
                // Round 8's confirmed bug (`Test_Examples/pptx/
                // lo_oox_ThemeShapesReference.pptx` slide 1's "Smiley
                // Face 4"): a real face — inscribed ellipse, two eyes, a
                // curved mouth — not the `PathKind::Rect` bounding-box
                // fallback this preset previously fell through to. Like
                // the disk arm above, several backend calls from one arm
                // stand in for the preset's own four-sub-path
                // `<a:pathLst>`.
                //
                // Sub-paths 1 and 4 (the filled face and its stroke) are
                // exactly the inscribed ellipse, so they reuse the
                // `PathKind::Ellipse` arm's own primitives verbatim,
                // including its image/gradient variants — RN-REQ-16 comes
                // along for free (a rotated smiley gets a truly rotated
                // face, not one inscribed in its unrotated AABB).
                if let Some(image) = &image {
                    backend.fill_quad_ellipse_image(&image_quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_ellipse_gradient(&quad, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_ellipse_path_gradient(&quad, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_ellipse(&quad, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_ellipse(&quad, stroke, width_px, style);
                }
                // Sub-path 2: the two eyes. Each eye's own local-frame
                // bounding rect is mapped through this shape's *own*
                // quad (`local_rect_quad`), so an eye is inscribed in a
                // true sub-parallelogram of the possibly-rotated/flipped
                // face — never an axis-aligned box bolted onto a rotated
                // shape. `fill="darkenLess"` resolves through
                // `smiley_eye_fill`; the sub-path carries no
                // `stroke="false"`, so it is stroked too, in the shape's
                // own line color, exactly like the face.
                if let Some(rects) = kind.smiley_eye_local_rects() {
                    for rect in rects {
                        let eye_quad = local_rect_quad(&quad, rect);
                        if let Some(fill) = fill {
                            backend.fill_quad_ellipse(&eye_quad, smiley_eye_fill(fill));
                        }
                        if let Some(stroke) = stroke {
                            backend.stroke_quad_ellipse(&eye_quad, stroke, width_px, style);
                        }
                    }
                }
                // Sub-path 3: the stroke-only mouth (a `quadBezTo`,
                // degree-elevated to the exact cubic `stroke_quad_curve`
                // takes). Painted last so it sits over the face fill.
                if let Some(stroke) = stroke {
                    if let Some(mouth) = kind.smiley_mouth_points() {
                        backend.stroke_quad_curve(&quad, &mouth, stroke, width_px, style);
                    }
                }
            }
            PathKind::CustomPolygon { .. } => {
                // An `a:custGeom` straight-line freeform's own authored
                // vertices (`PathKind::CustomPolygon`'s doc comment;
                // `xenon_core::shape_kind::cust_geom_kind` is the
                // producer), inscribed in `quad`'s true parallelogram --
                // painted through the exact same
                // `fill_quad_polygon`/`stroke_quad_polygon` primitives
                // every fixed polygon kind above uses; `points` here just
                // comes from the shape's own path data instead of a
                // `'static` per-preset list (which is why this arm cannot
                // share the `polygon_points` group arm above), already
                // converted to the identical centered `[-1,1]^2` local
                // frame by `custom_polygon_local_points`. Degenerate data
                // (`len < 3`, never produced) would paint nothing, same
                // "degrade, don't panic" posture as the polygon arm's own
                // empty-slice fallback.
                //
                // A `<a:pathLst>` may declare **several `<a:path>`
                // sub-paths**, each an independent overlay with its own
                // `ST_PathFillMode` and stroke flag, painted in document
                // order (`crate::scene::CustomContour`'s doc comment has
                // the measured evidence that this, and not a shared
                // winding rule, is what several `<a:path>` elements
                // mean). So this arm loops the contour table instead of
                // painting one polygon: `cube`'s base plus two shaded
                // faces plus its stroke-only edge overlay, `bevel`'s
                // five faces plus its edges, every `callout*`'s body
                // plus its leader line.
                if let (Some(pts), Some(contours)) = (
                    kind.custom_polygon_local_points(custom_paths),
                    kind.custom_polygon_contours(custom_paths),
                ) {
                    // `n` and `n_contours` used to be the live prefixes of
                    // two fixed-capacity arrays. With the vertex data in an
                    // `ObjectId`-keyed side table they are just the lengths,
                    // so everything below reads unchanged.
                    let n = pts.len();
                    let n_contours = contours.len();
                    // Each contour's own slice of `pts`, resolved up
                    // front so a sub-path's contours can be looked at
                    // together rather than only in stream order.
                    let mut ranges = vec![(0usize, 0usize); n_contours];
                    {
                        let mut o = 0usize;
                        for (i, c) in contours.iter().take(n_contours).enumerate() {
                            let e = (o + c.span()).min(n);
                            ranges[i] = (o, e);
                            o = e;
                        }
                    }
                    // **A sub-path carrying more than one FILLED contour
                    // is a hole**, and that is the one case the
                    // per-contour loop below cannot express. Nonzero
                    // winding is a property of one whole path: the inner
                    // contour has to reach the rasterizer as a sub-path
                    // of the *same* path as the outer one, wound the
                    // other way, or it is simply filled solid on top and
                    // the hole never appears. That is the identical
                    // argument `PathKind::Donut`'s arm above makes for
                    // the holed **presets**; a `custGeom` authoring the
                    // same shape by hand -- `lo_oox_tdf144742_funnel`'s
                    // purple half is the ECMA `funnel` written out as
                    // one `<a:path>` with two `a:moveTo`s -- needs it
                    // for exactly the same reason.
                    //
                    // Only the FILL needs the shared winding. Strokes
                    // stay in the per-contour loop, which draws the same
                    // outline around both rings that
                    // `stroke_quad_polygon_multi` would.
                    let filled_in = |sub: u8| {
                        contours
                            .iter()
                            .take(n_contours)
                            .filter(|c| c.sub == sub && c.fill != PathFillMode::None)
                            .count()
                    };
                    // Indexed by SUB-PATH, not by contour, so it is
                    // sized from the largest `sub` actually present now
                    // that neither count has a fixed ceiling.
                    let n_subs = contours
                        .iter()
                        .map(|c| usize::from(c.sub) + 1)
                        .max()
                        .unwrap_or(0);
                    let mut hole_painted = vec![false; n_subs];
                    let mut off = 0usize;
                    for contour in contours.iter().take(n_contours) {
                        let end = (off + contour.span()).min(n);
                        let points = &pts[off..end];
                        off = end;
                        let sub = usize::from(contour.sub);
                        if contour.fill != PathFillMode::None
                            && sub < n_subs
                            && filled_in(contour.sub) > 1
                        {
                            if !hole_painted[sub] {
                                hole_painted[sub] = true;
                                let rings: Vec<Vec<(f32, f32)>> = contours
                                    .iter()
                                    .take(n_contours)
                                    .enumerate()
                                    .filter(|(_, c)| {
                                        c.sub == contour.sub && c.fill != PathFillMode::None
                                    })
                                    .map(|(i, _)| pts[ranges[i].0..ranges[i].1].to_vec())
                                    .collect();
                                if let Some(image) = &image {
                                    // No multi-contour image sibling
                                    // exists; the outer ring alone is
                                    // still the right silhouette, the
                                    // same disclosed partial the `Donut`
                                    // arm states.
                                    if let Some(outer) = rings.first() {
                                        backend.fill_quad_polygon_image(&quad, outer, image);
                                    }
                                } else if let Some(gradient) = gradient {
                                    backend.fill_quad_polygon_multi_gradient(
                                        &quad, &rings, gradient,
                                    );
                                } else if let Some(path_gradient) = path_gradient {
                                    backend.fill_quad_polygon_multi_path_gradient(
                                        &quad,
                                        &rings,
                                        path_gradient,
                                    );
                                } else if let Some(fill) = fill {
                                    // The shading tier is read off the
                                    // ring that carries it, through the
                                    // same measured `path_shade_fill`
                                    // the per-contour match below uses.
                                    // One tier for the whole winding
                                    // path, not one per ring: the rings
                                    // are sub-paths of a *single* fill
                                    // and there is only one paint call
                                    // to give a colour to.
                                    let tier = match contour.fill {
                                        PathFillMode::Lighten => PathShadeTier::Lighten,
                                        PathFillMode::LightenLess => PathShadeTier::LightenLess,
                                        PathFillMode::DarkenLess => PathShadeTier::DarkenLess,
                                        PathFillMode::Darken => PathShadeTier::Darken,
                                        PathFillMode::None | PathFillMode::Norm => {
                                            PathShadeTier::Norm
                                        }
                                    };
                                    backend.fill_quad_polygon_multi(
                                        &quad,
                                        &rings,
                                        path_shade_fill(fill, tier),
                                    );
                                }
                            }
                            if contour.stroke {
                                if let Some(stroke) = stroke {
                                    if contour.closed {
                                        backend.stroke_quad_polygon(
                                            &quad, points, stroke, width_px, style,
                                        );
                                    } else {
                                        stroke_open_contour(
                                            &mut backend,
                                            &quad,
                                            points,
                                            stroke,
                                            width_px,
                                            style,
                                        );
                                    }
                                }
                            }
                            continue;
                        }
                        // `fill="none"` contributes no fill at all -- the
                        // dominant case in real data (45 of the corpus's
                        // 82 curve-free multi-sub-path contours) and the
                        // reason these cannot share one winding path.
                        // The image/gradient paints stay on `Norm` only:
                        // a shaded overlay of a picture fill has no
                        // defined meaning here, and no fixture uses one.
                        //
                        // **A path gradient is ONE gradient across the
                        // whole shape, not one per contour**, and that is
                        // a property of the primitive rather than a
                        // choice made here: both
                        // `fill_quad_polygon_gradient` and
                        // `fill_quad_polygon_path_gradient` build their
                        // shader from `quad` alone
                        // (`linear_gradient_shader`/
                        // `radial_gradient_shader` take no vertices), and
                        // use `local_points` only as the clip path. So
                        // calling either once per contour paints a single
                        // shape-space gradient that every contour samples
                        // in the same frame -- per-contour gradient
                        // geometry is not expressible without a different
                        // primitive, and nothing in this corpus asks for
                        // it. The linear branch above already relies on
                        // exactly this; the path branch just joins it.
                        match contour.fill {
                            PathFillMode::None => {}
                            PathFillMode::Norm => {
                                if let Some(image) = &image {
                                    backend.fill_quad_polygon_image(&quad, points, image);
                                } else if let Some(gradient) = gradient {
                                    backend.fill_quad_polygon_gradient(&quad, points, gradient);
                                } else if let Some(path_gradient) = path_gradient {
                                    // Precedence matches every other
                                    // paint arm: image, then linear, then
                                    // path gradient, then solid.
                                    backend.fill_quad_polygon_path_gradient(
                                        &quad,
                                        points,
                                        path_gradient,
                                    );
                                } else if let Some(fill) = fill {
                                    backend.fill_quad_polygon(&quad, points, fill);
                                }
                            }
                            PathFillMode::Lighten
                            | PathFillMode::LightenLess
                            | PathFillMode::DarkenLess
                            | PathFillMode::Darken => {
                                // All four tiers have a **measured**
                                // factor now -- see `path_shade_fill`,
                                // which pins the whole family off one
                                // `bevel` that exercises four of them
                                // against a single flat base fill. This
                                // arm used to paint three of the four
                                // as `norm` because no measurement
                                // existed; that comment outlived the
                                // measurement, and the cost was visible:
                                // every `actionButton*` in
                                // `Test_Examples/pptx/lo_sd_cshapes.pptx`
                                // draws its glyph as a `fill="darken"`
                                // sub-path, so all twelve painted their
                                // arrows in the body colour instead of
                                // the darker shade.
                                //
                                // Independently confirmed on that file's
                                // own PowerPoint export rather than
                                // taken on trust: its buttons fill
                                // `(255,255,127)` and PowerPoint paints
                                // their glyphs `(153,153,76)`, which is
                                // `SHADE_DARKEN_PCT` = 60% of each
                                // channel to within one 8-bit step.
                                if let Some(fill) = fill {
                                    let tier = match contour.fill {
                                        PathFillMode::Lighten => PathShadeTier::Lighten,
                                        PathFillMode::LightenLess => PathShadeTier::LightenLess,
                                        PathFillMode::DarkenLess => PathShadeTier::DarkenLess,
                                        _ => PathShadeTier::Darken,
                                    };
                                    backend.fill_quad_polygon(
                                        &quad,
                                        points,
                                        path_shade_fill(fill, tier),
                                    );
                                }
                            }
                        }
                        // `stroke="0"`/`stroke="false"` suppresses this
                        // contour's outline while leaving its fill alone
                        // -- how `cube`/`bevel` keep their shaded faces
                        // seamless and draw one deliberate edge overlay
                        // on top.
                        if contour.stroke {
                            if let Some(stroke) = stroke {
                                if contour.closed {
                                    backend
                                        .stroke_quad_polygon(&quad, points, stroke, width_px, style);
                                } else {
                                    // An open contour (a callout's leader
                                    // line) must not draw the closing
                                    // edge `stroke_quad_polygon` adds.
                                    // Stroking the vertex run out and
                                    // back paints exactly the authored
                                    // polyline and nothing more.
                                    stroke_open_contour(
                                        &mut backend,
                                        &quad,
                                        points,
                                        stroke,
                                        width_px,
                                        style,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            PathKind::ChartLineSegment { .. } => {
                // `xenon_core::chart`'s own line/scatter series connecting
                // segments — one straight diagonal of this shape's own
                // box, stroke-only (a segment has no interior to fill).
                // Reuses `stroke_quad_curve` with a degenerate (straight)
                // cubic rather than adding a dedicated polyline primitive
                // — see `PathKind::chart_line_segment_curve_points`'s own
                // doc comment.
                if let Some(stroke) = stroke {
                    if let Some(points) = kind.chart_line_segment_curve_points() {
                        backend.stroke_quad_curve(&quad, &points, stroke, width_px, style);
                    }
                }
            }
        }
        backend.end_shape_fills();
        backend.end_lit_layer();
        // Painted last, on top of this shape's own fill/stroke (RN-REQ-17
        // — within one shape, not across shapes). A shape may have
        // *multiple* `glyph_runs` entries — one per resolved *run*, not
        // per line (`GlyphRunPaint::line_index` groups them into lines,
        // see this function's own sibling entry point's doc comment for
        // the pen-continuation rule); every matching entry paints, not
        // just the first. `pen_x`/`baseline_y`/`current_line` track the
        // previous entry's own ending pen position and this line's own
        // shared baseline so consecutive entries sharing one `line_index`
        // continue one continuous line -- same horizontal pen, same
        // vertical baseline -- instead of each independently resetting to
        // the shape's own left corner or recomputing its own baseline
        // from its own (possibly different) size.
        let mut pen_x: Option<f32> = None;
        let mut baseline_y: Option<f32> = None;
        let mut current_line: Option<u32> = None;
        // Every line's own *actually painted* baseline, in paint order --
        // what a `GlyphRunPaint::baseline_from_line_index` entry resolves
        // against (that field's own doc comment has the full account, and
        // the real bullet-drift defect it exists to fix). Rebuilt per
        // shape, and recorded only for the entry that *starts* a line: a
        // continuing same-line entry paints on the baseline already
        // recorded for that line, so re-recording it would be redundant,
        // never different.
        let mut line_baselines: Vec<(u32, f32)> = Vec::new();
        let top_frac_sub = shape_top_frac_sub(quad_px, quad_subpx);
        let left_frac_sub = shape_left_frac_sub(quad_px, quad_subpx);
        let shape_runs: Vec<&GlyphRunPaint> = glyph_runs
            .iter()
            .filter(|(id, _)| *id == src.id)
            .map(|(_, run)| run)
            .collect();
        // A WordArt warp stretches each line's INK onto its band, and the shape's WIDEST line onto the frame's whole width: both are measured before anything of the shape's
        // text is painted (`warp_line_inks`; nothing to measure for a shape with no warp, which is nearly every shape).
        let warp_inks = if shape_runs.iter().any(|run| run.warp.is_some()) {
            warp_line_inks(&shape_runs, font_bytes, scale_fx)
        } else {
            Vec::new()
        };
        let warp_widest = warp_inks
            .iter()
            .fold(0.0_f32, |widest, (_, ink)| widest.max(ink.x1 - ink.x0));
        #[allow(clippy::cast_precision_loss)] // 1/256 px counts of a slide, far below 2^24
        let warp_frame = (!warp_inks.is_empty()
            && quad_f32(quad_px).is_some_and(|corners| quad_is_upright(&corners)))
        .then(|| {
            let unit = SUBPX_UNITS_PER_PX as f32;
            (
                left_frac_sub as f32 / unit,
                top_frac_sub as f32 / unit,
                (quad_subpx[1].0 - quad_subpx[0].0) as f32 / unit,
                (quad_subpx[3].1 - quad_subpx[0].1) as f32 / unit,
            )
        });
        let mut line_shared = LineShared::default();
        for (k, run) in shape_runs.iter().copied().enumerate() {
            let same_line = current_line == Some(run.line_index);
            let start_pen_x = if same_line { pen_x } else { None };
            if !same_line {
                // What the line's runs share: the advance its other runs add after the one that starts it (a trailing run of one space is `lo_sd_tdf114848` slide 2's own
                // case), its gradient box, and its WordArt ink.
                line_shared = LineShared {
                    tail_advance_emu: shape_runs[k + 1..]
                        .iter()
                        .take_while(|next| next.line_index == run.line_index)
                        .flat_map(|next| next.glyphs.iter())
                        .fold(0i64, |acc, g| acc.saturating_add(g.x_advance)),
                    warp_ink: warp_inks
                        .iter()
                        .find(|(line, _)| *line == run.line_index)
                        .map(|&(_, ink)| ink),
                    warp_widest,
                    warp_frame,
                    gradient_box_emu: shape_runs[k..]
                        .iter()
                        .take_while(|next| next.line_index == run.line_index)
                        .filter_map(|next| next.text_gradient.as_ref())
                        .fold((0, 0), |(asc, desc), fill| {
                            (
                                asc.max(fill.line_ascent_emu),
                                desc.max(fill.line_descent_emu),
                            )
                        }),
                    pen: None,
                };
            }
            // A continuing same-line run inherits this line's own pen
            // *and* its baseline. A `baseline_from_line_index` run
            // inherits only the BASELINE -- it still starts its own pen
            // from its own `line_start_offset_emu` (`start_pen_x` stays
            // `None` above, since it is not the same line) -- which is
            // exactly the asymmetry a bullet mark needs: seated on the
            // text's own baseline, never dragged along the text's own pen.
            // An unrecorded/absent reference falls through to `None`, i.e.
            // `paint_glyph_run`'s own ordinary baseline formula.
            let shared_baseline_y = if same_line {
                baseline_y
            } else {
                run.baseline_from_line_index.and_then(|line| {
                    line_baselines
                        .iter()
                        .find(|(index, _)| *index == line)
                        .map(|&(_, painted)| painted)
                })
            };
            let (ending_pen_x, used_baseline_y) = paint_glyph_run(
                &mut backend,
                quad_px,
                run,
                font_bytes,
                scale_fx,
                start_pen_x,
                shared_baseline_y,
                metafile_faces,
                top_frac_sub,
                left_frac_sub,
                &mut line_shared,
            );
            // `sz_centipt > 0` deliberately: a degenerate-size run makes
            // `paint_glyph_run` bail before it ever computes a baseline,
            // handing back a `0.0` placeholder rather than a real one
            // (that function's own degenerate-`ppem` early return). Never
            // record that -- a mark referencing it would otherwise be
            // seated at the shape's own top edge instead of falling back
            // to the ordinary formula, which is the honest answer when the
            // line it names never really painted.
            if !same_line && run.sz_centipt > 0 {
                line_baselines.push((run.line_index, used_baseline_y));
            }
            pen_x = Some(ending_pen_x);
            baseline_y = Some(used_baseline_y);
            current_line = Some(run.line_index);
        }
    }
    backend.end_lit_layer();
    backend.end()
}

/// [`paint_outer_shadow`]'s ring count: enough bands that the stepped
/// approximation stays within ~0.013 alpha of a true gaussian falloff at
/// the blur radii real Office themes author (see that function's own doc
/// comment for the measured account), few enough that a slide of shadowed
/// shapes costs a handful of extra quad fills each, not a per-pixel blur
/// pass.
const SHADOW_RING_COUNT: usize = 8;

/// The Gaussian sigma, in device px, of an `a:outerShdw` of blur radius `blur_px`: **a third of it**.
///
/// Read from PowerPoint's own export of `tools/ppt-calibration/gen_shadow_decks.py`: the shadow of a filled rectangle beyond
/// its edge is a step edge blurred by a Gaussian, `alpha * (1 - Phi((x - e) / sigma))`, and the fits (to 0.002, half a grey
/// level) give sigma 1.34, 2.65, 5.28 and 7.98 px for blurRad 4, 8, 16 and 24 px, and 1.37 / 1.54 / 1.71 / 2.02 / 2.05 /
/// 2.49 / 2.82 / 3.24 for 4.2 / 4.8 / 5.3 / 6.0 / 6.5 / 7.3 / 8.7 / 10.0 px -- `blurRad / 3` throughout. (The `/ 2.5` this
/// replaces was fitted to a picture's shadow whose outline the fit did not know about: see [`paint_outer_shadow`]'s
/// silhouette.)
fn shadow_sigma_px(blur_px: f32) -> f32 {
    blur_px / 3.0
}

/// [`paint_outer_shadow`]'s per-ring cumulative coverage table: entry `k`
/// is the *fraction of the shadow's own peak alpha* that must have
/// accumulated once rings `0..=k` have painted — the gaussian CDF
/// `Phi(-s/sigma)` evaluated at each ring band's midpoint, normalized. A
/// compile-time table (no `erf` at runtime, which `std` does not provide
/// anyway): with ring inflations `e_k = 2*sigma*(1 - 2k/7)` (k = 0..=7,
/// spanning +2σ..−2σ around the offset silhouette edge), band `k`'s
/// midpoint sits at `s/σ = 2 − (2k+1)*2/7`, i.e. Φ evaluated at
/// −1.714σ, −1.143σ, −0.571σ, 0σ, +0.571σ, +1.143σ, +1.714σ, then the
/// terminal Φ(2σ) = 0.9772 for the innermost ring.
const SHADOW_RING_CUMULATIVE: [f32; SHADOW_RING_COUNT] = [
    0.0431, 0.1265, 0.2837, 0.5000, 0.7163, 0.8735, 0.9569, 0.9772,
];

/// EMU -> device px as *subpixel* `f32` — deliberately NOT
/// [`emu_to_px_scaled`] (integer rounding): a shadow's own `dist` is
/// routinely a fraction of a pixel (the real Office default theme's
/// `dist="23000"` is 2.415px at scale 1.0), and rounding it to 2 would
/// visibly mis-seat the whole falloff ramp against a reference render.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn emu_to_px_subpixel(emu: i64, scale_fx: i64) -> f32 {
    ((emu as f64) * (scale_fx as f64) / ((EMU_PER_PX_AT_SCALE_1 as f64) * (SCALE_FX_ONE as f64)))
        as f32
}

/// Paint one shape's resolved outer drop shadow ([`ShadowPaint`]) as a
/// stack of [`SHADOW_RING_COUNT`] concentric "onion-skin" quads — a
/// closed-form approximation of the gaussian blur real PowerPoint
/// applies, with **no blur pass, no per-pixel work, and no new backend
/// primitive**: each ring is one plain [`RasterBackend::fill_quad`] (or
/// [`RasterBackend::fill_quad_ellipse`] for `PathKind::Ellipse`) of the
/// shape's own quad, translated by the shadow's offset and inflated by
/// `e_k = 2σ(1 − 2k/7)` (+2σ down to −2σ), painted outermost-first.
/// Because every ring shares one RGB and rings nest, tiny-skia's
/// source-over compositing accumulates exactly `c_k = peak · Φ(−s/σ)` at
/// a point covered by rings `0..=k` (each ring's own paint alpha is the
/// chained increment `a_k = (c_k − c_{k−1})/(1 − c_{k−1})`,
/// [`SHADOW_RING_CUMULATIVE`]).
///
/// **σ = blur_px / 3** ([`shadow_sigma_px`]), measured on PowerPoint's own export of
/// `tools/ppt-calibration/gen_shadow_decks.py` (rectangles at blurRad 4 to 24 px and at fractional radii: the edge fits a
/// Gaussian to 0.002), and **the silhouette is the shape's fill AND its line**: a shape with an outline casts the shadow of both,
/// so `dilate_px` is half the line's width for a drop shadow (a SmartArt box with a 4 px white line, blur 4.2 px, dist 2.1 px:
/// PowerPoint's shadow edge is 2.2 px past the line's outer edge, 2 px further than the fill's silhouette put it). The ring
/// reconstruction here reproduces the Gaussian edge to a few grey levels.
///
/// **Disclosed scope** (v1's axis-aligned-only limit removed — rotated/
/// skewed quads now paint true parallelogram rings): every polygon
/// [`PathKind`] paints parallelogram rings (its quad's shadow, not the
/// polygon silhouette's), only `Ellipse` gets true elliptical rings;
/// corner falloff is L∞ (square-cornered) rather than a true 2D
/// gaussian's rounded isolines — invisible at real themes' ~4px blur
/// radii. Ring inflation offsets each *edge* by the inflation distance
/// along its own outward normal, corners landing on the adjacent offset
/// edges' intersection (the miter point — for the 90° corners every
/// pure-rotation quad keeps, that is exactly the old axis-aligned
/// `(±e, ±e)` corner inflate; a group-transform-skewed quad's miter
/// grows with corner acuteness, correct for edge-offset falloff, with a
/// near-collinear degenerate guard that skips the shadow rather than
/// spiking). The shadow offset `(dx, dy)` stays device-absolute,
/// deliberately not rotated with the shape — ECMA's `rotWithShape="0"`,
/// the only variant real Office themes author. `blurRad = 0` degrades
/// to the exact hard-edged offset silhouette at full peak alpha (one
/// quad, no rings).
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
/// `a:glow` (ECMA-376 20.1.8.32): the coloured halo painted OUTSIDE a
/// shape's own silhouette, under its fill.
///
/// **The same ring stack [`paint_outer_shadow`] already lays down**, with
/// the offset dropped and a dilation added, because a glow IS a blurred
/// silhouette -- just one expanded outward first rather than displaced.
/// Reusing that stack rather than writing a second one is deliberate:
/// every property the stack already has (true-ellipse rings, the polygon
/// miter offset for a straight-edge preset, the self-intersection guard,
/// the cumulative-alpha chain) is a property this effect needs too, and
/// nothing about a glow argues for a different one.
///
/// **Both constants are measured, on
/// `Test_Examples/pptx/lo_sd_shape-text-glow-effect.pptx` against its
/// PowerPoint COM export (1280x720, 9525 EMU/px).** That slide's ellipse
/// authors `<a:glow rad="381000">` -- 40px -- in accent2 at 95% alpha, on
/// a white page, so the halo's own alpha can be read straight off the
/// export shell by shell. Measured outward from the outline, in px and
/// alpha: 2 -> 1.006, 6 -> 0.974, 10 -> 0.881, 14 -> 0.710, 18 -> 0.476,
/// 22 -> 0.253, 26 -> 0.104, 30 -> 0.034, 34 -> 0.005, 38 -> 0.000.
///
/// That is a step edge blurred by a Gaussian, and the two numbers it
/// gives are where the step sits and how wide the blur is. Half coverage
/// falls at **+18.7px**, i.e. `rad/2`; the 0.977-to-0.023 span runs from
/// +6 to +32, which is `4 sigma = 26px`, i.e. `sigma = rad/6`. Both are
/// taken as fractions of `@rad` rather than as pixel constants because
/// `@rad` is the only thing the author controls.
///
/// `blur_emu` is handed to [`paint_outer_shadow`] as `2.5 x sigma`, since
/// that function's own stack defines `sigma = blur_px / 2.5` -- so the
/// ring radii land at `rad/2 +- rad/3` and the outermost one reaches
/// `0.833 x rad`, against the export's own last visible shell at
/// `0.85 x rad`.
///
/// **What this does not claim.** One fixture fixes both fractions, and a
/// second radius has not been measured against them. The model is a
/// dilated-and-blurred step because that is what the profile above IS,
/// not because ECMA says so -- ECMA describes the effect in words and
/// gives no falloff at all.
fn paint_glow(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    kind: PathKind,
    glow: &GlowPaint,
    scale_fx: i64,
    local_ext: (i64, i64),
    custom_paths: &[(ObjectId, CustomPath)],
) {
    if glow.color.a == 0 || glow.rad_emu <= 0 {
        // Fully transparent, or a degenerate zero radius: nothing could
        // ever paint. Both are real authored cases, not malformed input.
        return;
    }
    let rad_px = emu_to_px_subpixel(glow.rad_emu, scale_fx);
    if rad_px <= 0.0 {
        return; // below this render scale's own pixel resolution
    }
    // `sigma = rad/6`, expressed in the units `paint_outer_shadow`'s own
    // stack reads (`sigma = blur_px / 3`, [`shadow_sigma_px`]).
    let blur_emu = glow.rad_emu / 2;
    paint_outer_shadow(
        backend,
        quad,
        kind,
        &ShadowPaint {
            color: glow.color,
            // A glow has no offset at all: it is centred on the shape.
            dx_emu: 0,
            dy_emu: 0,
            blur_emu,
            // ...and no silhouette transform: `@sy`/`@kx`/`@algn` are
            // `a:outerShdw` attributes with no `a:glow` counterpart, so
            // the identity values are the correct ones here rather than
            // a default standing in for something unread.
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: false,
        },
        scale_fx,
        local_ext,
        custom_paths,
        rad_px / 2.0,
    );
}

fn paint_outer_shadow(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    kind: PathKind,
    shadow: &ShadowPaint,
    scale_fx: i64,
    local_ext: (i64, i64),
    custom_paths: &[(ObjectId, CustomPath)],
    // How far OUTWARD the whole ring stack is pushed before the blur
    // spreads it, in device px. `0.0` for every drop shadow -- a shadow
    // is the silhouette itself, blurred in place -- and positive for a
    // glow, which is the silhouette DILATED and then blurred
    // ([`paint_glow`] measures by how much, and why that is the right
    // two-parameter model for `a:glow`). Kept as one extra scalar on
    // this function rather than a second ring loop so both effects stay
    // provably the same stack.
    dilate_px: f32,
) {
    if shadow.color.a == 0 {
        return; // fully transparent: nothing could ever paint
    }
    let c = quad.corners;
    let center = (
        (c[0].0 + c[1].0 + c[2].0 + c[3].0) / 4.0,
        (c[0].1 + c[1].1 + c[2].1 + c[3].1) / 4.0,
    );
    // Outward unit normal of the edge from `a` to `b` — perpendicular,
    // oriented away from the quad's own center (handles either winding,
    // flips included). `None` for a degenerate (zero-length) edge.
    let outward_normal = |a: (f32, f32), b: (f32, f32)| -> Option<(f32, f32)> {
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let len = (ex * ex + ey * ey).sqrt();
        if len <= f32::EPSILON {
            return None;
        }
        let (mut nx, mut ny) = (-ey / len, ex / len);
        let mid = ((a.0 + b.0) / 2.0 - center.0, (a.1 + b.1) / 2.0 - center.1);
        if nx * mid.0 + ny * mid.1 < 0.0 {
            nx = -nx;
            ny = -ny;
        }
        Some((nx, ny))
    };
    // Per-corner unit displacement (the miter direction, scaled so each
    // *edge* moves by exactly the inflation distance): shared by every
    // ring, computed once. Bails (no shadow, REL-REQ-5 posture: skip,
    // never a wrong spike) on a degenerate or near-collinear-corner quad.
    let mut miter = [(0.0f32, 0.0f32); 4];
    for i in 0..4 {
        let prev = c[(i + 3) % 4];
        let next = c[(i + 1) % 4];
        let Some(n_prev) = outward_normal(prev, c[i]) else {
            return;
        };
        let Some(n_next) = outward_normal(c[i], next) else {
            return;
        };
        let denom = 1.0 + n_prev.0 * n_next.0 + n_prev.1 * n_next.1;
        if denom < 1e-3 {
            return;
        }
        miter[i] = ((n_prev.0 + n_next.0) / denom, (n_prev.1 + n_next.1) / denom);
    }
    // Edge-pair separations (the parallelogram's own two "thicknesses"),
    // for the deflated-ring degeneracy guard below — for an axis-aligned
    // quad these are exactly its width and height.
    let dot_abs = |v: (f32, f32), n: (f32, f32)| (v.0 * n.0 + v.1 * n.1).abs();
    let (sep_u, sep_v) = match (outward_normal(c[0], c[1]), outward_normal(c[0], c[3])) {
        (Some(n_u), Some(n_v)) => (
            dot_abs((c[3].0 - c[0].0, c[3].1 - c[0].1), n_u),
            dot_abs((c[1].0 - c[0].0, c[1].1 - c[0].1), n_v),
        ),
        _ => return,
    };
    if sep_u <= 0.0 || sep_v <= 0.0 {
        return;
    }
    let dx = emu_to_px_subpixel(shadow.dx_emu, scale_fx);
    let dy = emu_to_px_subpixel(shadow.dy_emu, scale_fx);
    let blur_px = emu_to_px_subpixel(shadow.blur_emu, scale_fx);
    let ring = |inflate: f32| QuadPath {
        corners: [
            (
                c[0].0 + dx + inflate * miter[0].0,
                c[0].1 + dy + inflate * miter[0].1,
            ),
            (
                c[1].0 + dx + inflate * miter[1].0,
                c[1].1 + dy + inflate * miter[1].1,
            ),
            (
                c[2].0 + dx + inflate * miter[2].0,
                c[2].1 + dy + inflate * miter[2].1,
            ),
            (
                c[3].0 + dx + inflate * miter[3].0,
                c[3].1 + dy + inflate * miter[3].1,
            ),
        ],
    };
    // The shape's own silhouette in *device* space, plus the per-vertex
    // miter directions that inflate it — `None` for the kinds that keep a
    // dedicated path (`PathKind::shadow_outline` lists them and says
    // why). Computed once, outside the ring loop.
    let silhouette: Option<(Vec<(f32, f32)>, PolygonOffsetGeometry)> = kind
        .shadow_outline(local_ext.0, local_ext.1, custom_paths)
        .map(|local| quad_polygon_device_points(quad, &local))
        .and_then(|pts| polygon_offset_geometry(&pts).map(|geom| (pts, geom)));
    let fill_ring = |backend: &mut TinySkiaBackend, inflate: f32, paint: Rgba8| {
        // A true ellipse (and `smileyFace`, whose silhouette *is* that
        // inscribed ellipse) keeps its own elliptical rings: exact, and
        // strictly better than any polygon approximation of it. This
        // branch is deliberately first so the polygon path below extends
        // the old behaviour rather than replacing it.
        if kind == PathKind::Ellipse || matches!(kind, PathKind::SmileyFace { .. }) {
            backend.fill_quad_ellipse(&ring(inflate), paint);
        } else if let Some((pts, geom)) = silhouette.as_ref() {
            // The shape's true outline, offset along each vertex's own
            // miter so every *edge* moves by exactly `inflate` — the
            // same construction the quad path below uses, generalized to
            // N vertices by `polygon_offset_geometry`. The shadow's own
            // `(dx, dy)` translation is device-absolute and applied here.
            let offset = offset_polygon(pts, &geom.miter, inflate);
            let moved: Vec<(f32, f32)> =
                offset.iter().map(|&(x, y)| (x + dx, y + dy)).collect();
            backend.fill_polygon(&moved, paint);
        } else {
            backend.fill_quad(&ring(inflate), paint);
        }
    };
    if blur_px <= 0.0 {
        // No blur: the shadow is the exact offset silhouette at peak
        // alpha — one hard-edged fill, no ring stack. A glow with no
        // spread at all lands here too, as its dilated silhouette.
        fill_ring(backend, dilate_px, shadow.color);
        return;
    }
    let sigma = shadow_sigma_px(blur_px);
    let peak = f32::from(shadow.color.a) / 255.0;
    let mut prev_cum = 0.0f32;
    for (k, &cum_weight) in SHADOW_RING_CUMULATIVE.iter().enumerate() {
        let inflate = dilate_px + 2.0 * sigma * (1.0 - 2.0 * (k as f32) / 7.0);
        let cum = peak * cum_weight;
        let alpha = (cum - prev_cum) / (1.0 - prev_cum);
        prev_cum = cum;
        // A ring deflated past the shape's own size on either axis would
        // self-intersect — skip painting it (its area is entirely under
        // the opaque shape anyway) but keep the cumulative chain honest
        // for the rings after it.
        if sep_u + 2.0 * inflate <= 0.0 || sep_v + 2.0 * inflate <= 0.0 {
            continue;
        }
        let a_byte = (alpha * 255.0).round() as u8;
        if a_byte == 0 {
            continue;
        }
        fill_ring(
            backend,
            inflate,
            Rgba8 {
                r: shadow.color.r,
                g: shadow.color.g,
                b: shadow.color.b,
                a: a_byte,
            },
        );
    }
}

/// Per-vertex geometry [`paint_soft_edge_fill`]'s own ring stack shares
/// across every ring: [`paint_outer_shadow`]'s own per-corner miter-offset
/// technique (see that function's doc comment for the full derivation),
/// generalized from a fixed 4-corner quad to an arbitrary N-vertex convex
/// polygon (`N >= 3`) — a straight-edge preset's true silhouette
/// (`crate::scene::PathKind::polygon_points`, mapped into device space by
/// `crate::backend::quad_polygon_device_points`) is not always a
/// quadrilateral (three vertices for `PathKind::Triangle`, twelve for
/// `PathKind::Dodecagon`, …), and `PathKind::Ellipse`'s own bounding quad
/// (`quad.corners`, still exactly 4 points) reuses this same generalized
/// machinery too — see [`paint_soft_edge_fill`]'s own `ellipse` parameter.
struct PolygonOffsetGeometry {
    /// Vertex `i`'s own unit miter direction, scaled so each *edge* moves
    /// by exactly the inflation distance — [`paint_outer_shadow`]'s own
    /// `miter` array, generalized to `N` entries.
    miter: Vec<(f32, f32)>,
    /// The shortest perpendicular distance from the polygon's own centroid
    /// to any of its edges — [`paint_soft_edge_fill`]'s deflate-degeneracy
    /// guard: a ring deflated past this distance on its tightest edge
    /// would self-intersect, so REL-REQ-5 skips it (and, since deflation
    /// only grows deeper from there, every ring after it) rather than ever
    /// painting a wrong, self-overlapping shape — [`paint_outer_shadow`]'s
    /// own `sep_u`/`sep_v` guard's N-gon generalization (that one exploits
    /// the quad's own two edge-pair axes directly; an arbitrary polygon
    /// has no such fixed pair, so this takes the minimum over every edge
    /// instead).
    min_edge_dist: f32,
}

/// Compute [`PolygonOffsetGeometry`] for `points` (already device-space,
/// perimeter order, either winding) — `None` on any degenerate input:
/// fewer than three vertices, a zero-length edge, or a near-collinear/
/// reflex corner (the identical `denom < 1e-3` guard [`paint_outer_shadow`]
/// already has), REL-REQ-5, skip rather than spike.
#[allow(clippy::cast_precision_loss)]
fn polygon_offset_geometry(points: &[(f32, f32)]) -> Option<PolygonOffsetGeometry> {
    let n = points.len();
    if n < 3 {
        return None;
    }
    let center = {
        let (sx, sy) = points
            .iter()
            .fold((0.0f32, 0.0f32), |(sx, sy), &(x, y)| (sx + x, sy + y));
        (sx / n as f32, sy / n as f32)
    };
    // Outward unit normal of the edge from `a` to `b` — perpendicular,
    // oriented away from the polygon's own centroid (handles either
    // winding). `None` for a degenerate (zero-length) edge — the identical
    // closure [`paint_outer_shadow`] already has, generalized to N by
    // taking `center` as a parameter instead of a captured 4-corner
    // average.
    let outward_normal = |a: (f32, f32), b: (f32, f32)| -> Option<(f32, f32)> {
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let len = (ex * ex + ey * ey).sqrt();
        if len <= f32::EPSILON {
            return None;
        }
        let (mut nx, mut ny) = (-ey / len, ex / len);
        let mid = ((a.0 + b.0) / 2.0 - center.0, (a.1 + b.1) / 2.0 - center.1);
        if nx * mid.0 + ny * mid.1 < 0.0 {
            nx = -nx;
            ny = -ny;
        }
        Some((nx, ny))
    };
    // `normals[i]` is edge `i`'s own outward normal (the edge from vertex
    // `i` to vertex `i+1`) — computed once, reused both for the per-vertex
    // miter join below and for `min_edge_dist` here.
    let mut normals = Vec::with_capacity(n);
    let mut min_edge_dist = f32::INFINITY;
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        let normal = outward_normal(a, b)?;
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let dist = (mid.0 - center.0) * normal.0 + (mid.1 - center.1) * normal.1;
        if dist < min_edge_dist {
            min_edge_dist = dist;
        }
        normals.push(normal);
    }
    let mut miter = vec![(0.0f32, 0.0f32); n];
    for i in 0..n {
        let n_prev = normals[(i + n - 1) % n];
        let n_next = normals[i];
        let denom = 1.0 + n_prev.0 * n_next.0 + n_prev.1 * n_next.1;
        if denom < 1e-3 {
            return None;
        }
        miter[i] = ((n_prev.0 + n_next.0) / denom, (n_prev.1 + n_next.1) / denom);
    }
    Some(PolygonOffsetGeometry {
        miter,
        min_edge_dist,
    })
}

/// Offset every vertex of `points` by `inflate` along its own
/// [`PolygonOffsetGeometry::miter`] direction — [`paint_outer_shadow`]'s
/// own inline `ring` closure, generalized to N vertices and with no
/// offset translation ([`paint_soft_edge_fill`] never moves the shape,
/// only grows/shrinks its own outline in place; a positive `inflate` grows
/// it outward, negative shrinks/deflates it inward).
fn offset_polygon(points: &[(f32, f32)], miter: &[(f32, f32)], inflate: f32) -> Vec<(f32, f32)> {
    points
        .iter()
        .zip(miter.iter())
        .map(|(&(x, y), &(mx, my))| (x + inflate * mx, y + inflate * my))
        .collect()
}

/// Paint one shape's resolved soft edge (`a:softEdge`, [`SoftEdgePaint`]'s
/// own `rad_emu`) as a stack of [`SHADOW_RING_COUNT`] concentric rings —
/// [`paint_outer_shadow`]'s own onion-skin gaussian-CDF-approximation
/// *technique*, reused wholesale (same ring count, same
/// [`SHADOW_RING_CUMULATIVE`] table, same `sigma = blur_px / 2.5`
/// empirical ratio), but applied as an INWARD-fading edge mask on `fill`
/// in place, rather than an outward offset copy behind the shape: no
/// `dx`/`dy` translation at all (this never moves the shape, only feathers
/// its own already-true silhouette edge), and every ring paints in `fill`
/// itself, not a separate shadow color. **Replaces the shape's ordinary
/// crisp fill entirely** — the caller (`paint_scene`) must not also call
/// `fill_quad`/`fill_quad_polygon`/`fill_quad_ellipse` for the same shape,
/// unlike `paint_outer_shadow`, which still leaves an opaque fill painted
/// afterward.
///
/// **Inward-only, not symmetric — an empirical finding, not a spec
/// reading**: real PowerPoint's own render of `Test_Examples/pptx/
/// lo_sd_shape-soft-edges.pptx` (hand-sampled from a COM-exported PNG,
/// 1280x720 @ 96dpi) shows the blurred edge fading entirely *inside* the
/// shape's own nominal boundary — zero coverage immediately outside it, no
/// outward bleed at all, full opacity reached roughly `2*rad` inward — not
/// a shadow-style symmetric blur straddling the edge. Modeled here as
/// `alpha(d) = Phi((d - rad) / sigma)` for `d` = inward distance from the
/// true edge (`d = 0` exactly on the edge, `d > 0` inside): at `d = 0`,
/// `alpha = Phi(-rad/sigma) = Phi(-2.5) ~= 0.006` (negligible, matches the
/// observed near-zero right at the edge); at `d = 2*rad`, `alpha =
/// Phi(+2.5) ~= 0.994` (near-opaque, matches the observed near-full
/// coverage `~2*rad` inward). Restated in [`paint_outer_shadow`]'s own
/// ring-inflate variable `e` (positive = outward from the true edge,
/// negative = deflate/inward, `d = -e`): `alpha(e) = Phi((-e - rad) /
/// sigma) = Phi(-(e + rad) / sigma)` — substituting `u = e + rad` gives
/// exactly `Phi(-u/sigma)`, [`paint_outer_shadow`]'s own cumulative
/// formula with `u` playing the role its own `inflate` variable already
/// does — so ring `k`'s *actual* inflate is shadow's own `e_k = 2*sigma*(1
/// - 2k/7)` shifted inward by `rad_px` (`e_k - rad_px`), while the
/// cumulative alpha at that ring is [`SHADOW_RING_CUMULATIVE`]`[k]`
/// unchanged — no new table, just a different geometric placement of the
/// identical values. Every one of shadow's eight ring bands lands at a
/// negative (inward) actual inflate here (since `rad = 2.5*sigma`, the
/// shift always exceeds shadow's own outermost `+2*sigma` band), matching
/// the "no outward bleed" finding structurally, not by a separate clamp.
///
/// **Disclosed fit tolerance**: this reuses shadow's own `sigma = blur_px
/// / 2.5` ratio (established for `a:outerShdw`, not independently re-fit
/// for `a:softEdge`) for consistency rather than a fresh, separately-tuned
/// constant; a direct curve fit against the same reference render found
/// the best-matching effective radius/sigma pair somewhat off this exact
/// ratio (within roughly 20%) — close enough that the visible falloff
/// width and position are right (verified by direct pixel sampling, see
/// `docs/PROGRESS.md`), but not a pixel-exact match, the same "measured,
/// not perfect" posture [`paint_outer_shadow`]'s own doc comment already
/// discloses for its own reference fixture.
///
/// **The innermost ring snaps to full `peak` opacity**, not the table's
/// own `0.9772` — see the loop's own `last_ring` comment for why this
/// (harmless for `paint_outer_shadow`, which layers an opaque shape on
/// top regardless) matters here: without it, every soft-edged shape's
/// entire interior — not just its edge band — would sit ~2.3% short of
/// full opacity forever, a real, avoidable fidelity gap this function
/// does not carry.
///
/// **`ellipse`**: when `true`, `points` is `quad.corners` (still 4 points
/// — [`PathKind::Ellipse`] has no independent vertex list of its own) and
/// each ring paints via [`RasterBackend::fill_quad_ellipse`] (the box
/// inflated/deflated, then the ellipse inscribed in *that* box — the exact
/// same approximation [`paint_outer_shadow`]'s own `Ellipse` branch already
/// uses); when `false`, `points` is the shape's real polygon/rect vertex
/// list and each ring paints via [`RasterBackend::fill_polygon`] directly.
///
/// **Scope**: only [`PathKind::Rect`]/[`PathKind::Ellipse`]/the straight-
/// edge polygon group (`Diamond`/`Triangle`/`RightTriangle`/the flow-chart
/// polygon kinds/`Dodecagon`) ever reach this function (`paint_scene`'s
/// own `match kind` wiring) — `RoundRect` (curved corners, no cheap offset
/// path yet) and the two arrow presets (`arrow_points`, not
/// `polygon_points`, and a non-convex notch where the shaft meets the
/// head) are a disclosed v1 scope gap: a soft edge authored on one of
/// those still paints the old crisp fill, unblurred. Degenerate geometry
/// (fewer than 3 vertices, a zero-length edge, a near-collinear corner, or
/// a ring deflated past the polygon's own tightest edge) skips that one
/// ring (or, for the vertex list itself, the whole shape) rather than ever
/// painting a self-intersecting spike (REL-REQ-5).
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn paint_soft_edge_fill(
    backend: &mut TinySkiaBackend,
    points: &[(f32, f32)],
    fill: Rgba8,
    rad_emu: i64,
    scale_fx: i64,
    ellipse: bool,
) {
    if fill.a == 0 {
        return; // fully transparent: nothing could ever paint
    }
    let Some(geometry) = polygon_offset_geometry(points) else {
        return;
    };
    let fill_ring = |backend: &mut TinySkiaBackend, ring_points: &[(f32, f32)], paint: Rgba8| {
        if ellipse {
            if let [a, b, c, d] = *ring_points {
                backend.fill_quad_ellipse(
                    &QuadPath {
                        corners: [a, b, c, d],
                    },
                    paint,
                );
            }
        } else {
            backend.fill_polygon(ring_points, paint);
        }
    };
    let rad_px = emu_to_px_subpixel(rad_emu, scale_fx);
    if rad_px <= 0.0 {
        // No blur: paint the plain crisp polygon at full opacity — same
        // "blurRad = 0 degrades to the exact hard-edged silhouette"
        // posture `paint_outer_shadow`'s own doc comment already states.
        fill_ring(backend, points, fill);
        return;
    }
    let sigma = rad_px / 2.5;
    let peak = f32::from(fill.a) / 255.0;
    let mut prev_cum = 0.0f32;
    let last_ring = SHADOW_RING_CUMULATIVE.len() - 1;
    for (k, &cum_weight) in SHADOW_RING_CUMULATIVE.iter().enumerate() {
        let inflate = 2.0 * sigma * (1.0 - 2.0 * (k as f32) / 7.0) - rad_px;
        // The innermost ring snaps its cumulative target to the full
        // `peak` rather than the table's own `Phi(2*sigma) ~= 0.9772` —
        // `paint_outer_shadow` never needs this (its own opaque shape,
        // painted afterward, already covers the ~2.3% residual gap its
        // table leaves), but this ring stack *is* the shape's entire
        // fill: anything at or past the innermost ring's own footprint
        // must reach true 100% coverage (real PowerPoint's own unblurred
        // interior), not visibly asymptote just short of it.
        let cum = if k == last_ring {
            peak
        } else {
            peak * cum_weight
        };
        let alpha = (cum - prev_cum) / (1.0 - prev_cum);
        prev_cum = cum;
        // See `PolygonOffsetGeometry::min_edge_dist`'s own doc comment.
        if geometry.min_edge_dist + inflate <= 0.0 {
            continue;
        }
        let a_byte = (alpha * 255.0).round() as u8;
        if a_byte == 0 {
            continue;
        }
        let ring_points = offset_polygon(points, &geometry.miter, inflate);
        fill_ring(
            backend,
            &ring_points,
            Rgba8 {
                r: fill.r,
                g: fill.g,
                b: fill.b,
                a: a_byte,
            },
        );
    }
}

/// [`paint_scene`]'s own `background_fill_rect` branch: ECMA-376
/// `a:stretch/a:fillRect`'s destination-rect inset (see [`BgFillRect`]'s
/// own doc comment for how this differs from [`ImageCrop`]'s source-rect
/// crop), applied to the full `(0, 0)..(w, h)` canvas quad the pre-existing
/// unconditional stretch used unconditionally. `fill_rect.l_pct1000`/
/// `t_pct1000`/`r_pct1000`/`b_pct1000` are each *device-pixel-space*
/// percentages of `w`/`h` respectively (the canvas is already in device
/// pixels by the time this runs, unlike `paint_tiled_background`'s own
/// EMU-space `tx_emu`/`ty_emu`, which still needs `scale_fx` — a fill-rect
/// inset is a plain fraction of whatever box it insets, no EMU quantity
/// involved at all).
///
/// **A negative inset is real, and it means the image overflows its own
/// destination.** This function used to clamp each raw percentage to
/// `[0, 100_000]`, on the stated grounds that `a:fillRect`'s own
/// real-world authored values are never negative. `Test_Examples/pptx/
/// poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1 disproves
/// that: its entire visible backdrop is a `p:bg/p:bgPr/a:blipFill`
/// carrying `<a:stretch><a:fillRect l="-18000" r="-18000"/></a:stretch>`,
/// so real PowerPoint stretches that photo across 136% of the slide
/// width, centred, and lets the canvas crop the overhang on both sides.
/// Flooring the two values to `0` painted it edge-to-edge instead -- the
/// same photo at 73.5% of its correct width, which is exact at the centre
/// column and progressively wrong toward either edge, and therefore
/// invisible to any spot check taken near the middle. Measured against
/// the PowerPoint ground truth: correlating this engine's own column
/// profile against PowerPoint's peaks at a horizontal factor of **1.360**
/// (r = 0.992, against r = 0.573 at 1.0), and on the fixture's text-free
/// photo rows that factor takes blurabs from 10.248 to 0.584.
///
/// [`ImageCrop`]'s own `a:srcRect` insets were always deliberately signed,
/// and `xenon_core::image::fill_rect_as_crop` -- the *shape* blipFill path
/// for this same `a:fillRect` element -- already handled negatives
/// correctly. This brings the background path in line with both.
///
/// A negative inset puts the quad's own corners outside the canvas, which
/// is the entire point: [`RasterBackend::fill_quad_image`] maps the image
/// onto that larger quad and the pixmap clips whatever falls off, so
/// "PowerPoint crops the overhang" needs no extra clipping step here.
///
/// Still clamped defensively so the result is never a negative- or
/// zero-width/height rect regardless of what the caller passes
/// (REL-REQ-5): each raw percentage is clamped to `[-100_000, 100_000]`
/// -- the same ceiling this always had, with the floor moved to its own
/// mirror image rather than removed, so a garbled attribute still cannot
/// demand an unboundedly large paint -- and then `x1`/`y1` is floored at
/// `x0`/`y0` so an individually-in-range-but-jointly-degenerate pair
/// (`l + r >= 100_000`) collapses that axis to a single point (a
/// zero-width paint, not an inverted or panicking one) rather than
/// swapping the quad's own corners.
/// `xenon_core::theme::bg_blip_fill_fill_rect` already normalizes this
/// exact degenerate case back to `0`/`0` before it ever reaches here (see
/// that function's own doc comment) — this is an independent, cheaper
/// second guard for any other caller that builds a [`BgFillRect`] by hand.
fn bg_fill_rect_quad(w: u32, h: u32, fill_rect: &BgFillRect) -> QuadPath {
    #[allow(clippy::cast_precision_loss)]
    let (w_f32, h_f32) = (w as f32, h as f32);
    #[allow(clippy::cast_precision_loss)]
    let pct = |v: i32| v.clamp(-100_000, 100_000) as f32 / 100_000.0;
    let x0 = w_f32 * pct(fill_rect.l_pct1000);
    let y0 = h_f32 * pct(fill_rect.t_pct1000);
    let x1 = (w_f32 * (1.0 - pct(fill_rect.r_pct1000))).max(x0);
    let y1 = (h_f32 * (1.0 - pct(fill_rect.b_pct1000))).max(y0);
    QuadPath {
        corners: [(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
    }
}

/// A pathological `a:tile@sx`/`@sy` (far below 100%, adversarial or
/// authored) tiling a large canvas with tiny tiles could otherwise demand
/// an unbounded number of [`RasterBackend::fill_quad_image`] calls —
/// [`paint_tiled_background`] refuses to loop past this many tiles total,
/// falling back to the caller's own pre-existing single-stretch behavior
/// instead (REL-REQ-5: never hang, never crash). Not an ECMA-376
/// requirement, a performance/DoS guard only; the real motivating fixture
/// (`Test_Examples/pptx/poi_pptx2svg.pptx` slide1, 960x720px canvas,
/// 128x128px tile at 100% scale) needs only 48 tiles, far under this.
const MAX_BACKGROUND_TILES: i64 = 65_536;

/// [`paint_scene`]'s own `background_tile` branch: ECMA-376 `a:tile`'s
/// repeat-paint step, called once per slide render. Computes one tile's
/// own device-pixel size — the decoded image's native `width`/`height`,
/// scaled by `tile`'s own `sx_pct1000`/`sy_pct1000` (Pct1000, a
/// non-positive value defaulting to `100_000` = 100%, i.e. native size —
/// the same "garbled/absent -> ECMA's own stated default" posture
/// `xenon_core::theme::bg_blip_fill_tile` already applies when *reading*
/// these fields; this is the second, paint-time half, since only here is
/// a real `scale_fx` and decoded image available), through the same
/// EMU -> device-px pipeline (`EMU_PER_PX_AT_SCALE_1`, [`emu_to_px_scaled`])
/// every other quantity in this module already goes through — then
/// paints a grid of independent [`RasterBackend::fill_quad_image`] calls,
/// one per tile, starting from `tile`'s own `tx_emu`/`ty_emu` phase
/// offset (reduced into `[0, tile size)` via `rem_euclid`, so an offset
/// larger than one tile period, or negative, still lands at the correct
/// visual phase), covering the whole canvas.
///
/// **No separate edge-tile clipping step**: a tile quad whose own right/
/// bottom edge extends past the canvas (the last column/row, whenever the
/// canvas size is not an exact multiple of the tile size — the
/// overwhelmingly common case) needs none — [`RasterBackend::
/// fill_quad_image`] fills through a concrete polygon path, and
/// `tiny_skia::Pixmap::fill_path` already clips to the pixmap's own
/// allocated bounds, so a corner beyond `(w, h)` simply rasterizes
/// nothing out there.
///
/// **`tl`-alignment only, `flip` ignored**: the grid's own first tile is
/// always anchored at the canvas's own top-left corner (`a:tile@algn`,
/// which selects one of eight *other* corner/edge anchors, is not read at
/// all — `xenon_core::theme::BgTileInfo` carries no `algn` field; see
/// that type's own doc comment) and every tile paints identically
/// (`a:tile@flip`'s alternate-tile mirroring is not implemented either) —
/// a disclosed, narrower-than-full-`CT_TileInfoProperties` scope, not a
/// silently incomplete one.
///
/// Returns `false` — meaning [`paint_scene`]'s own caller must still fall
/// back to its pre-existing full-canvas stretch — on any degenerate
/// input: a computed tile size `<= 0` device px on either axis (a zero/
/// near-zero `sx`/`sy`, or an image so small at this render scale it
/// rounds to zero), or a tile grid whose total tile count would exceed
/// [`MAX_BACKGROUND_TILES`]. Returns `true` once at least one
/// `fill_quad_image` call has actually been made.
fn paint_tiled_background(
    backend: &mut TinySkiaBackend,
    w: u32,
    h: u32,
    image: &ImagePaint,
    tile: &BgTileInfo,
    scale_fx: i64,
    density: Option<ImageDensity>,
) -> bool {
    let tile_w_emu = tile_dim_emu(
        density.map_or(native_emu_at_96_dpi(image.width), |d| {
            d.native_x_emu(image.width)
        }),
        tile.sx_pct1000,
    );
    let tile_h_emu = tile_dim_emu(
        density.map_or(native_emu_at_96_dpi(image.height), |d| {
            d.native_y_emu(image.height)
        }),
        tile.sy_pct1000,
    );
    let tile_w_px = emu_to_px_scaled(tile_w_emu, scale_fx);
    let tile_h_px = emu_to_px_scaled(tile_h_emu, scale_fx);
    if tile_w_emu <= 0 || tile_h_emu <= 0 || tile_w_px <= 0 || tile_h_px <= 0 {
        return false;
    }

    // The first tile at or before the canvas origin: reducing the phase
    // into `[0, tile size)` first (`rem_euclid`, sign-symmetric — a
    // negative tx/ty lands at the same visual phase a positive one would)
    // then stepping back one full tile guarantees `start_x`/`start_y` are
    // always <= 0, so the grid below always fully covers `x=0`/`y=0`.
    // Kept in EMU, not device px, for the same reason the loop below is:
    // see the `x0_emu`/`x1_emu` comment there.
    let start_x_emu = tile.tx_emu.rem_euclid(tile_w_emu) - tile_w_emu;
    let start_y_emu = tile.ty_emu.rem_euclid(tile_h_emu) - tile_h_emu;
    let (start_x, start_y) = (
        emu_to_px_scaled(start_x_emu, scale_fx),
        emu_to_px_scaled(start_y_emu, scale_fx),
    );

    // Manual ceiling division (`i64::div_ceil` is still unstable for
    // *signed* integers on this workspace's pinned toolchain, unlike the
    // already-stable unsigned version) -- safe here since both the
    // numerator (`w`/`h` already pixel-cap-checked positive, `start_x`/
    // `start_y` always `<= 0`) and the divisor (`tile_w_px`/`tile_h_px`,
    // already checked `> 0` just above) are positive. The `+ 1` covers
    // the one extra column/row a fractional tile period can need: the
    // count is derived from the *rounded* period, so with a true period
    // of, say, 163.83px rounding to 164, `cols` can come out one short
    // of what the exact-EMU positions below actually reach. Painting one
    // tile past the edge costs nothing (`fill_path` clips to the pixmap).
    let cols = (i64::from(w) - start_x + tile_w_px - 1) / tile_w_px + 1;
    let rows = (i64::from(h) - start_y + tile_h_px - 1) / tile_h_px + 1;
    if cols <= 0
        || rows <= 0
        || i128::from(cols) * i128::from(rows) > i128::from(MAX_BACKGROUND_TILES)
    {
        return false;
    }

    for row in 0..rows {
        // Each tile's own edges are converted from EMU *independently*
        // rather than stepping by a pre-rounded integer pixel period.
        // A tile period is very often fractional in device px -- the
        // motivating fixture's is 163.83px -- and accumulating a rounded
        // 164 drifts a further 0.17px per repeat, ~0.7px by the bottom of
        // a 720px canvas, which is exactly the kind of slow slide that
        // decorrelates a fine background texture from PowerPoint's own.
        // Taking column `c`'s right edge from `(c + 1) * period` (not
        // `c`'s left edge plus a rounded width) also makes it *identical*
        // to column `c + 1`'s left edge, so this leaves no seams.
        let y0_emu = tile_origin_emu(start_y_emu, row, tile_h_emu);
        let y1_emu = tile_origin_emu(start_y_emu, row + 1, tile_h_emu);
        #[allow(clippy::cast_precision_loss)]
        let (y0, y1) = (
            emu_to_px_scaled(y0_emu, scale_fx) as f32,
            emu_to_px_scaled(y1_emu, scale_fx) as f32,
        );
        for col in 0..cols {
            let x0_emu = tile_origin_emu(start_x_emu, col, tile_w_emu);
            let x1_emu = tile_origin_emu(start_x_emu, col + 1, tile_w_emu);
            #[allow(clippy::cast_precision_loss)]
            let (x0, x1) = (
                emu_to_px_scaled(x0_emu, scale_fx) as f32,
                emu_to_px_scaled(x1_emu, scale_fx) as f32,
            );
            let quad = QuadPath {
                corners: [(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            };
            backend.fill_quad_image(&quad, image);
        }
    }
    true
}

/// One tile grid line's own EMU coordinate: `start + index * period`,
/// computed in `i128` and clamped, so an adversarially large authored
/// `sx`/`sy` saturates instead of wrapping (a saturated coordinate is
/// already far outside any renderable canvas).
fn tile_origin_emu(start_emu: i64, index: i64, period_emu: i64) -> i64 {
    let v = i128::from(start_emu) + i128::from(index) * i128::from(period_emu);
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// The fallback native size, in EMU, for an image axis `px` pixels long
/// whose bytes declare no physical resolution at all
/// ([`crate::image::image_density`] returned `None`): one image pixel
/// per device pixel at scale 1.0, i.e. 96 DPI, which is
/// [`EMU_PER_PX_AT_SCALE_1`] by construction. This was this function's
/// *unconditional* behaviour before `pHYs`/JFIF density was read; it
/// remains correct for the images that genuinely carry no opinion.
fn native_emu_at_96_dpi(px: u32) -> i64 {
    i64::from(px).saturating_mul(EMU_PER_PX_AT_SCALE_1)
}

/// One tile axis's own repeat period, in EMU: the image's own
/// **native** size on that axis (`native_emu`, from the bytes' declared
/// physical resolution via [`crate::image::ImageDensity`], or
/// [`native_emu_at_96_dpi`] when they declare none) scaled by `pct1000`
/// — `a:tile@sx`/`@sy`, where a non-positive value (absent was already
/// defaulted by `xenon_core::theme::bg_blip_fill_tile`, so `<= 0` here
/// only ever means a genuinely authored zero/negative `sx`/`sy`,
/// ECMA-nonsensical) falls back to `100_000` = 100% rather than
/// producing a zero/negative tile.
///
/// Stays in EMU rather than converting to device px here: the caller
/// positions every tile edge from its own exact EMU coordinate, so
/// rounding once per grid line is the last step, not an input to the
/// stepping (see [`paint_tiled_background`]'s own loop comment).
///
/// All intermediate arithmetic is `i128` specifically so a large,
/// adversarial `pct1000` (parsed as a bare `i32`, so up to ~2.1 billion,
/// i.e. ~21474%) cannot overflow the multiply the way it could in `i64`
/// — the final `i64::try_from` only ever saturates on such a degenerate
/// input, at which point the resulting tile is already far larger than
/// any reachable canvas edge (`MAX_RENDER_EDGE_PX`), so clamping changes
/// no real, in-range result.
fn tile_dim_emu(native_emu: i64, pct1000: i32) -> i64 {
    let pct1000 = if pct1000 > 0 {
        i128::from(pct1000)
    } else {
        100_000
    };
    let scaled_emu = i128::from(native_emu) * pct1000 / 100_000;
    i64::try_from(scaled_emu).unwrap_or(i64::MAX)
}

#[allow(clippy::too_many_arguments)]
fn render_scene_png_core(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        &[],
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        &[],
        None,
        None,
        None,
        None,
        None,
        // `background_alpha_pct1000`: this entry point resolves no
        // background image at all (the `None` three lines up), so there is
        // nothing for an opacity scale to apply to.
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
        &crate::wmf::NoFaces,
        None,
        &[],
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// [`render_scene_png_core`]'s JPEG sibling — same [`paint_scene`] call,
/// diverging only at the final [`encode_jpeg`] call. See
/// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]'s
/// own doc comment for the full account.
#[allow(clippy::too_many_arguments)]
fn render_scene_jpeg_core(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        &[],
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        &[],
        None,
        None,
        None,
        None,
        None,
        // `background_alpha_pct1000`: this entry point resolves no
        // background image at all (the `None` three lines up), so there is
        // nothing for an opacity scale to apply to.
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
        &crate::wmf::NoFaces,
        None,
        &[],
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]'s
/// sibling with one further capability layered on top: shapes whose
/// `ObjectId` appears in `ole_placeholders` paint SPEC-17's own OLE/
/// embedded-object "framed placeholder" ([`crate::placeholder::
/// ole_object_placeholder`], [`paint_scene`]'s own doc comment for the
/// full account of why this replaces every other paint step for that node
/// rather than layering under/over it the way `images` layers under
/// `fill`/`gradient`) instead of the silent nothing a `p:graphicFrame`
/// painted before this function existed. A shape absent from
/// `ole_placeholders` renders exactly as
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]
/// would, so this is behavior-identical whenever `ole_placeholders` is
/// empty.
///
/// **Why a new function rather than extending
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]
/// in place** (the convention `xenon_core::render::render_slide_png_with_theme`'s
/// own doc comment states for *that* crate's "current richest entry
/// point"): that function's own signature is pinned by roughly a dozen
/// existing call sites across this module's own unit tests and
/// `xenon-core`'s `render_e2e.rs` suite; [`paint_scene`]'s own doc comment
/// has the full account of why the new parameter lives one layer down
/// instead (`render_scene_png_core`/`render_scene_jpeg_core` both default
/// it to `&[]`) rather than rippling through every one of those. This
/// function, and its JPEG sibling below, are the only two callers that
/// ever pass a real `ole_placeholders` list — `xenon_core::render::
/// resolve_slide_render_inputs`'s own new `ole_objects` field.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        &[],
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        None,
        None,
        None,
        None,
        None,
        // `background_alpha_pct1000`: this entry point resolves no
        // background image at all (the `None` three lines up), so there is
        // nothing for an opacity scale to apply to.
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
        &crate::wmf::NoFaces,
        None,
        &[],
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// The direct JPEG sibling of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders`]
/// — identical parameters and paint pipeline, diverging only at the final
/// [`encode_jpeg`] call, same relationship
/// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]
/// already has with its own PNG sibling.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        &[],
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        None,
        None,
        None,
        None,
        None,
        // `background_alpha_pct1000`: this entry point resolves no
        // background image at all (the `None` three lines up), so there is
        // nothing for an opacity scale to apply to.
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
        &crate::wmf::NoFaces,
        None,
        &[],
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders`]'s
/// sibling with one further capability layered on top: `background_image`
/// (`xenon_core::image::resolve_slide_background_image`, SPEC-04's own
/// background chain applied to the `p:bg/p:bgPr/a:blipFill` picture-fill
/// choice, which `background`'s own solid [`Rgba8`] never covers), when
/// `Some`, paints the whole canvas — stretched to exactly the resolved
/// slide pixel dimensions — as the base layer, immediately after
/// `background`'s own solid fill and before any shape ([`paint_scene`]'s
/// own doc comment has the full account: PNG decode tried first, JPEG on
/// PNG failure, undecodable bytes simply leaving `background`'s solid
/// fill as-is). `background_image = None` is behavior-identical to
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders`].
///
/// **`background_tile`** (`xenon_core::theme::bg_blip_fill_tile`, the
/// same `p:bg/p:bgPr/a:blipFill`'s own `EG_FillModeProperties` choice,
/// read one level deeper than `background_image` itself): when `Some`
/// *and* `background_image` decodes successfully, [`paint_tiled_background`]
/// paints a repeating grid instead of one full-canvas stretch — ECMA-376
/// `a:tile` (ECMA's own default when neither `a:tile` nor `a:stretch` is
/// present is stretch-to-fill, so `background_tile = None` is exactly
/// today's pre-existing, unchanged stretch behavior, not a regression for
/// every background image that isn't authored as a tile). Threaded
/// through as one more parameter on *this exact function* rather than a
/// new `..._and_background_tile` sibling: unlike `ole_placeholders`/
/// `background_image` themselves (each of which needed a new function
/// because `render_scene_png_core`'s own dozen-plus pre-existing callers
/// had to stay signature-stable), this function has exactly two callers
/// in the whole workspace (this crate's own doc comments aside) —
/// `xenon_core::render::render_slide_png_with_theme` and its JPEG
/// sibling — so extending it in place, the same posture that function's
/// own doc comment mandates for itself, costs nothing here either.
///
/// **`line_ends`**: the same "extend in place" posture, one more
/// parameter later — shapes whose `ObjectId` appears here paint a
/// filled-triangle arrowhead decoration at whichever end(s)
/// [`LineEndArrows`] marks (`a:ln/a:headEnd`/`a:tailEnd@type="triangle"`/
/// `"arrow"`, connector (`p:cxnSp`) line-end decorations that were
/// previously authored and silently never painted). Reaches
/// [`PathKind::Rect`] nodes (the `kind` every *straight* connector still
/// resolves to — no dedicated `PathKind` exists for a straight line/
/// connector preset, [`crate::scene`]'s own honesty note) and, since the
/// `curvedConnector2`–`5` preset family landed, [`PathKind::
/// CurvedConnector2`]/[`PathKind::CurvedConnector3`]/[`PathKind::
/// CurvedConnector4`]/[`PathKind::CurvedConnector5`] nodes too — each
/// arm orients its own arrowhead along its own true endpoint direction
/// (the straight corner-to-corner line for `Rect`, the curve's own
/// tangent at `t=0`/`t=1` for the four curved kinds — see the
/// `CurvedConnector*` match arm's own comment in [`paint_scene`]); a
/// shape absent from `line_ends`, or one painted as any other
/// `PathKind`, renders exactly as before this parameter existed, so
/// this is behavior-identical whenever `line_ends` is empty. Each
/// triangle paints in the shape's own resolved `strokes` color (no
/// entry there ⇒ no arrowhead either, the same "absent = no paint,
/// never a fabricated default" posture every other paint parameter in
/// this module already has) and is sized proportional to the shape's
/// own resolved `width_px` — see [`arrowhead_triangle_points`]'s own
/// doc comment for the exact geometry and this feature's disclosed v1
/// scope (`triangle`/`arrow` end types only, one fixed size).
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        &[],
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        // These two thinner entry points expose no background-opacity
        // parameter of their own: no caller of theirs resolves one.
        // `None` is `a:alphaModFix`'s own absent-means-opaque identity,
        // so their paint is unchanged.
        line_ends,
        &[],
        &[],
        &[],
        &[],
        None,
        &crate::wmf::NoFaces,
        None,
        &[],
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// The direct JPEG sibling of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image`]
/// — identical parameters and paint pipeline, diverging only at the final
/// [`encode_jpeg`] call, same relationship every other PNG/JPEG pair in
/// this module already has.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        &[],
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        // These two thinner entry points expose no background-opacity
        // parameter of their own: no caller of theirs resolves one.
        // `None` is `a:alphaModFix`'s own absent-means-opaque identity,
        // so their paint is unchanged.
        line_ends,
        &[],
        &[],
        &[],
        &[],
        None,
        &crate::wmf::NoFaces,
        None,
        &[],
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// The true richest pair: both
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image`]'s
/// `line_ends` and
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_and_shadows`]'s
/// `shadows` layered on together, rather than each other's `&[]`
/// placeholder for the capability it doesn't carry — this is the
/// function `xenon_core::render::render_slide_png_with_theme` (the
/// pinned "current richest render entry point") actually calls, so both
/// arrowhead decorations and outer drop shadows reach the same render.
/// `line_ends = &[]` and/or `shadows = &[]` is behavior-identical to
/// whichever of the two narrower siblings above is missing that
/// capability, so this doesn't change any existing caller's output.
///
/// **`soft_edges`** (`a:softEdge`, [`paint_scene`]'s own doc comment has
/// the full account): added in place rather than as yet another new
/// sibling — this function has exactly two real callers in the whole
/// workspace (`xenon_core::render::render_slide_png_with_theme` and its
/// JPEG sibling), the identical "extending in place costs nothing" posture
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image`]'s
/// own doc comment already argues for its own `background_tile`/
/// `line_ends` parameters. `soft_edges = &[]` is behavior-identical to
/// this function's own pre-existing behavior.
///
/// **`background_gradient`** (`p:bg/p:bgPr/a:gradFill`, `xenon_core::
/// theme::resolve_slide_background_gradient` — `background`'s own
/// gradient-fill sibling, which that plain [`Rgba8`] never covers): added
/// in place, the identical "exactly two real callers" posture `soft_edges`
/// just above already established for itself. `Some` paints a full-canvas
/// linear gradient ([`RasterBackend::fill_quad_gradient`], no new backend
/// primitive needed — see [`paint_scene`]'s own doc comment for the exact
/// paint-order placement, between the solid `background` and
/// `background_image`) instead of leaving `background`'s own flat color as
/// the base layer; `background_gradient = None` is behavior-identical to
/// this function's own pre-existing behavior.
///
/// **`background_path_gradient`** (`background_gradient`'s own
/// `a:path path="circle"` sibling, `xenon_core::theme::
/// ResolvedBgGradient::Path` — reached when the winning background-chain
/// level's gradient is radial rather than linear, in practice via a
/// `p:bg/p:bgRef` pointing at a theme `a:gradFill` style-matrix slot):
/// added in place for the same "exactly two real callers" reason, and
/// painted at the identical point in the paint order onto the identical
/// full-canvas quad, only through
/// [`RasterBackend::fill_quad_path_gradient`] instead. At most one of the
/// two is ever `Some` (`xenon_core` resolves both from a single chain
/// walk returning one enum), and `background_path_gradient = None` is
/// behavior-identical to this function's own pre-existing behavior.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    custom_paths: &[(ObjectId, CustomPath)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    glows: &[(ObjectId, GlowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
    // The WMF face resolver `paint_scene` needs to paint an embedded
    // metafile's own `META_EXTTEXTOUT` (see that parameter's own
    // comment). Only the two widest entry points expose it: they are the
    // ones a caller with real font machinery -- `xenon_core::render` --
    // actually uses, and it must agree with whatever that caller uses to
    // decide a metafile is paintable at all.
    metafile_faces: &dyn crate::wmf::WmfFaces,
    background_path_gradient: Option<&PathGradient>,
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        line_ends,
        shadows,
        glows,
        soft_edges,
        path_gradients,
        background_gradient,
        metafile_faces,
        background_path_gradient,
        &[],
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// The entry point just above with one more table: `shape3d`, the shapes under `a:scene3d` and how each is lit ([`crate::light3d`]). An empty table is that entry point exactly.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_shadows_and_shape3d(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    custom_paths: &[(ObjectId, CustomPath)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    glows: &[(ObjectId, GlowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
    // The WMF face resolver `paint_scene` needs to paint an embedded
    // metafile's own `META_EXTTEXTOUT` (see that parameter's own
    // comment). Only the two widest entry points expose it: they are the
    // ones a caller with real font machinery -- `xenon_core::render` --
    // actually uses, and it must agree with whatever that caller uses to
    // decide a metafile is paintable at all.
    metafile_faces: &dyn crate::wmf::WmfFaces,
    background_path_gradient: Option<&PathGradient>,
    shape3d: &[(ObjectId, Shape3dPaint)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        line_ends,
        shadows,
        glows,
        soft_edges,
        path_gradients,
        background_gradient,
        metafile_faces,
        background_path_gradient,
        shape3d,
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// The direct JPEG sibling of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows`]
/// — identical parameters and paint pipeline, diverging only at the final
/// [`encode_jpeg`] call, same relationship every other PNG/JPEG pair in
/// this module already has.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    custom_paths: &[(ObjectId, CustomPath)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    glows: &[(ObjectId, GlowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
    // The WMF face resolver `paint_scene` needs to paint an embedded
    // metafile's own `META_EXTTEXTOUT` (see that parameter's own
    // comment). Only the two widest entry points expose it: they are the
    // ones a caller with real font machinery -- `xenon_core::render` --
    // actually uses, and it must agree with whatever that caller uses to
    // decide a metafile is paintable at all.
    metafile_faces: &dyn crate::wmf::WmfFaces,
    background_path_gradient: Option<&PathGradient>,
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        line_ends,
        shadows,
        glows,
        soft_edges,
        path_gradients,
        background_gradient,
        metafile_faces,
        background_path_gradient,
        &[],
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// The entry point just above with one more table: `shape3d`, the shapes under `a:scene3d` and how each is lit ([`crate::light3d`]). An empty table is that entry point exactly.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_shadows_and_shape3d(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
    custom_paths: &[(ObjectId, CustomPath)],
    strokes: &[(ObjectId, Rgba8)],
    widths: &[(ObjectId, i64)],
    styles: &[(ObjectId, StrokeStyle)],
    scale_fx: i64,
    background: Rgba8,
    gradients: &[(ObjectId, LinearGradient)],
    glyph_runs: &[(ObjectId, GlyphRunPaint)],
    font_bytes: &[u8],
    images: &[(ObjectId, Vec<u8>, ImageCrop)],
    ole_placeholders: &[ObjectId],
    background_image: Option<&[u8]>,
    background_tile: Option<&BgTileInfo>,
    background_fill_rect: Option<&BgFillRect>,
    background_duotone: Option<&Duotone>,
    background_alpha_pct1000: Option<i32>,
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    glows: &[(ObjectId, GlowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
    // The WMF face resolver `paint_scene` needs to paint an embedded
    // metafile's own `META_EXTTEXTOUT` (see that parameter's own
    // comment). Only the two widest entry points expose it: they are the
    // ones a caller with real font machinery -- `xenon_core::render` --
    // actually uses, and it must agree with whatever that caller uses to
    // decide a metafile is paintable at all.
    metafile_faces: &dyn crate::wmf::WmfFaces,
    background_path_gradient: Option<&PathGradient>,
    shape3d: &[(ObjectId, Shape3dPaint)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
        resolved,
        fills,
        kinds,
        custom_paths,
        strokes,
        widths,
        styles,
        scale_fx,
        background,
        gradients,
        glyph_runs,
        font_bytes,
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        background_alpha_pct1000,
        line_ends,
        shadows,
        glows,
        soft_edges,
        path_gradients,
        background_gradient,
        metafile_faces,
        background_path_gradient,
        shape3d,
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// Map one glyph outline through `a:outerShdw`'s own scale+shear about a
/// horizontal anchor line -- [`paint_glyph_shadow`]'s geometry half.
///
/// ```text
/// x' = x + tan(kx) * (y - anchor_y) + dx
/// y' = anchor_y + sy * (y - anchor_y) + dy
/// ```
///
/// **The shear reads the UNSCALED distance from the anchor** (`y -
/// anchor_y`, not `sy * (y - anchor_y)`). That ordering is measured, not
/// chosen: fitting the shear coefficient freely against PowerPoint's own
/// render of `lo_sd_tdf114848.pptx` slide1 recovers -0.566, against
/// `tan(-30deg) = -0.577` -- and the post-scale ordering would have
/// required -0.173, which is nowhere near the fitted value.
///
/// Applied to every control point uniformly. An affine map's image of a
/// Bezier is exactly the Bezier of the mapped control points, so the
/// quads/cubics stay faithful rather than approximated -- the same
/// property [`crate::glyph`]'s own faux-italic shear already relies on.
fn shadow_skew_path(
    path: &GlyphPath,
    anchor_y: f32,
    sy: f32,
    tan_kx: f32,
    dx: f32,
    dy: f32,
) -> GlyphPath {
    let map = |x: f32, y: f32| -> (f32, f32) {
        let v = y - anchor_y;
        (x + tan_kx * v + dx, anchor_y + sy * v + dy)
    };
    let commands = path
        .commands
        .iter()
        .map(|cmd| match *cmd {
            GlyphPathCommand::MoveTo(x, y) => {
                let (x, y) = map(x, y);
                GlyphPathCommand::MoveTo(x, y)
            }
            GlyphPathCommand::LineTo(x, y) => {
                let (x, y) = map(x, y);
                GlyphPathCommand::LineTo(x, y)
            }
            GlyphPathCommand::QuadTo(cx, cy, x, y) => {
                let (cx, cy) = map(cx, cy);
                let (x, y) = map(x, y);
                GlyphPathCommand::QuadTo(cx, cy, x, y)
            }
            GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                let (cx0, cy0) = map(cx0, cy0);
                let (cx1, cy1) = map(cx1, cy1);
                let (x, y) = map(x, y);
                GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y)
            }
            GlyphPathCommand::Close => GlyphPathCommand::Close,
        })
        .collect();
    GlyphPath { commands }
}


/// Paint one shape's own resolved [`GlyphRunPaint`] — see
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs`]'s
/// own doc comment for the documented pen-origin/baseline
/// simplification this implements. `run.line_index` (0 = the shape's
/// own first line) pushes the baseline down by that many additional
/// resolved ems of *the line's own first run's* size — a documented,
/// narrow simplification, not `a:lnSpc` line-spacing resolution: a
/// paragraph at a smaller size than an earlier one is *not* positioned as
/// if the earlier line's own (larger) height had been used, since
/// nothing here tracks cumulative height across heterogeneous per-line
/// sizes, only `(line_index + 1) * this_lines_own_first_runs_em` (see
/// `shared_baseline_y`'s own doc below for why it is the *first* run's
/// size specifically, not each run's own). Every EMU quantity
/// (`sz_centipt` via the ECMA `1 pt = 12700 EMU` identity, already
/// folded into the same `* 127` factor
/// `xenon_layout::shape::advance_to_emu`'s own doc comment names; each
/// glyph's advance/offset) is converted through the same
/// `scale_fx`-aware `emu_to_px_scaled` every other resolved quantity in
/// this module already uses. A glyph whose id does not fit `u16` (never
/// true for a real OpenType/TrueType font, whose glyph ids are `u16` by
/// the format's own definition — REL-REQ-5 discipline, not an expected
/// path) is skipped, not fabricated. `line_index`'s own `+ 1` uses
/// `saturating_add` rather than a bare `+` for the identical REL-REQ-5
/// reason `xenon_core::text::resolve_shape_text_runs` guards its own
/// paragraph-index conversion with `u32::try_from` rather than `as`: a
/// `line_index` of `u32::MAX` is never produced by any caller this
/// engine ships today, but a bare `+ 1` would panic on overflow in a
/// debug/test build and silently wrap to line 0 in release — this way
/// it instead saturates at the largest representable line number, an
/// honestly-degenerate-but-never-crashing answer.
///
/// **Real weight selection vs. faux bold/italic** (gap #2 from
/// `docs/PROGRESS.md`'s "sixty-second run" entry, originally painting-
/// only; now font-intake-002-carlito-weights.md's own real-weight-file
/// wiring supersedes it whenever a caller supplies one):
/// [`GlyphRunPaint::font_bytes`], when `Some`, names this run's own real
/// matching weight file (`xenon_core::render::text_run_to_glyph_run`
/// always populates it via `xenon_core::fonts::carlito_face`) —
/// `resolved_font_bytes` below is `run.font_bytes.unwrap_or(font_bytes)`,
/// **this**, not the shared `font_bytes` parameter directly, is what
/// reaches [`crate::glyph::glyph_path_at`]/[`crate::glyph::
/// decoration_metrics`] for this run. Whether the faux transforms apply
/// is gated on `run.font_bytes.is_none()` (`has_font_override` below),
/// **not** on `run.bold`/`run.italic` alone: a real selected weight's own
/// outline already carries the correct bold/italic design, so applying a
/// faux transform on top of it would double-strengthen the effect (an
/// over-slanted italic-on-italic, an over-thickened bold-on-bold) —
/// visibly wrong, not merely redundant. Concretely: [`GlyphRunPaint::
/// italic`] only reaches [`crate::glyph::glyph_path_at`]'s own `italic`
/// shear parameter (`apply_faux_italic` below) when `font_bytes` is
/// `None` (the shear happens there, in font space, already correctly
/// pivoted on each glyph's own baseline — see that function's own doc
/// comment); [`GlyphRunPaint::bold`] only resolves [`FAUX_BOLD_WIDTH_RATIO`]
/// times this run's own `ppem` into a device-px stroke width
/// (`bold_stroke_width_px` below, passed to [`RasterBackend::
/// fill_glyph_path`]'s own `bold_stroke_width_px` parameter) under that
/// same `font_bytes.is_none()` condition — **this run's own resolved
/// size**, matching the exact size every other per-glyph quantity in this
/// function already scales by, not a fixed device-pixel weight that would
/// look proportionally wrong at a different render scale or font size.
/// When `font_bytes` is `Some` (the normal case for every real Carlito-
/// authored run today), `apply_faux_italic` is `false` and
/// `bold_stroke_width_px` is `None` regardless of `run.bold`/`run.italic`
/// — the selected real weight's own outline is painted exactly as its own
/// design intends, no transform layered on top.
///
/// **Pen continuation across runs sharing one line** (see this function's
/// own caller's, and its sibling entry point's, doc comments for the full
/// rule): `start_pen_x`, when `Some`, is the previous run's own ending
/// pen position on the *same* `line_index` — this run's own glyphs then
/// continue from there instead of starting at the shape's own left
/// corner. `None` (a shape's first run on a given line, or the shape's
/// only run) starts at `line_start_x` — `origin_x` plus this run's own
/// resolved [`GlyphRunPaint::line_start_offset_emu`] (`0` for left-aligned/
/// unaligned text, byte-identical to `origin_x` alone, exactly as this
/// function always computed before that field existed).
///
/// **One shared baseline per line, not one per run** (a real bug this
/// crate's own doc comment used to invite: before this fix, every run
/// independently recomputed `baseline_y` from *its own* `sz_centipt` —
/// harmless when every run on a line shares one size, but a real found
/// file (`Test_Examples/pptx/poi_pptx2svg.pptx` slide1's pangram
/// paragraph, `sz="2800"` throughout except one `sz="4700"` run) proved it
/// visibly wrong: at `line_index` 3, `(line_index + 1) * ppem` scales with
/// each run's own `ppem`, so the one larger-sized run's baseline landed
/// dramatically *lower* than its own line's other runs' baseline —
/// rendering as if it had wrapped to its own separate line entirely,
/// which it had not). `shared_baseline_y`, when `Some`, is the previous
/// run's own already-computed baseline on the *same* `line_index` — every
/// later run on that line reuses it verbatim rather than recomputing from
/// its own (possibly different) size, so a larger run within a line
/// extends further *above* the shared baseline (a taller glyph, correctly)
/// without moving the line itself. `None` (a shape's first run on a given
/// line) computes the baseline from *that* run's own size, exactly as
/// this function always has — the documented "each line's own em, no
/// cumulative height tracking" simplification above is therefore now
/// precisely "each line's own **first run's** em."
///
/// **Superscript/subscript** (`GlyphRunPaint::baseline_shift_pct1000`,
/// `a:rPr@baseline`, App G: "super/subscript percent offset + documented
/// scale"): this run's own glyphs (and its own underline/strike rects,
/// below) paint against `glyph_baseline_y = baseline_y - (pct1000 /
/// 100_000) * ppem` — a fraction of *this run's own* resolved em, positive
/// pct1000 (superscript) subtracting to move up (smaller device y),
/// negative (subscript) adding to move down — **not** against the shared
/// `baseline_y` directly. Crucially, this function still *returns* the
/// unshifted `baseline_y`, not `glyph_baseline_y`: the shift is this run's
/// own private paint offset, never propagated as the next same-line run's
/// own `shared_baseline_y` — a superscripted footnote marker mid-sentence
/// must not drag every later run on that same line upward with it. No
/// font-size scale is applied for super/subscript — ECMA's `@baseline`
/// attribute itself carries no size-scale semantics, and no spec text in
/// this repo pins one (unlike real PowerPoint's own UI, which usually also
/// shrinks the font as a separate, additional convenience default);
/// documented as this function's own narrower, honest scope.
///
/// **Underline/strikethrough** (`GlyphRunPaint::underline`/`::strike`,
/// `a:rPr@u`/`@strike`): painted as plain rects. A FITTED run (one with the
/// authored face's table, [`GlyphRunPaint::glyph_zones`]) draws them as whole
/// pixel rows from that face's own numbers, rounded at the integer em and hung
/// on the floor of the baseline (`GlyphZones::underline_rows`,
/// [`decoration_stroke_rows`]) -- PowerPoint's own. Any other run is
/// positioned/sized from the
/// bundled font's own real `post`/`OS/2`-table metrics
/// (`crate::glyph::decoration_metrics`, read once per run at this run's
/// own `ppem` — `spec05.tex`'s own "thickness/position from post tables"
/// instruction) spanning exactly this run's own glyphs (`run_start_x` to
/// this run's own final pen position, not the whole line) at
/// `glyph_baseline_y` — so a super/subscripted run's decoration rides
/// along with its shifted glyphs, not the line's own unshifted baseline.
/// See [`paint_text_decoration`]'s own doc comment for the exact
/// single/double rect geometry.
///
/// Returns `(this run's own final pen position, the baseline_y actually
/// used)` so a caller can chain both into the next same-line run's own
/// `start_pen_x`/`shared_baseline_y`.
/// Paint one glyph's resolved run-level text shadow (`GlyphRunPaint::
/// shadow`, a run's own `a:rPr/a:effectLst/a:outerShdw` authored directly
/// or inherited through the placeholder/master text-style chain) as a
/// stack of [`SHADOW_RING_COUNT`] concentric copies of the SAME glyph
/// outline, offset by the shadow's own `(dx, dy)` -- [`paint_outer_
/// shadow`]'s own onion-skin gaussian-CDF-approximation *technique*
/// ([`SHADOW_RING_CUMULATIVE`], `sigma = blur_px / 2.5`), reused, but
/// adapted from that function's quad-corner miter inflation (only
/// well-defined for a convex quadrilateral) to [`RasterBackend::
/// fill_glyph_path`]'s own `bold_stroke_width_px` dilation instead: a
/// glyph outline is routinely concave and holed (the counter in
/// `"o"`/`"e"`/`"a"`), for which an inflated *silhouette* is not even
/// well-defined the way it is for a rectangle/ellipse, but stroking the
/// *unmodified* real outline with a growing width is -- [`GlyphRunPaint::
/// bold`]'s own faux-bold mechanism already relies on exactly this
/// "stroke to dilate" property one call up (thickening every stem,
/// correctly narrowing `"o"`'s own hole as the stroke widens, not just
/// smearing the whole glyph sideways); this reuses it per ring instead of
/// once.
///
/// Ring `k`'s own outward dilation is `2 * inflate_k` (`fill_glyph_path`'s
/// width is a full stroke width straddling the path, so growing the
/// outline by `inflate_k` on every side needs a `2 * inflate_k`-wide
/// stroke) at ring `k`'s own [`SHADOW_RING_CUMULATIVE`]-derived partial
/// alpha, painted outermost-first exactly like [`paint_outer_shadow`]'s
/// own loop, so nested source-over compositing accumulates the identical
/// cumulative-alpha chain. **`inflate` is clamped to `>= 0.0`** before
/// becoming a stroke width -- unlike a quad's own miter offset,
/// stroke-based dilation has no inward-erosion counterpart, so
/// [`paint_outer_shadow`]'s own inward/deflated half of the ring stack
/// (`k` past the `inflate == 0` midpoint) collapses here to repeated
/// unstroked fills of the shadow's own true silhouette; by source-over
/// compositing's own associativity for identical repeated paints, this
/// still reaches the chain's correct final cumulative alpha
/// (`peak * SHADOW_RING_CUMULATIVE[7]`, ~97.7% of peak) at every point
/// inside that silhouette -- the same small, harmless-when-covered
/// shortfall [`paint_outer_shadow`]'s own doc comment already accepts for
/// shapes (a real opaque shape/glyph is painted on top immediately after,
/// covering whatever this ring stack's own interior does not reach), and
/// the outward falloff band (where `inflate > 0`, the only part normally
/// left visible once the real glyph is painted at its own unshifted
/// position) is unaffected by the clamp -- it is exactly [`paint_outer_
/// shadow`]'s own math, just realized via stroke width instead of miter
/// offset.
///
/// Computed once per glyph via a single [`crate::glyph::glyph_path_at`]
/// call at the shadow's own shifted origin (`origin + (dx_px, dy_px)`),
/// then re-painted [`SHADOW_RING_COUNT`] times at growing stroke widths --
/// the outline itself never needs re-deriving per ring, only the paint
/// call's own color/width. `italic` is the identical flag the real glyph
/// paints with (an italic run's shadow shears the same way its own real
/// glyph does). **Disclosed, narrower than [`GlyphRunPaint::bold`]'s own
/// faux-bold stroke**: this never additionally combines with
/// `bold_stroke_width_px` -- a bold *and* shadowed faux-style run's shadow
/// is not quite as thick as its own real glyph, a minor, cosmetic gap, not
/// pursued here. `blur_emu <= 0` degrades to one hard-edged, unstroked
/// fill at the shadow's own peak alpha, [`paint_outer_shadow`]'s own
/// `blur_px <= 0.0` case mirrored exactly. `shadow.color.a == 0` (fully
/// transparent) paints nothing, same early-out as [`paint_outer_shadow`].
#[allow(
    clippy::too_many_arguments,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation
)]
fn paint_glyph_shadow(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    font_bytes: &[u8],
    glyph_id: u16,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
    italic: bool,
    fit: Option<&crate::glyph::VerticalFit>,
    italic_correction: Option<&crate::backend::ItalicCorrection>,
    outline: Option<crate::backend::GlyphWarp>,
    shadow: &ShadowPaint,
    scale_fx: i64,
    warp: Option<LineWarp<'_>>,
) {
    if shadow.color.a == 0 {
        return;
    }
    let dx = emu_to_px_subpixel(shadow.dx_emu, scale_fx);
    let dy = emu_to_px_subpixel(shadow.dy_emu, scale_fx);
    let blur_px = emu_to_px_subpixel(shadow.blur_emu, scale_fx);
    // `a:outerShdw@sy`/`@kx`: the shadow silhouette is scaled and sheared
    // about the alignment anchor before it is offset. Identity (the
    // overwhelmingly common case, and every corpus fixture but one) takes
    // the original path verbatim -- built directly at the offset origin,
    // exactly as before -- so no existing render moves by so much as a ULP.
    let skewed = shadow.algn_bottom
        && (shadow.sy_pct1000 != 100_000 || shadow.kx_60000ths != 0)
        && shadow.sy_pct1000 > 0;
    // An unwarped, unskewed shadow is built directly at its offset origin, as it always was. A warped one is built where its glyph is, warped with it, and offset AFTER the
    // warp: the offset is a distance on the slide, and a warp that stretches a line laid out at its authored size would stretch the offset with it.
    let offset_in_place = !skewed && warp.is_none();
    let Some(local_path) = crate::glyph::glyph_path_at_fitted(
        font_bytes,
        glyph_id,
        ppem,
        if offset_in_place {
            origin_x + dx
        } else {
            origin_x
        },
        if offset_in_place {
            origin_y + dy
        } else {
            origin_y
        },
        italic,
        1.0,
        fit,
        italic_correction,
        outline,
    ) else {
        return;
    };
    // The shadow rides its glyph THROUGH the warp rather than around it:
    // the envelope is where the TEXT sits, and a shadow is an effect on
    // the text that is actually there. Both paths go through the same
    // `warped`, so a warped run's shadow keeps sitting exactly `dist`
    // from the glyph it belongs to. Leaving it out does not merely
    // misplace the shadow by `dist`: an envelope moves a glyph by up to
    // the shape's own height, so an unwarped shadow tears away from its
    // glyph entirely and paints as a second, blurred copy of the line.
    //
    // Inert wherever nothing warps -- `warped` returns `None` and the
    // unwarped path is used unchanged -- which is every shape in the
    // corpus that authors no modeled `a:prstTxWarp`.
    //
    // Warp first, then skew, and that ORDER is reasoned rather than
    // measured: no corpus deck authors both an `a:prstTxWarp` and an
    // `a:outerShdw@sy`/`@kx` on one shape. The skew's anchor below is
    // still the UNWARPED line bottom, which is the first thing to
    // re-measure should a deck ever pair the two.
    let was_warped = warp.is_some();
    let local_path = warped(&local_path, warp).unwrap_or(local_path);
    let local_path = if skewed {
        // `algn="b*"` anchors on the *line's* own bottom, i.e. the baseline
        // plus this face's descent -- not the text box's. Measured, not
        // assumed: see this function's own doc comment.
        let descent_px = crate::glyph::vertical_metrics(font_bytes, ppem).map_or(0.0, |(_, d)| d);
        shadow_skew_path(
            &local_path,
            origin_y + descent_px,
            (shadow.sy_pct1000 as f32) / 100_000.0,
            ((shadow.kx_60000ths as f64) / 60_000.0).to_radians().tan() as f32,
            dx,
            dy,
        )
    } else if was_warped {
        // a plain move by the shadow's own offset
        shadow_skew_path(&local_path, 0.0, 1.0, 0.0, dx, dy)
    } else {
        local_path
    };
    let Some(device_path) = crate::backend::transform_glyph_path_into_quad(quad, &local_path)
    else {
        return;
    };
    if blur_px <= 0.0 {
        backend.fill_glyph_path(&device_path, shadow.color, None);
        return;
    }
    // A real separable gaussian, not the concentric-ring approximation
    // this used to share with `paint_outer_shadow`. The ring stack cannot
    // express the inner half of a blur -- it has no way to ERODE an
    // outline, so its four inward rings all paint the full silhouette at
    // the core alpha, flattening the band that should ramp from about
    // half opacity at the edge up to the core. For a shape shadow that
    // band is hidden underneath the shape; for a GLYPH shadow, offset by
    // `dist`, that band is exactly the sliver the glyph does not cover,
    // so it is the entire visible shadow.
    //
    // Measured on `Test_Examples/pptx/poi_45541_Footer.pptx` slide 1
    // (`blurRad="38100" dist="38100" dir="2700000"`, opaque black) against
    // PowerPoint's own export: PowerPoint's shadow averages alpha 0.389
    // with 937 pixels above 0.95, the ring model averaged 0.484 with
    // 7768 -- a soft halo rendered as a hard black offset copy of the
    // text. See `crate::backend::fill_glyph_path_blurred`.
    //
    // The radius-to-sigma conversion is the same one a shape's shadow uses
    // ([`shadow_sigma_px`]: a third of the blur radius).
    let sigma = shadow_sigma_px(blur_px);
    backend.fill_glyph_path_blurred_shadow(&device_path, shadow.color, sigma);
}

/// Map one [`SymbolBulletOutline`]'s em-normalized contours onto device
/// pixels: `ppem` is the run's own em size in px, and `(origin_x,
/// origin_y)` its pen position on the baseline -- exactly the frame
/// [`crate::glyph::glyph_path_at`] hands a real font glyph back in, which
/// is what lets [`paint_glyph_run`] use the two interchangeably at one
/// call site.
///
/// `y` flips here and nowhere else: a glyph frame runs **up** from the
/// baseline, device space runs down.
///
/// Straight segments only, matching [`SymbolBulletOutline`]'s own
/// point-list shape; each contour is closed explicitly with
/// [`GlyphPathCommand::Close`] so the nonzero winding that carves a mark's
/// counter out of its silhouette is well-defined.
#[allow(clippy::cast_precision_loss)]
fn symbol_bullet_path_at(
    outline: &SymbolBulletOutline,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
) -> GlyphPath {
    let per_unit = ppem / SYMBOL_BULLET_UNITS_PER_EM as f32;
    let mut commands = Vec::new();
    for contour in outline.contours {
        let mut points = contour.iter().map(|&(u, v)| {
            (
                origin_x + (u as f32) * per_unit,
                origin_y - (v as f32) * per_unit,
            )
        });
        let Some((first_x, first_y)) = points.next() else {
            continue;
        };
        commands.push(GlyphPathCommand::MoveTo(first_x, first_y));
        for (x, y) in points {
            commands.push(GlyphPathCommand::LineTo(x, y));
        }
        commands.push(GlyphPathCommand::Close);
    }
    GlyphPath { commands }
}

/// One glyph outline, already in the shape's own local pen-space frame,
/// put through this run's `a:prstTxWarp` band if it has one — and handed
/// straight back, unchanged and uncopied in spirit, if it does not.
///
/// Exists so [`paint_glyph_run`]'s two outline branches (a real font
/// glyph, and a synthesized symbol-bullet mark) cannot drift apart on
/// whether they warp: an unwarped run must keep painting byte-identically
/// to how it did before warps existed, and that is only checkable if
/// there is exactly one place the decision is made.
/// `None` — not a copy of `path` — when there is no warp, so an ordinary
/// run pays nothing: every glyph of every slide flows through here, and
/// cloning each outline just to hand back an identical one would be a
/// real per-glyph allocation on the hot path. The caller keeps using its
/// own borrowed `path` in that case.
fn warped(
    path: &crate::backend::GlyphPath,
    warp: Option<LineWarp<'_>>,
) -> Option<crate::backend::GlyphPath> {
    let warp = warp?;
    Some(crate::backend::warp_glyph_path(
        path,
        warp.guides,
        warp.line,
    ))
}

/// One line's WordArt warp as [`paint_glyph_run`] hands it to [`warped`]: the guides of its band in this shape's frame, and the line's own box (what the frame's width and the
/// band's height stand for in the line's coordinates).
#[derive(Clone, Copy)]
struct LineWarp<'a> {
    guides: &'a crate::backend::WarpGuides,
    line: crate::backend::WarpLineBox,
}

/// A warped line's INK, in px from the line's own origin (`x`) and baseline (`y`): from the first letter's left edge to the last one's right edge, a space at either end
/// counting for its whole advance, and from the highest ink of any of its letters to the lowest. The line's every run goes into it ([`warp_line_inks`]).
#[derive(Debug, Clone, Copy, PartialEq)]
struct LineInk {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
}

/// What the runs of one line share, worked out when the line starts and handed from run to run. A gradient fill ([`crate::backend::TextGradientPaint`]) runs over the whole
/// line: `gradient_box_emu` is the tallest line box among the line's gradient runs (ascent, descent), `tail_advance_emu` the advance the runs after the line's first add to it,
/// and `pen` the line's pen origin and whole advance in px, set by the run that starts the line. A WordArt warp stretches the whole line's ink: `warp_ink` is that ink
/// ([`LineInk`]) and `warp_widest` the ink width of the shape's widest line, which is what the frame's width stands for on every line of the shape.
#[derive(Debug, Clone, Copy, Default)]
struct LineShared {
    tail_advance_emu: i64,
    gradient_box_emu: (i64, i64),
    pen: Option<(f32, f32)>,
    warp_ink: Option<LineInk>,
    warp_widest: f32,
    /// The shape's EXACT rectangle (left, top, width, height) in px from its whole-pixel quad's corner, for an upright shape: what a warp maps into
    /// ([`crate::backend::WarpLineBox::frame_origin`]). `None` for a turned shape, which keeps the quad it is drawn on.
    warp_frame: Option<(f32, f32, f32, f32)>,
}

/// What a run's glyphs are outlined with, worked out once per run: the face (the run's own when it has one, else the scene's), whether the faux transforms apply, and
/// PowerPoint's own synthetic-bold smear. One function for [`paint_glyph_run`] and [`warp_line_inks`], so the ink a warped line is measured by is the ink it is painted with.
struct RunFace<'a> {
    bytes: &'a [u8],
    /// The run names a face of its own ([`GlyphRunPaint::font_bytes`]).
    own: bool,
    faux_italic: bool,
    smear_px: Option<f32>,
}

fn run_face<'a>(run: &'a GlyphRunPaint, font_bytes: &'a [u8], ppem: f32) -> RunFace<'a> {
    let own = run.font_bytes.is_some();
    // A face with ONE weight (`GlyphZones::synthetic_bold`) is bolded by PowerPoint itself: the regular's glyph and a copy of it a smear to its
    // right, in one fill. The bold stroke is the fallback for a run with no font of its own; this is for a real one. A chart's text is not
    // hinted whatever its size and has a law of its own (`GlyphRunPaint::unhinted_synthetic_bold`).
    let smear_px = if !(run.bold && own) {
        None
    } else if run.glyph_zones.is_some_and(|zones| zones.synthetic_bold) {
        Some(synthetic_bold_smear(ppem))
    } else {
        run.unhinted_synthetic_bold
            .then(|| chart_synthetic_bold_smear(ppem))
    };
    RunFace {
        bytes: run.font_bytes.unwrap_or(font_bytes),
        own,
        faux_italic: !own && run.italic,
        smear_px,
    }
}

/// One glyph of a run as the outline that is filled: the fitted outline at `(x, y)`, with PowerPoint's synthetic-bold copy beside it when the run has one.
#[allow(clippy::too_many_arguments)]
fn run_glyph_path(
    run: &GlyphRunPaint,
    face: &RunFace<'_>,
    glyph_id: u16,
    ppem: f32,
    x: f32,
    y: f32,
    glyph_x_scale: f32,
    glyph_fit: Option<&crate::glyph::VerticalFit>,
) -> Option<crate::backend::GlyphPath> {
    let glyph_outline = run.outline_fit.and_then(|table| table.get(glyph_id));
    let mut path = crate::glyph::glyph_path_at_fitted(
        face.bytes,
        glyph_id,
        ppem,
        x,
        y,
        face.faux_italic,
        glyph_x_scale,
        glyph_fit,
        run.italic_correction.as_ref(),
        glyph_outline,
    )?;
    if let Some(smear) = face.smear_px {
        // Two copies of one outline wound the same way: the winding fill is their union.
        let copy = shifted_right(&path, smear);
        path.commands.extend(copy.commands);
    }
    Some(path)
}

/// A run that is warped walks its pen on PowerPoint's whole-pixel grid, like an upright one: the line is laid out as ordinary text at its authored size and THEN stretched,
/// so four I's at 14 pt sit 5, 5 and 6 layout pixels apart and stay that uneven in the frame ([`crate::backend::WarpLineBox`]). Its outlines are never hinted.
fn warped_run_snaps(run: &GlyphRunPaint, own_face: bool, ppem: f32) -> bool {
    #[allow(clippy::cast_precision_loss)] // 8, far below 2^24
    let first = GlyphZones::FIRST_PPEM as f32;
    own_face && run.warp.is_some() && ppem >= first
}

/// The distance a line has advanced before a continuing run, `rel_px` from the line's origin, in [`MU_FINE_PER_MU`]ths of a master unit.
fn walked_fine_of(rel_px: f32, scale_fx: i64) -> i64 {
    #[allow(clippy::cast_possible_truncation)] // a 1/256 px count, far below 2^63
    let walked_sub = (rel_px * SUBPX_UNITS_PER_PX as f32).round() as i64;
    round_emu(
        i128::from(walked_sub)
            * i128::from(MASTER_UNITS_PER_PX)
            * i128::from(MU_FINE_PER_MU)
            * i128::from(SCALE_FX_ONE),
        i128::from(SUBPX_UNITS_PER_PX) * i128::from(scale_fx),
    )
}

/// The ink of every warped line of one shape, by [`GlyphRunPaint::line_index`] ([`LineInk`]).
///
/// Walks each line exactly as [`paint_glyph_run`] paints it -- the same pen (whole pixels from the line's origin for a run with a face of its own, the exact advance
/// otherwise; a continuing run starting where the one before it ended), the same outline ([`run_glyph_path`]) -- and takes each glyph's true ink
/// ([`crate::backend::glyph_path_horizontal_ink`], [`crate::backend::glyph_path_vertical_ink`]). A glyph with no ink (a space) counts across for its advance and not at all
/// down. A line with no ink at all gets no entry, and is painted unwarped.
fn warp_line_inks(
    shape_runs: &[&GlyphRunPaint],
    font_bytes: &[u8],
    scale_fx: i64,
) -> Vec<(u32, LineInk)> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < shape_runs.len() {
        let line_index = shape_runs[k].line_index;
        let n = shape_runs[k..]
            .iter()
            .take_while(|run| run.line_index == line_index)
            .count();
        let line = &shape_runs[k..k + n];
        k += n;
        if line.iter().all(|run| run.warp.is_none()) {
            continue;
        }
        let mut x: Option<(f32, f32)> = None;
        let mut y: Option<(f32, f32)> = None;
        let mut rel_start = 0.0_f32;
        let mut continuing = false;
        for run in line.iter().copied() {
            let sz_emu = i64::from(run.sz_centipt) * 127;
            #[allow(clippy::cast_precision_loss)]
            let ppem = emu_to_px_scaled(sz_emu, scale_fx) as f32;
            if ppem <= 0.0 {
                continue;
            }
            let face = run_face(run, font_bytes, ppem);
            #[allow(clippy::cast_precision_loss)]
            let glyph_x_scale = run.width_scale_pct1000 as f32 / 100_000.0;
            #[allow(clippy::cast_precision_loss)]
            let baseline_shift_px = (run.baseline_shift_pct1000 as f32 / 100_000.0) * ppem;
            let snap = warped_run_snaps(run, face.own, ppem);
            let walked_fine = if snap && continuing {
                walked_fine_of(rel_start, scale_fx)
            } else {
                0
            };
            let mut pen_fine: i64 = 0;
            let mut pen_emu: i64 = 0;
            #[allow(clippy::cast_precision_loss)] // device columns, far below 2^24
            let pen_at = |pen_fine: i64, pen_emu: i64| -> f32 {
                if snap {
                    glyph_offset_px_fine(walked_fine + pen_fine, scale_fx) as f32
                } else {
                    rel_start + advance_subpx_to_px(pen_emu, scale_fx)
                }
            };
            for glyph in &run.glyphs {
                let pen = pen_at(pen_fine, pen_emu);
                pen_emu = pen_emu.saturating_add(glyph.x_advance);
                pen_fine += round_emu(
                    i128::from(glyph.x_advance) * 2 * i128::from(MU_FINE_PER_MU),
                    EMU_PER_MASTER_UNIT_X2,
                );
                if run.warp.is_none() || run.symbol_bullet.is_some() {
                    continue;
                }
                #[allow(clippy::cast_precision_loss)]
                let x_offset_px = emu_to_px_scaled(glyph.x_offset, scale_fx) as f32;
                #[allow(clippy::cast_precision_loss)]
                let y_offset_px = emu_to_px_scaled(glyph.y_offset, scale_fx) as f32;
                let path = u16::try_from(glyph.glyph_id).ok().and_then(|glyph_id| {
                    run_glyph_path(
                        run,
                        &face,
                        glyph_id,
                        ppem,
                        pen + x_offset_px,
                        -baseline_shift_px - y_offset_px,
                        glyph_x_scale,
                        None,
                    )
                });
                let across = path
                    .as_ref()
                    .and_then(crate::backend::glyph_path_horizontal_ink)
                    .unwrap_or((pen, pen_at(pen_fine, pen_emu)));
                x = Some(x.map_or(across, |(l, r)| (l.min(across.0), r.max(across.1))));
                if let Some(down) = path
                    .as_ref()
                    .and_then(crate::backend::glyph_path_vertical_ink)
                {
                    y = Some(y.map_or(down, |(t, b)| (t.min(down.0), b.max(down.1))));
                }
            }
            rel_start += advance_subpx_to_px(pen_emu, scale_fx);
            continuing = true;
        }
        if let (Some((x0, x1)), Some((y0, y1))) = (x, y) {
            if x1 > x0 && y1 > y0 {
                out.push((line_index, LineInk { x0, x1, y0, y1 }));
            }
        }
    }
    out
}

/// Fill one already-device-space glyph outline: with this run's own
/// `a:rPr/a:blipFill` picture when it has one, else with its flat
/// resolved colour.
///
/// Same "one place the decision is made" reason as [`warped`] — both of
/// [`paint_glyph_run`]'s outline branches route through here, so a
/// picture-filled run cannot end up painting its bullet mark in a flat
/// colour (or vice versa) through one branch having been missed.
fn paint_one_glyph_outline(
    backend: &mut TinySkiaBackend,
    device_path: &crate::backend::GlyphPath,
    quad: &QuadPath,
    text_image: Option<&ImagePaint>,
    gradient: Option<(&LinearGradient, &QuadPath)>,
    color: Rgba8,
    bold_stroke_width_px: Option<f32>,
) {
    match (text_image, gradient) {
        (Some(image), _) => {
            backend.fill_glyph_path_image(device_path, quad, image, bold_stroke_width_px);
        }
        (None, Some((gradient, gradient_box))) => {
            backend.fill_glyph_path_gradient(
                device_path,
                gradient_box,
                gradient,
                bold_stroke_width_px,
            );
        }
        (None, None) => backend.fill_glyph_path(device_path, color, bold_stroke_width_px),
    }
}

/// PowerPoint's layout unit: 1/576 inch, a sixth of a pixel at 96 DPI (a point is eight).
const MASTER_UNITS_PER_PX: i64 = 6;

/// A shape's EXACT top relative to the whole-pixel top its quad is drawn at, in 1/256 px --
/// `-81` for a shape at 193.6822 px whose quad sits at 194 (`-0.316`).
fn shape_top_frac_sub(quad_px: &[(i64, i64); 4], quad_subpx: &[(i64, i64); 4]) -> i64 {
    quad_subpx[0].1 - quad_px[0].1 * SUBPX_UNITS_PER_PX
}

/// A shape's EXACT left relative to the whole-pixel left its quad is drawn at, in 1/256 px -- the horizontal
/// twin of [`shape_top_frac_sub`].
fn shape_left_frac_sub(quad_px: &[(i64, i64); 4], quad_subpx: &[(i64, i64); 4]) -> i64 {
    quad_subpx[0].0 - quad_px[0].0 * SUBPX_UNITS_PER_PX
}

/// Where PowerPoint's grid-fitted text puts a line's baseline, in the shape's own local frame,
/// from the baseline this engine computes (`exact`, device px below the whole-pixel top of the
/// shape's quad), where the text block starts (`text_top_sub`, 1/256 px below the shape's top)
/// and the shape's exact top (`top_frac_sub`, see [`shape_top_frac_sub`]):
/// `round(shape top + round(text top to whole master units)) + round(exact - text top)`.
///
/// **Measured against PowerPoint itself, not fitted to this engine's output.**
/// `tools/ppt-calibration` generates decks whose text boxes sit at 24 sub-pixel phases of the top
/// inset and exports them through PowerPoint's own COM exporter. For Arial, Times New Roman and
/// bold Calibri (14 sizes each) and Courier New (8) the first baseline's row of a top-anchored
/// box is `round(Y0) + round(a)`, with `Y0` the shape's top plus its inset and `a` the first
/// line's ascent: a pure threshold at `x.5` of `Y0`, found to within 0.02 px. Later lines of a
/// 100%-spaced box follow `round(Y0) + round(a + n * pitch)` (84.7% of 288 lines; rounding the
/// baseline alone gets 72.9%). The block's top and the rest of the way down to the baseline are
/// rounded separately, which is why this takes the block's top apart from the baseline.
///
/// **Anchored text follows the same rule with the block's own top.** Centre- and
/// bottom-anchored boxes of 1 and 3 lines at `a:lnSpc` 80/90/100/120% in three typefaces
/// (`gen_anchored_spacing_decks.py`, 6 912 measured lines) fit
/// `round(block top) + round(alpha + k * H)` on 94.2% of lines (98% at 14 and 18pt, 87% at
/// 24pt, every miss one row low), the block top being the shape's EXACT top plus inset plus the
/// free space above the block. The rule needs `text_top` to be that block top for them -- and it
/// needs the shape's exact top for every shape: with the usual 4.8 px inset it moves the row of
/// the roughly one text box in six whose top sits more than a third of a pixel above its
/// whole-pixel quad.
///
/// **The grid.** The text top (an inset of 4.8 px is 28.8 master units) is a whole number of
/// master units before PowerPoint adds it to the shape's top and rounds the sum to a pixel; the
/// shape's top is not. Seven conventions for the pair were scored over all 3 383 points against
/// the continuous sum (-16.20): quantising only the text top **-16.85**, quantising both -12.73
/// (round) or -10.83 / -8.09 (ceil / floor), rounding the top alone -16.24. The slides that
/// decide it sit on an exact half: `poi_aptia` slide 4's body, top 193.68 px (1162.09 units) +
/// 29 = 198.52 px, has the export's baseline on row 199 (up); `poi_60810` slides 15 and 17,
/// 88.63 px (531.80 units) + 29 = 93.47 px, on 93 (down) -- a sum of two quantised terms is
/// exactly 93.5 in both and cannot tell them apart. Truncating the top and rounding the text
/// top is the same rule (the threshold is the same whole unit).
///
/// **Why it replaced a bias.** This snap began as an empirical one: the whole pixel at or below
/// `exact + 43/256`, a sixth of a pixel. That was the best one-number rule over a 664-slide
/// subset, and what it was absorbing was this engine's Calibri ascent, 0.016 em too high:
/// `xenon_core::fonts::typeface_win_ascent_descent_ratios_pct1000`'s Calibri row is the other
/// half of that change, and neither half paid alone.
///
/// Whole device pixels at the run's own render scale, so a render at scale 2 snaps to the 2x grid
/// exactly as a 2x export would. Rounding is half-up. The sum is done in integers, in
/// 1/1536 px (a master unit is 256 of them, a sub-pixel 6), so an exact half cannot flip on float
/// noise.
fn snap_hinted_baseline(exact: f32, text_top_sub: i64, top_frac_sub: i64) -> f32 {
    // The text top on the master-unit grid (whole units, half-up), in 1/1536 px.
    let text_top_mu = (text_top_sub * MASTER_UNITS_PER_PX + SUBPX_UNITS_PER_PX / 2)
        .div_euclid(SUBPX_UNITS_PER_PX);
    let sum = text_top_mu * SUBPX_UNITS_PER_PX + top_frac_sub * MASTER_UNITS_PER_PX;
    let per_px = SUBPX_UNITS_PER_PX * MASTER_UNITS_PER_PX;
    let top_row = (sum + per_px / 2).div_euclid(per_px);
    #[allow(clippy::cast_precision_loss)] // device rows, far below 2^24
    let top_row = top_row as f32;
    #[allow(clippy::cast_precision_loss)] // a 1/256 px count, far below 2^24
    let text_top = text_top_sub as f32 / SUBPX_UNITS_PER_PX as f32;
    top_row + ((exact - text_top) + 0.5).floor()
}

/// The baseline of a line PowerPoint does NOT hint -- an em of at least
/// [`GlyphZones::HINTED_BELOW_PPEM`] pixels -- in pixels below the quad's whole-pixel top, on the
/// quarter-pixel lattice its export draws on.
///
/// From that size up PowerPoint draws the real face's unhinted outlines and the baseline is no
/// longer a pixel row. The export shows two things, measured on the 26 pt Times New Roman "HEIL"
/// boxes of the hint-threshold deck (`gen_hint_threshold_decks.py`; Arial and Times at 24-44 pt
/// and the anchored decks agree):
///
/// **The position.** The true baseline is the shape's EXACT top plus the text top (inset, and
/// the free space above an anchored block) plus the rows below the text top, rounded like the
/// hinted line's -- `round(exact - text_top)`. Nothing is put on the master-unit grid or on a row;
/// the sum of the two exact terms is what matters (8 of 8 boxes of that deck, and about nine
/// lines in ten of the anchored decks).
///
/// **The lattice.** The export's coverage comes in quarter-pixel steps vertically (and eighths
/// across), and every edge of a flat stem sits out at the quarter beyond the true one: the
/// bottom edge is the true baseline taken UP to a quarter (a stem bottom 0.03 to 0.24 px past
/// it), the top edge the true height taken to the quarter ABOVE it (8 of 8 boxes). This function
/// returns the bottom edge; the glyphs are then drawn with their natural heights above it, so
/// the top edge is a quarter lower than the export's about as often as not -- the one part of
/// the lattice not reproduced.
///
/// Whole device pixels at the run's own render scale, like [`snap_hinted_baseline`]; the sum is
/// done in 1/256 px so an exact quarter cannot flip on float noise.
fn unhinted_baseline(exact: f32, text_top_sub: i64, top_frac_sub: i64) -> f32 {
    #[allow(clippy::cast_precision_loss)] // a 1/256 px count, far below 2^24
    let text_top = text_top_sub as f32 / SUBPX_UNITS_PER_PX as f32;
    #[allow(clippy::cast_possible_truncation)] // a row count, far below 2^31
    let rows = ((exact - text_top) + 0.5).floor() as i64;
    let sum = top_frac_sub + text_top_sub + rows * SUBPX_UNITS_PER_PX;
    let quarter = SUBPX_UNITS_PER_PX / 4;
    let up = (sum + quarter - 1).div_euclid(quarter) * quarter;
    #[allow(clippy::cast_precision_loss)] // a 1/256 px count, far below 2^24
    let baseline = up as f32 / SUBPX_UNITS_PER_PX as f32;
    baseline
}

/// A master unit in EMU, doubled (1/576 inch = 1587.5 EMU): the divisor that turns a glyph's advance in EMU
/// back into whole master units through `round_emu(advance * 2, EMU_PER_MASTER_UNIT_X2)`.
const EMU_PER_MASTER_UNIT_X2: i128 = 3175;

/// How many parts a master unit is cut into where a glyph's position is accumulated: PowerPoint adds a pair kern to the
/// rounded advance at full precision, so a line's cumulative position is a whole number of master units plus a fraction,
/// and the fraction decides which side of a pixel boundary a glyph lands on.
const MU_FINE_PER_MU: i64 = 16;

/// Where a line of text STARTS horizontally, in device px right of the shape's whole-pixel quad left, from the
/// line's own start inside the shape (`line_start_sub`, 1/256 px: the inset, the indent and any alignment shift)
/// and the shape's exact left (`left_frac_sub`, 1/256 px from the quad's whole-pixel left).
///
/// Read from PowerPoint's own export of `gen_xphase_decks.py` (eight "HEIL" boxes whose left edge steps through
/// a pixel in eighths, Arial and Calibri, 10-44 pt), where the engine took `round(shape left) + round(line
/// start)` and was a pixel out in about one box in six and half a pixel on average:
///
/// * **Hinted (an em under [`GlyphZones::HINTED_BELOW_PPEM`])** the first glyph sits on a WHOLE pixel,
///   `round_half_up(exact left + line start on the master-unit grid)` -- the line start (an inset of 4.8 px is
///   28.8 units, 29) is a whole number of units before it meets the shape's exact left, as the baseline's text
///   top is (`snap_hinted_baseline`). At 12 pt the eight boxes land on 36, 267, 499, 730, 37, 268, 499, 730.
/// * **Unhinted** it sits at the NEAREST EIGHTH of a pixel of the exact position: the export's coverage across
///   comes in eighths, and a stem's left edge steps by 1/8 px as the box does.
///
/// Whole pixels at the run's own render scale, summed in integers.
fn text_origin_x(line_start_sub: i64, left_frac_sub: i64, hinted: bool) -> f32 {
    if hinted {
        let units = (line_start_sub * MASTER_UNITS_PER_PX + SUBPX_UNITS_PER_PX / 2)
            .div_euclid(SUBPX_UNITS_PER_PX);
        let sum = units * SUBPX_UNITS_PER_PX + left_frac_sub * MASTER_UNITS_PER_PX;
        let per_px = SUBPX_UNITS_PER_PX * MASTER_UNITS_PER_PX;
        #[allow(clippy::cast_precision_loss)] // device columns, far below 2^24
        let whole = (sum + per_px / 2).div_euclid(per_px) as f32;
        whole
    } else {
        let eighth = SUBPX_UNITS_PER_PX / 8;
        let sum = left_frac_sub + line_start_sub;
        let nearest = (sum + eighth / 2).div_euclid(eighth) * eighth;
        #[allow(clippy::cast_precision_loss)] // a 1/256 px count, far below 2^24
        let px = nearest as f32 / SUBPX_UNITS_PER_PX as f32;
        px
    }
}

/// How many WHOLE device pixels from its line's origin a glyph's own origin sits, given the master units the
/// line has advanced before it (`cum_mu`): `round_half_up(cum_mu / 6)` at scale one.
///
/// Read from ten-stem runs ("llllllllll") in PowerPoint's export: Arial 18 pt (24 px to the em, an advance of 32
/// units) has its stems 5, 6, 5, 5, 6, 5, 5, 6, 5 px apart, 24 pt (43 units) 7, 7, 8, 7, 7, 7, 7, 7, 8, 32 pt
/// (57 units) 10, 9, 10, 9, 10, 9, 10, 9, 10 -- every spacing a whole number, in the hinted regime and the
/// unhinted one, and each the cumulative advance rounded, never each advance rounded and summed (that would be
/// 5 or 6 every time). The line's own origin is whole (hinted) or an eighth (unhinted) and the glyphs follow it
/// in whole pixels.
#[cfg(test)]
fn glyph_offset_px(cum_mu: i64, scale_fx: i64) -> i64 {
    glyph_offset_px_fine(cum_mu * MU_FINE_PER_MU, scale_fx)
}

/// [`glyph_offset_px`] for a cumulative advance counted in [`MU_FINE_PER_MU`]ths of a master unit: the same
/// round-half-up of a sixth of the master units, on the line's exact cumulative position (its rounded advances and its
/// full-precision pair kerns).
fn glyph_offset_px_fine(cum_fine: i64, scale_fx: i64) -> i64 {
    let per_px = 6 * i128::from(MU_FINE_PER_MU);
    let num = i128::from(cum_fine) * i128::from(scale_fx) + (per_px / 2) * i128::from(SCALE_FX_ONE);
    let den = per_px * i128::from(SCALE_FX_ONE);
    i64::try_from(num.div_euclid(den)).unwrap_or(i64::MAX)
}

/// Where PowerPoint puts a shape rotated by anything but a multiple of 90 degrees, from the exact (1/256 px) quad of its geometry: the same corners
/// moved `(+3/32, +5/32)` px, or `None` for a shape whose edges are axis-aligned (those snap to whole pixels, which the whole-pixel quad already
/// does).
///
/// **Measured against PowerPoint's own export, not fitted to the corpus.** `tools/ppt-calibration/gen_shape_aa_decks.py` puts 64 shapes of one kind
/// on every eighth-pixel phase of a pixel in x and in y, and `gen_rot_offset_decks.py` rotates squares, ellipses, triangles and diamonds 5 to 85
/// degrees about whole-pixel centres, in two sizes. In the export a rectangle at 0 or 90 degrees lands on whole pixels (the phase pattern is the
/// rounding of its left/top, `0, -1/8, -1/4, -3/8, -1/2, +3/8, +1/4, +1/8`), and a shape at ANY other angle sits at a constant offset from its exact
/// geometry whatever its phase (a spread of 0.001 px over the 64 phases): `(+0.093, +0.156)` px for the coverage-weighted centroid, at every one of the
/// 17 angles for rect, ellipse, triangle and diamond alike (+-0.01; a 45 degree square alone reads `(+0.063, +0.126)`). That is `(3/32, 5/32)`.
/// The corpus says the same: over 92 flat-coloured shapes of the shape-gallery slides PowerPoint's centroid is `+0.11 px` lower than this engine's,
/// with a spread of 0.04, where LibreOffice is exact like this engine was.
///
/// Before this the four corners were rounded to whole pixels one by one, which jittered a rotated shape by 0.1 px (a spread of 0.098 over the phases)
/// and left it 0.16 px above PowerPoint's.
fn slanted_shape_quad(exact: &QuadPath) -> Option<QuadPath> {
    const EPS: f32 = 1e-3;
    let [(x0, y0), (x1, y1), _, _] = exact.corners;
    if (x1 - x0).abs() < EPS || (y1 - y0).abs() < EPS {
        return None;
    }
    Some(QuadPath {
        corners: exact
            .corners
            .map(|(x, y)| (x + SLANT_OFFSET_X, y + SLANT_OFFSET_Y)),
    })
}

/// How tall a band of rows shares one step of the vertical offset [`odd_height_row_offset`] describes, in device pixels.
const ODD_HEIGHT_BAND_PX: f32 = 340.0;

/// How far PowerPoint draws a shape rotated off the pixel grid from its exact geometry ([`slanted_shape_quad`]), in device pixels: `3/32` across, `5/32` down.
const SLANT_OFFSET_X: f32 = 0.093_75;
const SLANT_OFFSET_Y: f32 = 0.156_25;

/// The extra offset, in device pixels, PowerPoint's export puts on a shape's edge at device row `y` when the slide's height is not a whole number of
/// pixels and the export rounds it UP: a quarter pixel for rows 0 to 339, a half for 340 to 679, three quarters from 680, i.e.
/// `0.25 * (1 + floor(y / 340))`, added to the row the edge snaps to. x is untouched.
///
/// **Measured on PowerPoint's own exports, not fitted to the corpus.** `lo_oox_tdf144742_funnel` is 8,640,763 x 5,759,450 EMU (907.17 x 604.67 px) and
/// PowerPoint exports it at 907 x 605: its funnel's top edge, which snaps to row 113, has row 113 covered 0.75 (the engine's: fully) and its bottom edge,
/// snapped to 491, half of row 491 (the engine's: none). `tools/ppt-calibration/gen_odd_scan_decks.py` then scans rectangles down slides of two such sizes,
/// 8,640,763 x 5,759,450 and 10,080,625 x 7,559,675 (1058 x 794 for 793.67 px): every rect's top and bottom edge, whole pixels in the file, lands on a
/// staircase with its steps at the same rows in both sizes (the bottom edge: 0.25 up to row 333, 0.50 from 343 to 673, 0.75 from 683), the rect's height
/// growing by a step where an edge pair straddles a threshold, and x offsets of 0.000 across the whole width. A third size whose export rounds the height
/// DOWN (10,077,450 x 5,668,963, 595.17 px, exported at 595) shows no offset at all, as the 960 x 720 labs never did. The staircase steps by the same
/// amount at the same rows whatever the stretch (0.00055 and 0.00042 here), so it is a property of how the export is composed, not of the scale: the
/// rule is keyed on "the canvas is taller than the slide" and nothing finer.
///
/// **Text does not take it** (`gen_odd_text_decks.py`: 80 lines of 18 pt Arial down the 907 x 605 slide, every ink row the same as this engine's, which shows
/// none of the staircase), and **pictures are left where they were**: the same staircase on a picture's two edges moves `ececapstonespring2012` slide 14's
/// 696 x 376 screenshot closer to PowerPoint's (0.632 -> 0.176) and slide 17's 1046 x 560 one much further (1.03 -> 2.70), by a rule the two pictures' XML
/// does not explain (both plain stretched pictures), so no picture takes a step until that is found.
///
/// 32 of the corpus's 3,383 scored slides have such a size (`lo_oox_*` at 907 x 605, `ececapstonespring2012` at 1058 x 794).
fn odd_height_row_offset(y: f32) -> f32 {
    0.25 * (1.0 + (y.max(0.0) / ODD_HEIGHT_BAND_PX).floor())
}

/// Whether the canvas of `h` device pixels is taller than the slide's own `slide_h_emu`, at the scale the staircase was measured at (1.0): the export of a
/// slide whose height is not a whole number of pixels, rounded up. A tenth of a pixel of slack keeps a slide that is exact to the EMU out.
fn canvas_rounds_height_up(slide_h_emu: i64, h: u32, scale_fx: i64) -> bool {
    scale_fx == SCALE_FX_ONE
        && i64::from(h).saturating_mul(EMU_PER_PX_AT_SCALE_1)
            > slide_h_emu.saturating_add(EMU_PER_PX_AT_SCALE_1 / 10)
}

/// `quad` with every corner's row moved by [`odd_height_row_offset`] of that corner's own row, so the two edges of a shape take the steps of their own rows.
fn odd_height_quad(quad: &QuadPath) -> QuadPath {
    QuadPath {
        corners: quad.corners.map(|(x, y)| (x, y + odd_height_row_offset(y))),
    }
}

/// Whether a quad's corners (top-left, top-right, bottom-right, bottom-left)
/// describe an unrotated, unflipped rectangle -- the one orientation PowerPoint
/// hints text in.
fn quad_is_upright(corners: &[(f32, f32); 4]) -> bool {
    const EPS: f32 = 1e-3;
    (corners[0].1 - corners[1].1).abs() < EPS
        && (corners[3].1 - corners[2].1).abs() < EPS
        && (corners[0].0 - corners[3].0).abs() < EPS
        && (corners[1].0 - corners[2].0).abs() < EPS
        && corners[1].0 > corners[0].0
        && corners[3].1 > corners[0].1
}

/// The ramp of a text reflection, in the DEVICE rows of an upright quad whose top edge is at `quad_top`: PowerPoint (rule 55 of `docs/PROGRESS.md`) mirrors the line about its baseline
/// `axis_y` (local px) at a gap of `gap` px with a vertical scale `s`, and fades the copy from alpha 1 (`stA`) at `gap (1 - s/2)` below the baseline to 0 (`endA`) at `gap + s L`
/// below it -- `L` being the line's baseline below the top of its line box -- with `stPos`/`endPos` choosing the part of that span the alpha actually falls over and the alpha held
/// outside it. At `gap = 0` the span is the mirror image itself, `[0, s L]`.
fn reflection_ramp(
    reflection: &ReflectionPaint,
    axis_y: f32,
    quad_top: f32,
    scale_fx: i64,
) -> ReflectionRamp {
    #[allow(clippy::cast_precision_loss)]
    let pct = |v: i32| v as f32 / 100_000.0;
    let s = pct(reflection.scale_pct1000);
    let gap = emu_to_px_subpixel(reflection.gap_emu, scale_fx);
    let fade = emu_to_px_subpixel(reflection.fade_len_emu, scale_fx);
    let axis = quad_top + axis_y;
    ReflectionRamp {
        y_start: axis + gap * (1.0 - s / 2.0),
        y_end: axis + gap + s * fade,
        st_alpha: pct(reflection.st_alpha_pct1000),
        st_pos: pct(reflection.st_pos_pct1000),
        end_alpha: pct(reflection.end_alpha_pct1000),
        end_pos: pct(reflection.end_pos_pct1000),
    }
}

/// Paint one glyph's `a:reflection` text effect: the glyph's outline mirrored about the line's baseline `axis_y` (scaled by the reflection's `sy`, moved down by its gap), blurred by a
/// third of the blur radius and faded by [`reflection_ramp`], in the run's own colour. Painted BEFORE the glyph itself, after its shadow. Upright, unwarped text only (the caller's guard):
/// a rotated or warped run's reflection is not modelled.
#[allow(clippy::too_many_arguments)]
fn paint_glyph_reflection(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    font_bytes: &[u8],
    glyph_id: u16,
    ppem: f32,
    origin_x: f32,
    origin_y: f32,
    axis_y: f32,
    italic: bool,
    x_scale: f32,
    fit: Option<&crate::glyph::VerticalFit>,
    italic_correction: Option<&crate::backend::ItalicCorrection>,
    outline: Option<crate::backend::GlyphWarp>,
    color: Rgba8,
    reflection: &ReflectionPaint,
    scale_fx: i64,
) {
    #[allow(clippy::cast_precision_loss)]
    let s = reflection.scale_pct1000 as f32 / 100_000.0;
    if color.a == 0 || s <= 0.0 {
        return;
    }
    let Some(local_path) = crate::glyph::glyph_path_at_fitted(
        font_bytes,
        glyph_id,
        ppem,
        origin_x,
        origin_y,
        italic,
        x_scale,
        fit,
        italic_correction,
        outline,
    ) else {
        return;
    };
    let gap = emu_to_px_subpixel(reflection.gap_emu, scale_fx);
    let mirrored = shadow_skew_path(&local_path, axis_y, -s, 0.0, 0.0, gap);
    let Some(device_path) = crate::backend::transform_glyph_path_into_quad(quad, &mirrored) else {
        return;
    };
    let ramp = reflection_ramp(reflection, axis_y, quad.corners[0].1, scale_fx);
    let sigma = shadow_sigma_px(emu_to_px_subpixel(reflection.blur_emu, scale_fx));
    backend.fill_glyph_path_reflected(&device_path, color, sigma, &ramp);
}

#[allow(clippy::too_many_arguments)] // one more than the base 7: the decoder resolver a run's own `a:rPr/a:blipFill` needs, threaded from `paint_scene` exactly as every shape-level picture fill's already is
fn paint_glyph_run(
    backend: &mut TinySkiaBackend,
    quad_px: &[(i64, i64); 4],
    run: &GlyphRunPaint,
    font_bytes: &[u8],
    scale_fx: i64,
    start_pen_x: Option<f32>,
    shared_baseline_y: Option<f32>,
    metafile_faces: &dyn crate::wmf::WmfFaces,
    top_frac_sub: i64,
    left_frac_sub: i64,
    line_shared: &mut LineShared,
) -> (f32, f32) {
    // This run own horizontal glyph stretch (`GlyphRunPaint::
    // width_scale_pct1000`): `1.0` for every metric-identical
    // substitution, which is almost every run, and a measured ratio for
    // a face that is merely nearest. A non-positive value degrades to
    // `1.0` in the pen rather than collapsing the outline (REL-REQ-5).
    #[allow(clippy::cast_precision_loss)]
    let glyph_x_scale = run.width_scale_pct1000 as f32 / 100_000.0;
    // RN-REQ-16 extended to text (the exact gap `docs/PROGRESS.md`'s own
    // eighty-seventh/eighty-ninth run entries flagged: a shape's outline
    // already rotates correctly via `quad`'s true device-space corners,
    // but its own text used to paint at a raw axis-aligned `(pen_x,
    // baseline_y)` in device space regardless of the shape's own
    // rotation, landing far off the shape's own rotated position --
    // invisible for anything beyond a small angle). Every position/
    // outline computed below (`line_start_x`, `baseline_y`, each glyph's
    // own outline, each decoration rect) is now computed in the shape's
    // own **local, un-rotated pen-space frame** -- `(0, 0)` at the
    // shape's own un-rotated top-left corner, `+x`/`+y` along its own
    // un-rotated width/height axes, the exact frame this function always
    // computed pen/baseline positions in, just previously mislabeled as
    // already being device space by adding `quad_px[0]` directly instead
    // of going through an actual rotation-aware map -- and only mapped
    // into real device space at the very end, individually, per glyph
    // outline and per decoration rect, via [`crate::backend::
    // transform_glyph_path_into_quad`]/[`crate::backend::
    // quad_from_local_rect`] (RN-REQ-16's own "3 corners fully determine
    // a parallelogram map" technique, [`crate::backend::
    // glyph_frame_transform`]'s own doc comment). An axis-aligned quad
    // (no rotation anywhere in the shape's own ancestor chain) makes that
    // map degrade to the identity plus a `quad_px[0]` translation, so
    // this renders byte-identical to the old direct-device-coordinate
    // scheme in that (still by far the most common) case.
    let Some(corners) = quad_f32(quad_px) else {
        // Out-of-range quad, same defensive posture as every other
        // `quad`-consuming paint path in this module -- nothing painted;
        // the pen/baseline positions are meaningless here too, so just
        // hand back whatever the caller already had (or 0.0 if this was
        // the line's own first run) rather than fabricating one.
        return (start_pen_x.unwrap_or(0.0), shared_baseline_y.unwrap_or(0.0));
    };
    let quad = QuadPath { corners };
    // This line's own resolved `a:pPr@algn` horizontal start position
    // (`GlyphRunPaint::line_start_offset_emu`'s own doc comment) --
    // computed once, up front, so both this degenerate-`ppem` early
    // return and the normal paint path below use the identical value a
    // chained same-line run would otherwise recompute from scratch. A
    // **local** pen-space coordinate now, not a device one -- no
    // `quad_px[0]` addition here any more, see this function's own doc
    // comment above.
    #[allow(clippy::cast_precision_loss)]
    let line_start_x = emu_to_px_scaled(run.line_start_offset_emu, scale_fx) as f32;
    let sz_emu = i64::from(run.sz_centipt) * 127;
    #[allow(clippy::cast_precision_loss)]
    let ppem = emu_to_px_scaled(sz_emu, scale_fx) as f32;
    // **The em that STEPS baselines, at a 1/256-px quantum -- not the
    // whole-pixel `ppem` above.** `ppem` is an integral number of
    // device pixels ([`emu_to_px_scaled`]), which is what rasterizing
    // a glyph outline wants (one deterministic, crisp size per run,
    // see this function's own doc comment) but is the wrong unit for
    // the `(line_index + 1) * em` multiply below. `xenon_core`'s own
    // running-baseline pass solves that multiply backwards in *exact
    // EMU* (`line_top_offset_emu = base + gap + running -
    // (line_index + 1) * sz_emu`, `xenon_core::render`'s own "running-
    // baseline correction" comment), so its correction term and this
    // multiply only cancel when the painter evaluates both at
    // EMU-comparable precision. Evaluated at whole pixels each line
    // instead gains `round(em_px) - em_px`, multiplied by its own line
    // number -- the identical mechanism [`GlyphRunPaint::
    // baseline_from_line_index`]'s own doc comment records for
    // bullets, but paid by *every* multi-line text block, not only a
    // bullet's synthetic index. Measured on `Test_Examples/pptx/
    // poi_customGeo.pptx` slide 30 (14pt body text: a true 18.667px em
    // rounded to 19) against that slide's real PowerPoint COM export,
    // whose line *counts* this engine already matches exactly
    // (13/13, 13/13, 8/8 -- so wrapping is not the variable): the
    // table's body rows drift from +2px on the first to +6px on the
    // thirteenth, a measured pitch of 22.75px where PowerPoint's is
    // 22.417, i.e. exactly the one third of a pixel per line that
    // `19 - 18.667` predicts. Rendering that same slide at scale 1.5,
    // where 14pt lands on exactly 28px and nothing rounds, removes the
    // drift entirely -- the proof that rounding, not layout, is the
    // cause. [`emu_to_subpx_scaled`] makes its single rounding decision
    // in the same exact i128 arithmetic at the same one rounding site
    // (ARCH-REQ-18), and its quantum is a power of two, so the division
    // here is exact in binary32 and LR-INV-2's byte-identical
    // determinism is untouched; the residual baseline error is at most
    // `(line_index + 2) / 512` px.
    #[allow(clippy::cast_precision_loss)]
    let ppem_step =
        emu_to_subpx_scaled(sz_emu, scale_fx) as f32 / SUBPX_UNITS_PER_PX as f32;
    if ppem <= 0.0 {
        return (
            start_pen_x.unwrap_or(line_start_x),
            shared_baseline_y.unwrap_or(0.0),
        );
    }
    // Real weight file wins over the faux transforms -- see this
    // function's own "Faux bold/italic" doc section and
    // `GlyphRunPaint::font_bytes`'s own doc comment for why applying a
    // faux transform on top of an already-selected real matching weight
    // would double-strengthen the effect. `resolved_font_bytes` is what
    // actually reaches `glyph_path_at` below; `bold_stroke_width_px`/the
    // `italic` flag passed to `glyph_path_at` are only ever computed from
    // `run.bold`/`run.italic` in the `font_bytes.is_none()` fallback case.
    let face = run_face(run, font_bytes, ppem);
    let has_font_override = face.own;
    let resolved_font_bytes = face.bytes;
    let bold_stroke_width_px =
        (!has_font_override && run.bold).then_some(ppem * FAUX_BOLD_WIDTH_RATIO);
    let apply_faux_italic = face.faux_italic;
    // **PowerPoint's fitted text** (`GlyphRunPaint::glyph_zones`): the
    // substitute's glyph heights land on the heights the authored face reaches,
    // and the line's baseline lands where PowerPoint puts it. Below
    // `GlyphZones::HINTED_BELOW_PPEM` that is grid-fitted -- whole-pixel heights
    // on a baseline that is a pixel row; from there up PowerPoint draws the real
    // outlines unhinted, so the heights are the face's natural ones and the
    // baseline sits on a quarter pixel (`unhinted_baseline`).
    // Only an upright run -- a quad whose top edge runs along `x` and whose
    // left edge down `y` -- from a real face with no warp: a rotated or
    // warped run is drawn through a transform PowerPoint does not fit.
    let upright_real_run = has_font_override && run.warp.is_none() && quad_is_upright(&corners);
    #[allow(clippy::cast_precision_loss)] // 8, far below 2^24
    let fitted_run =
        run.glyph_zones.is_some() && upright_real_run && ppem >= GlyphZones::FIRST_PPEM as f32;
    let hinted_run = fitted_run && ppem < GlyphZones::HINTED_BELOW_PPEM;
    // The quarter-pixel baseline is PowerPoint's renderer at that size, not a property of a
    // typeface: it holds for a face whose heights were never measured too.
    let unhinted_run = upright_real_run && ppem >= GlyphZones::HINTED_BELOW_PPEM;
    let glyph_fit = run
        .glyph_zones
        .filter(|_| fitted_run)
        .and_then(|zones| crate::glyph::vertical_fit(resolved_font_bytes, ppem, zones));
    let baseline_y = shared_baseline_y.unwrap_or_else(|| {
        #[allow(clippy::cast_precision_loss)]
        let line_number = run.line_index.saturating_add(1) as f32;
        // The shape's own vertical text offset (top inset + vertical-anchor
        // centering, `GlyphRunPaint::line_top_offset_emu`) is folded into
        // each *fresh* baseline here; a continuing same-line run inherits it
        // via `shared_baseline_y` and so never re-adds it.
        // Converted at the same 1/256-px quantum as `ppem_step`, and
        // for the same reason: this value *is* `xenon_core`'s own
        // exact-EMU `- (line_index + 1) * sz_emu` correction term
        // (plus the shape's own inset/anchor/paragraph-gap stack), so
        // rounding it to a whole pixel here would re-introduce up to
        // half a pixel of the very error `ppem_step` exists to remove
        // -- as jitter per line rather than as accumulation, but still
        // a defeat of the cancellation.
        #[allow(clippy::cast_precision_loss)]
        let top_offset_px = emu_to_subpx_scaled(run.line_top_offset_emu, scale_fx) as f32
            / SUBPX_UNITS_PER_PX as f32;
        let exact = line_number * ppem_step + top_offset_px;
        if hinted_run {
            snap_hinted_baseline(
                exact,
                emu_to_subpx_scaled(run.text_top_emu, scale_fx),
                top_frac_sub,
            )
        } else if unhinted_run {
            unhinted_baseline(
                exact,
                emu_to_subpx_scaled(run.text_top_emu, scale_fx),
                top_frac_sub,
            )
        } else {
            exact
        }
    });
    // This run's own private vertical paint offset (superscript/subscript)
    // -- applied to glyphs/decorations below, never to the `baseline_y`
    // this function ultimately returns (see this function's own doc
    // comment's "Superscript/subscript" section for why).
    #[allow(clippy::cast_precision_loss)]
    let baseline_shift_px = (run.baseline_shift_pct1000 as f32 / 100_000.0) * ppem;
    let glyph_baseline_y = baseline_y - baseline_shift_px;
    // `line_start_offset_emu` (a:pPr@algn's resolved center/right shift,
    // xenon_core::render::apply_paragraph_alignment), folded into
    // `line_start_x` above, only ever applies when this run is starting a
    // *new* line (`start_pen_x.is_none()`) -- a continuing same-line run
    // already carries the shift forward via its own `start_pen_x`, so
    // re-applying it here would double-count it (see `GlyphRunPaint::
    // line_start_offset_emu`'s own doc comment).
    // The line's origin on PowerPoint's horizontal grid (`text_origin_x`): the shape's exact left and the line's
    // own start, not the whole-pixel quad and a whole-pixel start. A rotated or warped run keeps the old one.
    let line_origin_x = if upright_real_run {
        text_origin_x(
            emu_to_subpx_scaled(run.line_start_offset_emu, scale_fx),
            left_frac_sub,
            ppem < GlyphZones::HINTED_BELOW_PPEM,
        )
    } else {
        line_start_x
    };
    let run_start_x = start_pen_x.unwrap_or(line_origin_x);
    // `a:rPr/a:highlight` (`GlyphRunPaint::highlight`) sits BEHIND this
    // run's own glyphs, so it has to be painted before the loop that
    // draws them -- which means its own right edge cannot come from
    // `pen_x`, only final after that loop. Summing the same `x_advance`
    // values the loop is about to walk gives the identical width by
    // construction, not a second, independently-drifting estimate of it.
    // Rides `glyph_baseline_y` (the super/subscript-shifted baseline),
    // not `baseline_y`, for the same reason the underline/strike rects
    // below do: the box marks THESE glyphs, so it has to follow them off
    // the line's shared baseline.
    if let Some(highlight) = run.highlight {
        // Summed in EMU and converted ONCE, for the same reason the pen
        // itself is (`pen_advance_emu` below): converting each advance
        // to whole device px first and adding the results accumulates
        // one rounding error per glyph, so a long run's box would end
        // several px past its own last glyph.
        let advance_emu: i64 = run
            .glyphs
            .iter()
            .fold(0i64, |acc, g| acc.saturating_add(g.x_advance));
        let advance_px: f32 = advance_subpx_to_px(advance_emu, scale_fx);
        if let Some((ascent, descent)) = crate::glyph::vertical_metrics(resolved_font_bytes, ppem) {
            paint_run_highlight(
                backend,
                &quad,
                run_start_x,
                run_start_x + advance_px,
                glyph_baseline_y,
                ascent,
                descent,
                highlight,
            );
        }
    }
    // This run's own `a:rPr/a:blipFill`, decoded ONCE per run rather than
    // once per glyph -- every glyph of a run shares one picture, and the
    // shader the fill rides is anchored to the shape's own quad anyway
    // (`RasterBackend::fill_glyph_path_image`'s own doc comment), so there
    // is nothing per-glyph about it. A run whose bytes no decoder can read
    // falls through to `run.color` rather than painting nothing: the text
    // is real content and a flat colour is a far better answer for it than
    // a hole (the same posture `decode_paintable_image`'s own metafile
    // hatch takes for a shape fill).
    // `decode_real_image`, deliberately, rather than a private decoder
    // chain of this call site's own: a run fill and a shape fill then
    // resolve the same bytes through the same decoders in the same order,
    // and resolve `a:tile` through the same `resolve_tile_px` (which is
    // what puts the picture's own declared DPI, not an assumed 96, behind
    // the repeat period -- the fixture's blip declares 150 DPI, so its
    // 94px tile repeats every 60.2px, and reading it at 96 would paint the
    // pattern half again too large).
    let text_image = run
        .text_image
        .as_ref()
        .and_then(|fill| decode_real_image(&fill.bytes, fill.crop, scale_fx, metafile_faces, None))
        .map(|img| {
            let anchor = if quad_is_upright(&corners) {
                (left_frac_sub, top_frac_sub)
            } else {
                (0, 0)
            };
            whole_pixel_text_tile(img, anchor)
        });
    // The shape's own local frame, the space `a:prstTxWarp`'s envelope is
    // defined over: `(0, 0)` at the un-rotated top-left corner, extending
    // `frame_w` x `frame_h` device px (`glyph_frame_transform`'s frame,
    // which is exactly the space every position computed in this function
    // already lives in). Only read when this run actually carries a warp.
    let (frame_w, frame_h) = {
        let [(tlx, tly), (trx, try_), _, (blx, bly)] = corners;
        ((trx - tlx).hypot(try_ - tly), (blx - tlx).hypot(bly - tly))
    };
    // The run that starts a line records the line's pen origin and whole advance: a gradient fill is laid over the run's whole LINE (`TextGradientPaint`), and a WordArt
    // warp reads every run's points off the line's own origin.
    if line_shared.pen.is_none() {
        let own_emu = run
            .glyphs
            .iter()
            .fold(0i64, |acc, g| acc.saturating_add(g.x_advance));
        line_shared.pen = Some((
            run_start_x,
            advance_subpx_to_px(
                own_emu.saturating_add(line_shared.tail_advance_emu),
                scale_fx,
            ),
        ));
    }
    // This line's WordArt warp: the guides of its band in this shape's frame, and the line's own box -- its INK (`warp_line_inks`, measured across all of its runs before
    // any was painted), placed inside the shape's widest line by the paragraph's alignment (`crate::backend::WarpLineBox` has PowerPoint's measurements). A line with no
    // ink at all has no ink box and paints the ordinary straight baseline, which for a line that paints nothing is also invisible.
    let (warp_left, warp_top, warp_w, warp_h) = line_shared
        .warp_frame
        .unwrap_or((0.0, 0.0, frame_w, frame_h));
    let warp_guides = run
        .warp
        .map(|band| crate::backend::WarpGuides::new(band, warp_w, warp_h));
    let warp: Option<LineWarp<'_>> = match (run.warp, warp_guides.as_ref(), line_shared.warp_ink) {
        (Some(band), Some(guides), Some(ink)) => {
            let line_origin = line_shared.pen.map_or(run_start_x, |(origin, _)| origin);
            let own = ink.x1 - ink.x0;
            let widest = line_shared.warp_widest.max(own);
            let lead = match band.align {
                crate::backend::TextWarpAlign::Left => 0.0,
                crate::backend::TextWarpAlign::Centre => (widest - own) / 2.0,
                crate::backend::TextWarpAlign::Right => widest - own,
            };
            Some(LineWarp {
                guides,
                line: crate::backend::WarpLineBox {
                    left: line_origin + ink.x0 - lead,
                    width: widest,
                    top: baseline_y + ink.y0,
                    height: ink.y1 - ink.y0,
                    frame_origin: (warp_left, warp_top),
                },
            })
        }
        _ => None,
    };
    // A gradient fill is laid over the run's whole LINE, so every glyph of every run of the line is filled through the same gradient: the line's pen extent across and its
    // line box down, or the whole frame for a line a warp bends (`TextGradientPaint`).
    let gradient_fill: Option<(&LinearGradient, QuadPath)> =
        run.text_gradient.as_ref().and_then(|fill| {
            let rect = if warp.is_some() {
                RectPath {
                    x: 0.0,
                    y: 0.0,
                    w: frame_w,
                    h: frame_h,
                }
            } else {
                let (line_x, line_w) = line_shared.pen.unwrap_or((run_start_x, 0.0));
                let ascent = emu_to_px_subpixel(
                    line_shared.gradient_box_emu.0.max(fill.line_ascent_emu),
                    scale_fx,
                );
                let descent = emu_to_px_subpixel(
                    line_shared.gradient_box_emu.1.max(fill.line_descent_emu),
                    scale_fx,
                );
                RectPath {
                    x: line_x,
                    y: baseline_y - ascent,
                    w: line_w,
                    h: ascent + descent,
                }
            };
            crate::backend::quad_from_local_rect(&quad, &rect)
                .map(|gradient_box| (&fill.gradient, gradient_box))
        });
    let mut pen_x = run_start_x;
    let mut pen_advance_emu: i64 = 0;
    // Every glyph of an upright run from a real face sits a whole number of pixels from the line's origin
    // (`glyph_offset_px_fine`). `walked_fine` is the distance advanced on this line before the run (a continuing
    // run starts where the previous one ended: its exact end, so the units come back by rounding) and
    // `pen_fine` the distance walked inside it, both in `MU_FINE_PER_MU`ths of a master unit.
    // A warped run walks the same grid (`warped_run_snaps`): its line is laid out as ordinary text and then stretched.
    let snap_glyphs = (upright_real_run && ppem >= GlyphZones::FIRST_PPEM as f32)
        || warped_run_snaps(run, has_font_override, ppem);
    let walked_fine: i64 = if snap_glyphs && start_pen_x.is_some() {
        walked_fine_of(run_start_x - line_origin_x, scale_fx)
    } else {
        0
    };
    let mut pen_fine: i64 = 0;
    for glyph in &run.glyphs {
        #[allow(clippy::cast_precision_loss)] // device columns, far below 2^24
        let glyph_pen_x = if snap_glyphs {
            line_origin_x + glyph_offset_px_fine(walked_fine + pen_fine, scale_fx) as f32
        } else {
            pen_x
        };
        #[allow(clippy::cast_precision_loss)]
        let x_offset_px = emu_to_px_scaled(glyph.x_offset, scale_fx) as f32;
        #[allow(clippy::cast_precision_loss)]
        let y_offset_px = emu_to_px_scaled(glyph.y_offset, scale_fx) as f32;
        // A synthesized symbol-bullet mark paints its own geometry
        // instead of asking `resolved_font_bytes` for a glyph it does not
        // contain (`xenon_core::fonts::known_symbol_font_bullet_outline`
        // -- that function's own doc comment has the measurement and the
        // limit). It carries no shadow branch: `build_glyph_runs` emits
        // bullet marks with `shadow: None` because ECMA has no
        // `a:rPr/a:effectLst` authoring site on a bullet at all.
        if let Some(outline) = run.symbol_bullet {
            let local_path = symbol_bullet_path_at(
                outline,
                ppem,
                glyph_pen_x + x_offset_px,
                glyph_baseline_y - y_offset_px,
            );
            let warped_path = warped(&local_path, warp);
            let local_path = warped_path.as_ref().unwrap_or(&local_path);
            if let Some(device_path) =
                crate::backend::transform_glyph_path_into_quad(&quad, local_path)
            {
                paint_one_glyph_outline(
                    backend,
                    &device_path,
                    &quad,
                    text_image.as_ref(),
                    gradient_fill
                        .as_ref()
                        .map(|(gradient, gradient_box)| (*gradient, gradient_box)),
                    run.color,
                    bold_stroke_width_px,
                );
            }
        } else if let Ok(glyph_id) = u16::try_from(glyph.glyph_id) {
            // The glyph's own horizontal fit onto the authored face's outline (`GlyphRunPaint::outline_fit`).
            let glyph_outline = run.outline_fit.and_then(|table| table.get(glyph_id));
            // Painted immediately before this glyph's own real fill --
            // the identical "shadow under the real content" ordering
            // `paint_outer_shadow`'s own doc comment already establishes
            // for shapes (see `GlyphRunPaint::shadow`'s own doc comment).
            if let Some(shadow) = run.shadow.as_ref() {
                paint_glyph_shadow(
                    backend,
                    &quad,
                    resolved_font_bytes,
                    glyph_id,
                    ppem,
                    glyph_pen_x + x_offset_px,
                    glyph_baseline_y - y_offset_px,
                    apply_faux_italic,
                    glyph_fit.as_ref(),
                    run.italic_correction.as_ref(),
                    glyph_outline,
                    shadow,
                    scale_fx,
                    warp,
                );
            }
            if let Some(reflection) = run
                .reflection
                .as_ref()
                .filter(|_| warp.is_none() && quad_is_upright(&corners))
            {
                paint_glyph_reflection(
                    backend,
                    &quad,
                    resolved_font_bytes,
                    glyph_id,
                    ppem,
                    glyph_pen_x + x_offset_px,
                    glyph_baseline_y - y_offset_px,
                    glyph_baseline_y,
                    apply_faux_italic,
                    glyph_x_scale,
                    glyph_fit.as_ref(),
                    run.italic_correction.as_ref(),
                    glyph_outline,
                    run.color,
                    reflection,
                    scale_fx,
                );
            }
            if let Some(local_path) = run_glyph_path(
                run,
                &face,
                glyph_id,
                ppem,
                glyph_pen_x + x_offset_px,
                glyph_baseline_y - y_offset_px,
                glyph_x_scale,
                glyph_fit.as_ref(),
            ) {
                let warped_path = warped(&local_path, warp);
                let local_path = warped_path.as_ref().unwrap_or(&local_path);
                if let Some(device_path) =
                    crate::backend::transform_glyph_path_into_quad(&quad, local_path)
                {
                    paint_one_glyph_outline(
                        backend,
                        &device_path,
                        &quad,
                        text_image.as_ref(),
                        gradient_fill
                            .as_ref()
                            .map(|(gradient, gradient_box)| (*gradient, gradient_box)),
                        run.color,
                        bold_stroke_width_px,
                    );
                }
            }
        }
        // The pen walks in **exact EMU** and is converted to device px
        // once per glyph from that running exact total -- never by
        // adding up already-rounded per-glyph px advances. See
        // [`advance_subpx_to_px`] for the measurement.
        pen_advance_emu = pen_advance_emu.saturating_add(glyph.x_advance);
        pen_x = run_start_x + advance_subpx_to_px(pen_advance_emu, scale_fx);
        pen_fine += round_emu(
            i128::from(glyph.x_advance) * 2 * i128::from(MU_FINE_PER_MU),
            EMU_PER_MASTER_UNIT_X2,
        );
    }
    if run.underline != TextDecoration::None || run.strike != TextDecoration::None {
        // The stroke is a rectangle whose ENDS PowerPoint puts on whole pixels: where the run's first and last glyph positions land on
        // its grid (`glyph_offset_px`), rounded half up -- not the run's exact start (an unhinted origin sits on an eighth of a pixel)
        // and exact pen end. Measured on the half-pixel box phases of `gen_underline_decks.py`: both ends are whole in the export at
        // every size, hinted or not.
        let (stroke_x0, stroke_x1) = if snap_glyphs {
            #[allow(clippy::cast_precision_loss)] // device columns, far below 2^24
            let at = |mu: i64| {
                ((line_origin_x + glyph_offset_px_fine(mu, scale_fx) as f32) + 0.5).floor()
            };
            (at(walked_fine), at(walked_fine + pen_fine))
        } else {
            (run_start_x, pen_x)
        };
        if let Some(rows) = run
            .glyph_zones
            .filter(|_| fitted_run)
            .map(|zones| decoration_stroke_rows(zones, ppem, glyph_baseline_y))
        {
            // PowerPoint's own strokes: whole rows from the authored face's table, not the substitute's.
            let [(underline_offset, underline_thickness), (strike_offset, strike_thickness)] =
                rows.strokes;
            paint_text_decoration(
                backend,
                &quad,
                run.underline,
                stroke_x0,
                stroke_x1,
                rows.baseline_row,
                underline_offset,
                underline_thickness,
                run.color,
            );
            paint_text_decoration(
                backend,
                &quad,
                run.strike,
                stroke_x0,
                stroke_x1,
                rows.baseline_row,
                strike_offset,
                strike_thickness,
                run.color,
            );
        } else if let Some(metrics) = crate::glyph::decoration_metrics(resolved_font_bytes, ppem) {
            paint_text_decoration(
                backend,
                &quad,
                run.underline,
                stroke_x0,
                stroke_x1,
                glyph_baseline_y,
                metrics.underline_offset,
                metrics.underline_thickness,
                run.color,
            );
            paint_text_decoration(
                backend,
                &quad,
                run.strike,
                stroke_x0,
                stroke_x1,
                glyph_baseline_y,
                metrics.strikeout_offset,
                metrics.strikeout_thickness,
                run.color,
            );
        }
    }
    (pen_x, baseline_y)
}

/// One glyph-pen position in device px, taken from its **exact EMU**
/// distance from the run's own start: `emu_to_subpx_scaled(emu) / 256`.
///
/// **Why the pen may not be walked in whole device pixels.** A glyph
/// advance reaches this layer in EMU (`xenon_layout::shape::
/// advance_to_emu`), and [`emu_to_px_scaled`] rounds it to a whole
/// pixel. Rounding each advance and then *summing the rounded values*
/// biases the pen by the mean rounding error once per glyph, and that
/// bias accumulates along the line -- the horizontal twin of the
/// accumulating baseline drift [`paint_glyph_run`]'s own `ppem_step`
/// was introduced to remove (that value's own doc comment has the
/// vertical measurement).
///
/// Measured on `Test_Examples/pptx/poi_alterman_security.pptx` slide 1
/// (960x720) against that slide's real PowerPoint COM export. The 40pt
/// bold `ctrTitle` wraps to two lines; their advances total 7,706,320
/// and 6,576,220 EMU = 809.06 and 690.42 device px exactly, while the
/// per-glyph-rounded sums are **817** and **696** -- 7.94px and 5.58px
/// long over 30 and 24 glyphs. The export's own glyph-core ink spans
/// 790 and 683px where this engine painted 798 and 689, and **all of
/// the excess is on the right edge**: the left edge matches the export
/// to the pixel, because the centring that places the line start is
/// solved in exact EMU upstream (`xenon_core::render::
/// apply_paragraph_alignment`) and only the pen drifted. The 24pt
/// italic subtitle of the same slide drifts +1.8 to +3.0px over its
/// 21-44 glyph lines, i.e. the same ~0.26px per glyph.
///
/// The 1/256-px quantum is [`emu_to_subpx_scaled`]'s, and that
/// function's own doc comment carries the determinism argument (one
/// rounding decision, made in exact i128 at the single rounding site,
/// with a power-of-two divisor that is exact in binary32). Taking the
/// quantum from the running exact total rather than from each advance
/// separately bounds the error at 1/512 px **per position** instead of
/// letting it grow with the glyph count.
fn advance_subpx_to_px(advance_emu: i64, scale_fx: i64) -> f32 {
    #[allow(clippy::cast_precision_loss)] // 256 is exact in f32
    let unit = SUBPX_UNITS_PER_PX as f32;
    #[allow(clippy::cast_precision_loss)]
    let subpx = emu_to_subpx_scaled(advance_emu, scale_fx) as f32;
    subpx / unit
}

/// Where PowerPoint draws a fitted run's underline and strikethrough: the row they hang from and each stroke as
/// `(offset above that row to its top, thickness)` in the form [`paint_text_decoration`] reads (an underline's offset is
/// negative: it sits below).
struct DecorationRows {
    /// `floor` of the baseline -- a hinted run's baseline is already a row, an unhinted one's sits on a quarter pixel and the
    /// rows stay where its whole part puts them (measured on the half-pixel box phases of the export).
    baseline_row: f32,
    /// `[underline, strikethrough]`.
    strokes: [(f32, f32); 2],
}

/// [`GlyphZones::underline_rows`] and [`GlyphZones::strikeout_rows`] at this run's rounded em, hung on `floor(baseline_y)`.
fn decoration_stroke_rows(zones: &GlyphZones, ppem: f32, baseline_y: f32) -> DecorationRows {
    // The em is a handful of hundred pixels at most and positive here (`ppem > 0` was checked on entry).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let em = ppem.round() as u32;
    let (underline_top, underline_rows) = zones.underline_rows(em);
    let (strike_top, strike_rows) = zones.strikeout_rows(em);
    #[allow(clippy::cast_precision_loss)] // whole rows, far below 2^24
    let strokes = [
        (-(underline_top as f32), underline_rows as f32),
        (strike_top as f32, strike_rows as f32),
    ];
    DecorationRows {
        baseline_row: baseline_y.floor(),
        strokes,
    }
}

/// Minimum decoration stroke thickness, device px — guards against a
/// degenerate/synthetic font whose `post`/`OS/2` tables report `0.0` (or a
/// sub-pixel value that would anti-alias away to nothing). Every real
/// bundled font this engine ships (Carlito) reports a real positive
/// thickness at any ordinary text size, so this floor is a defensive
/// REL-REQ-5 guard, not a value this engine's own real rendering path is
/// ever expected to actually hit.
const MIN_DECORATION_THICKNESS_PX: f32 = 1.0;

/// Fixed engine policy for [`TextDecoration::Double`]'s second line: how
/// far past the first line's own resolved offset the second line sits, in
/// multiples of the (floor-clamped) stroke thickness. `2.0` means the two
/// lines' own top edges sit `2 * thickness` apart — since each line is
/// itself `thickness` tall, that leaves exactly one more `thickness`-wide
/// gap between the trailing edge of line 1 and the leading edge of line 2
/// (a "line, gap, line" pattern where all three bands are the same
/// width). Neither `spec05.tex` nor App G pins exact double-decoration
/// geometry (both only ever say "single/double rendered") — this is this
/// engine's own fixed policy constant, the same "engine policy, not a
/// per-shape/spec-derived value" posture `FAUX_BOLD_WIDTH_RATIO`/
/// `crate::backend::sk_stroke`'s fixed miter limit/`crate::glyph::
/// FAUX_ITALIC_SKEW_KX` already establish for their own fixed numbers.
const DOUBLE_DECORATION_OFFSET_MULTIPLE: f32 = 2.0;

/// Paint one underline/strikethrough decoration as a plain axis-aligned
/// rect (`spec05.tex`: "rasterized as ordinary fills — the renderer has no
/// text decorations of its own") spanning `[x_start, x_end)` at a y
/// position of `baseline_y` minus `offset` (font convention: positive
/// `offset` = above the baseline, negative = below — see
/// [`crate::glyph::TextDecorationMetrics`]'s own doc comment), `thickness`
/// tall (floor-clamped to [`MIN_DECORATION_THICKNESS_PX`]).
/// [`TextDecoration::None`] or a degenerate/empty span (`x_end <= x_start`
/// — an empty-text run, or an out-of-range origin already handled by this
/// function's only caller) paints nothing. [`TextDecoration::Double`]
/// additionally paints a second, identically sized rect
/// [`DOUBLE_DECORATION_OFFSET_MULTIPLE`] thicknesses further from the
/// baseline **in the same direction the first line's own `offset` sign
/// already puts it** (underline's offset is conventionally negative, so
/// the second line sits further *below*; strikeout's is conventionally
/// positive, so it sits further *above*) — one formula, no
/// per-decoration-kind branch needed.
#[allow(clippy::too_many_arguments)]
fn paint_text_decoration(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    style: TextDecoration,
    x_start: f32,
    x_end: f32,
    baseline_y: f32,
    offset: f32,
    thickness: f32,
    color: Rgba8,
) {
    if style == TextDecoration::None || x_end <= x_start {
        return;
    }
    let w = x_end - x_start;
    let h = thickness.max(MIN_DECORATION_THICKNESS_PX);
    // `x_start`/`baseline_y` etc. are local pen-space coordinates (see
    // `paint_glyph_run`'s own doc comment) -- mapped into `quad`'s true
    // device-space parallelogram the same rotation-aware way each glyph
    // outline already is, rather than painted as a raw axis-aligned
    // device rect, so a rotated shape's own underline/strikethrough
    // rotates and repositions along with its own (also now rotation-
    // aware) glyphs instead of staying a stray horizontal bar wherever
    // the shape's un-rotated position used to be.
    if let Some(device_quad) = crate::backend::quad_from_local_rect(
        quad,
        &RectPath {
            x: x_start,
            y: baseline_y - offset,
            w,
            h,
        },
    ) {
        backend.fill_quad(&device_quad, color);
    }
    if style == TextDecoration::Double {
        let sign = if offset >= 0.0 { 1.0 } else { -1.0 };
        let offset2 = offset + sign * DOUBLE_DECORATION_OFFSET_MULTIPLE * h;
        if let Some(device_quad) = crate::backend::quad_from_local_rect(
            quad,
            &RectPath {
                x: x_start,
                y: baseline_y - offset2,
                w,
                h,
            },
        ) {
            backend.fill_quad(&device_quad, color);
        }
    }
}

/// One run's own `a:rPr/a:highlight` box: a single filled rect behind
/// the run's glyphs, spanning `x_start..x_end` (the run's own total
/// glyph advance) horizontally and the painted face's own
/// ascent-to-descent band vertically -- [`paint_text_decoration`]'s
/// sibling, and mapped into `quad`'s true device-space parallelogram the
/// same rotation-aware way, so a rotated shape's own highlight rotates
/// with its glyphs instead of staying an axis-aligned bar somewhere else.
///
/// `ascent`/`descent` are both expected POSITIVE (the convention
/// [`crate::glyph::vertical_metrics`] establishes), measured from
/// `baseline_y`. A degenerate run -- no glyphs, so no width -- or a
/// degenerate band paints nothing rather than a zero-area artifact.
#[allow(clippy::too_many_arguments)] // one geometry parameter per rect edge, plus the colour
fn paint_run_highlight(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    x_start: f32,
    x_end: f32,
    baseline_y: f32,
    ascent: f32,
    descent: f32,
    color: Rgba8,
) {
    let w = x_end - x_start;
    let h = ascent + descent;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(device_quad) = crate::backend::quad_from_local_rect(
        quad,
        &RectPath {
            x: x_start,
            y: baseline_y - ascent,
            w,
            h,
        },
    ) {
        backend.fill_quad(&device_quad, color);
    }
}

/// Faux-bold stroke width, as a fraction of the run's own resolved
/// `ppem` (render-size-proportional, same "multiples of an existing
/// resolved quantity, never a fixed device-pixel constant" posture
/// [`crate::backend::DashPattern`]'s own line-width-multiple pattern
/// lengths already establish). No spec text pins an exact faux-bold
/// weight (SPEC-16 bundles exactly one, non-bold, engine font —
/// FONT-REQ-1 — so there is no true bold face's own metrics to match
/// against); `0.08` is this engine's own fixed policy constant, same
/// "engine policy, not a per-shape/spec-derived value" posture
/// `crate::backend::sk_stroke`'s own fixed-at-8.0 miter limit and
/// `xenon_raster::glyph::FAUX_ITALIC_SKEW_KX`'s own fixed 12-degree
/// angle already establish for their own faux/fixed-policy numbers.
/// Since [`RasterBackend::fill_glyph_path`]'s stroke straddles the fill
/// outline (half inside, already covered by the fill; half outside,
/// the only part that actually adds new ink), the glyph's own visible
/// stroke grows by roughly half of this ratio on each edge — chosen to
/// read as clearly heavier at ordinary text sizes without ballooning
/// small glyphs into illegible blobs (see `paint_glyph_run`'s own real-
/// file render evidence, this run's commit message, for a visual check
/// at a real authored size).
const FAUX_BOLD_WIDTH_RATIO: f32 = 0.08;

/// How far PowerPoint smears the glyphs of a synthetic bold run (`GlyphZones::synthetic_bold`) to the right where it HINTS, in device pixels.
/// Measured on its exports of Lucida Sans Unicode at 10 to 22 pt (13 to 29 px to the em; `tools/ppt-calibration/report_synth_style.py`): the
/// regular's export shifted right by `a` and united with itself, against the bold export, the best `a` was 1.5 px at every one of those sizes
/// (1.25 and 1.75 were worse by 5 to 10%); the ink extents and the pen of the bold do not move, only the last glyph's right edge by about that.
const SYNTHETIC_BOLD_SMEAR_HINTED_PX: f32 = 1.5;

/// ... and where it does not hint (from `GlyphZones::HINTED_BELOW_PPEM` up) a 64th of the em: the best `a` was 0.5 to 0.75 px at 23 to 32 pt,
/// 1.0 at 36 and 48 pt and 2.0 at 96 pt.
const SYNTHETIC_BOLD_SMEAR_EM: f32 = 1.0 / 64.0;

/// The smear of a synthetic bold glyph at an em of `ppem` device pixels: [`SYNTHETIC_BOLD_SMEAR_HINTED_PX`] below
/// [`GlyphZones::HINTED_BELOW_PPEM`], [`SYNTHETIC_BOLD_SMEAR_EM`] of the em from there up.
fn synthetic_bold_smear(ppem: f32) -> f32 {
    if ppem < GlyphZones::HINTED_BELOW_PPEM {
        SYNTHETIC_BOLD_SMEAR_HINTED_PX
    } else {
        ppem * SYNTHETIC_BOLD_SMEAR_EM
    }
}

/// How far PowerPoint smears the glyphs of a synthetic bold CHART label (`GlyphRunPaint::unhinted_synthetic_bold`) to the right, in device pixels:
/// [`CHART_SYNTHETIC_BOLD_SMEAR_FLOOR_PX`] while an em is under 42 px, and from there a [`CHART_SYNTHETIC_BOLD_SMEAR_EM`] of the em. Read off PowerPoint's
/// own exports of Lucida Sans Unicode data labels, regular against bold (the added ink over the number of ink runs, which recovers a smear put in by this
/// renderer to 3%; `tools/ppt-calibration/gen_chart_bold_decks.py`, `report_chart_bold.py`): 1.08, 1.04, 1.04, 0.90, 1.16, 1.53 and 2.21 px at 10, 14, 20,
/// 28, 36, 48 and 72 pt (13 to 96 px to the em).
const CHART_SYNTHETIC_BOLD_SMEAR_FLOOR_PX: f32 = 1.0;
const CHART_SYNTHETIC_BOLD_SMEAR_EM: f32 = 1.0 / 42.0;

/// The smear of a synthetic bold chart label at an em of `ppem` device pixels.
fn chart_synthetic_bold_smear(ppem: f32) -> f32 {
    (ppem * CHART_SYNTHETIC_BOLD_SMEAR_EM).max(CHART_SYNTHETIC_BOLD_SMEAR_FLOOR_PX)
}

/// `path` with every point moved `dx` pixels to the right (along the text's own x axis: the path is in the run's frame).
fn shifted_right(path: &crate::backend::GlyphPath, dx: f32) -> crate::backend::GlyphPath {
    use crate::backend::GlyphPathCommand as Cmd;
    crate::backend::GlyphPath {
        commands: path
            .commands
            .iter()
            .map(|command| match *command {
                Cmd::MoveTo(x, y) => Cmd::MoveTo(x + dx, y),
                Cmd::LineTo(x, y) => Cmd::LineTo(x + dx, y),
                Cmd::QuadTo(cx, cy, x, y) => Cmd::QuadTo(cx + dx, cy, x + dx, y),
                Cmd::CurveTo(c0x, c0y, c1x, c1y, x, y) => {
                    Cmd::CurveTo(c0x + dx, c0y, c1x + dx, c1y, x + dx, y)
                }
                Cmd::Close => Cmd::Close,
            })
            .collect(),
    }
}

fn px_dimension(emu: i64, scale_fx: i64) -> Option<u32> {
    let px = emu_to_px_scaled(emu, scale_fx);
    u32::try_from(px).ok().filter(|&p| p > 0)
}

/// Device-pixel coordinates for any realistic slide are far inside f32's
/// exact-integer range (2^24); this is a defensive, honest bound rather
/// than a silent precision loss for pathological EMU inputs.
fn i64_to_f32(v: i64) -> Option<f32> {
    if v.abs() < (1i64 << 24) {
        // Exact: |v| < 2^24 fits f32's mantissa precisely.
        #[allow(clippy::cast_precision_loss)]
        Some(v as f32)
    } else {
        None
    }
}

/// The shade factor this engine paints `smileyFace`'s eyes with —
/// ECMA-376's `ST_PathFillMode` value `darkenLess`, which its own
/// sub-path 2 declares (`crate::scene::PathKind::SmileyFace`).
///
/// **Disclosed: this constant is measured, not quoted.** ECMA-376
/// describes `darkenLess` only qualitatively (a slightly darker shade of
/// the shape's fill) and gives no numeric factor anywhere, so there is
/// no spec number to transcribe. This value was obtained by measuring a
/// real PowerPoint 16.0 COM-automation export of the driving fixture
/// (`Test_Examples/pptx/lo_oox_ThemeShapesReference.pptx` slide 1, whose
/// "Smiley Face 4" fills with plain `accent1` = `#A5B592`): PowerPoint
/// paints that shape's eyes `#859275`, which an `a:shade` of exactly
/// this value reproduces to within 1/255 on all three channels — pinned
/// by `tests::smiley_eye_fill_matches_the_real_powerpoint_exports_own_
/// measured_eye_color`. It is deliberately routed through
/// `xenon_layout::color`'s own already-tested, float-free,
/// linear-sRGB `Shade` op rather than a bespoke darkening formula, so
/// the color space matches every other shade in this engine.
const SMILEY_EYE_DARKEN_LESS_SHADE: i64 = 62_500;

/// ECMA-376 `ST_PathFillMode`'s four shading tiers — the `fill="lighten"`
/// / `"lightenLess"` / `"darkenLess"` / `"darken"` attribute a preset's
/// `<a:path>` may carry, which shades that sub-path relative to the
/// shape's own resolved fill. `Norm` is the absent/`"norm"` case.
///
/// A general resolver rather than one bespoke shader per preset: `bevel`
/// alone uses four of the five in a single shape, `can` uses `lighten`,
/// and the rest of the 3-D-look preset family draws from the same set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathShadeTier {
    /// No shading — the shape's own fill, unmodified.
    Norm,
    /// `fill="lighten"`.
    Lighten,
    /// `fill="lightenLess"`.
    LightenLess,
    /// `fill="darkenLess"`.
    DarkenLess,
    /// `fill="darken"`.
    Darken,
}

/// How far [`PathShadeTier::Lighten`] blends toward white, in percent.
/// See [`path_shade_fill`] for the derivation of all four constants.
const SHADE_LIGHTEN_PCT: i32 = 40;
/// [`PathShadeTier::LightenLess`]'s blend toward white, in percent.
const SHADE_LIGHTEN_LESS_PCT: i32 = 20;
/// What fraction of each channel [`PathShadeTier::DarkenLess`] keeps.
const SHADE_DARKEN_LESS_PCT: i32 = 80;
/// What fraction of each channel [`PathShadeTier::Darken`] keeps.
const SHADE_DARKEN_PCT: i32 = 60;

/// Apply a [`PathShadeTier`] to a resolved fill.
///
/// **Disclosed: these four constants are measured, not quoted** — the
/// same posture [`SMILEY_EYE_DARKEN_LESS_SHADE`]'s own doc comment takes,
/// and for the same reason: ECMA-376 describes `ST_PathFillMode`'s tiers
/// only qualitatively ("a lighter shade of the shape's fill colour") and
/// gives no numeric factor anywhere in the standard.
///
/// Derived from a real PowerPoint 16.0 export of `Test_Examples/pptx/
/// lo_sd_tdf114848.pptx` slide 6, whose `bevel` ("Bevel 15") exercises
/// **four tiers against one flat base fill** and so pins the whole family
/// from a single shape. Its face is `#C0504D` and PowerPoint paints the
/// four bevel faces `#D99694` / `#CC7270` / `#9A403E` / `#733026`
/// (block-averaged over 5x5 interior samples, all exactly flat, so no
/// anti-aliasing contamination). Those fit, **in plain sRGB space**:
///
/// | tier          | model                    | max residual |
/// |---------------|--------------------------|--------------|
/// | `lighten`     | `c + (255-c)·40%`        | 0.2/255      |
/// | `lightenLess` | `c + (255-c)·20%`        | 1.0/255      |
/// | `darkenLess`  | `c · 80%`                | 0.4/255      |
/// | `darken`      | `c · 60%`                | 0.2/255      |
///
/// **Two honest caveats.** First, `lightenLess`'s best least-squares fit
/// is nearer `19.4%` than `20%`; the clean symmetric `20/40` pair is used
/// because three of the four tiers land exactly on clean values, the
/// residual is at most one 8-bit step, and fitting `19.4%` would be
/// over-fitting a single shape. Second, this is **gamma-space**, unlike
/// [`smiley_eye_fill`], which routes `darkenLess` through
/// `xenon_layout::color`'s linear-light `Shade` op. Those two disagree by
/// under `1/255` for that fixture's colour (linear `Shade(62500)` and
/// sRGB `x0.80` both land on `#9A403E` within a step), which is why the
/// existing constant's own measurement held — but they are not the same
/// operation, and the measurement here says PowerPoint works in gamma
/// space. `smiley_eye_fill` is left alone rather than churned on one
/// fixture's evidence; flagged for a follow-up that measures a saturated
/// colour, where the two models would visibly diverge.
fn path_shade_fill(fill: Rgba8, tier: PathShadeTier) -> Rgba8 {
    // Rounded integer math on 8-bit sRGB channels; no float on a
    // colour-output path, same posture as every other shade here.
    let scale = |c: u8, pct: i32| -> u8 {
        u8::try_from((i32::from(c) * pct + 50) / 100).unwrap_or(255)
    };
    let toward_white = |c: u8, pct: i32| -> u8 {
        let c = i32::from(c);
        u8::try_from(c + ((255 - c) * pct + 50) / 100).unwrap_or(255)
    };
    let (r, g, b) = match tier {
        PathShadeTier::Norm => return fill,
        PathShadeTier::Lighten => (
            toward_white(fill.r, SHADE_LIGHTEN_PCT),
            toward_white(fill.g, SHADE_LIGHTEN_PCT),
            toward_white(fill.b, SHADE_LIGHTEN_PCT),
        ),
        PathShadeTier::LightenLess => (
            toward_white(fill.r, SHADE_LIGHTEN_LESS_PCT),
            toward_white(fill.g, SHADE_LIGHTEN_LESS_PCT),
            toward_white(fill.b, SHADE_LIGHTEN_LESS_PCT),
        ),
        PathShadeTier::DarkenLess => (
            scale(fill.r, SHADE_DARKEN_LESS_PCT),
            scale(fill.g, SHADE_DARKEN_LESS_PCT),
            scale(fill.b, SHADE_DARKEN_LESS_PCT),
        ),
        PathShadeTier::Darken => (
            scale(fill.r, SHADE_DARKEN_PCT),
            scale(fill.g, SHADE_DARKEN_PCT),
            scale(fill.b, SHADE_DARKEN_PCT),
        ),
    };
    // Alpha is carried through untouched: these tiers are shades, and
    // shading never changes coverage (the same trap `smiley_eye_fill`'s
    // own doc comment records).
    Rgba8 {
        r,
        g,
        b,
        a: fill.a,
    }
}

/// [`path_shade_fill`] for a gradient-filled shape: the same tier applied
/// to every stop, leaving positions and angle untouched.
///
/// Needed because a shaded sub-path inherits whatever fill the *shape*
/// resolved, which is not always solid. `can`'s driving fixture is
/// exactly that case — `lo_sd_tdf114848.pptx` slide 6's "Can 14" carries
/// no `<a:spPr>` fill at all and picks up a vertical gradient from its
/// theme style, so its `fill="lighten"` lid has to lighten a *gradient*.
/// Confirmed against the export: PowerPoint paints that lid `#C3DC91`
/// where the body gradient is `#9BC547` at the same height, and
/// `lighten` of the latter is exactly the former.
fn path_shade_gradient(gradient: &LinearGradient, tier: PathShadeTier) -> LinearGradient {
    LinearGradient {
        stops: gradient
            .stops
            .iter()
            .map(|s| GradientStop {
                color: path_shade_fill(s.color, tier),
                ..*s
            })
            .collect(),
        angle_60000ths: gradient.angle_60000ths,
        scaled: gradient.scaled,
    }
}

/// Stroke an **open** contour — a vertex run that authored no
/// `a:close`, so its outline must not include the closing edge back to
/// the start.
///
/// Every straight segment is degree-elevated into the exactly-equivalent
/// cubic (`c1 = p + (q - p)/3`, `c2 = p + 2(q - p)/3`, which reproduces
/// the segment pointwise, not approximately) and handed to
/// [`RasterBackend::stroke_quad_curve`] — this engine's existing open
/// path primitive, already used for `smileyFace`'s mouth and every
/// `curvedConnector*`, and explicitly never `close()`d
/// (`crate::backend::quad_curve_path`'s own doc comment). Reusing it is
/// what keeps this from needing a new backend entry point, and it avoids
/// the two artifacts an out-and-back closed polygon would introduce: a
/// miter spike at the far end, and a doubled dash phase on a dashed
/// stroke.
///
/// Fewer than two vertices paints nothing (no segment exists).
fn stroke_open_contour<B: RasterBackend + ?Sized>(
    backend: &mut B,
    quad: &QuadPath,
    points: &[(f32, f32)],
    paint: Rgba8,
    width_px: f32,
    style: StrokeStyle,
) {
    if points.len() < 2 {
        return;
    }
    // `[moveTo, (c1, c2, end)*]` — the exact layout `stroke_quad_curve`
    // documents. One start plus three entries per segment.
    let mut cubics: Vec<(f32, f32)> = Vec::with_capacity(1 + 3 * (points.len() - 1));
    cubics.push(points[0]);
    for pair in points.windows(2) {
        let (px, py) = pair[0];
        let (qx, qy) = pair[1];
        let (dx, dy) = (qx - px, qy - py);
        cubics.push((px + dx / 3.0, py + dy / 3.0));
        cubics.push((px + dx * 2.0 / 3.0, py + dy * 2.0 / 3.0));
        cubics.push((qx, qy));
    }
    backend.stroke_quad_curve(quad, &cubics, paint, width_px, style);
}

/// `smileyFace`'s eye fill: the shape's own resolved fill, darkened per
/// [`SMILEY_EYE_DARKEN_LESS_SHADE`]. The fill's own alpha is carried
/// through unchanged — `darkenLess` is a *shade*, and shading never
/// touches coverage (`apply_color_transforms` would otherwise report the
/// opaque default, silently making a semi-transparent smiley's eyes
/// solid).
fn smiley_eye_fill(fill: Rgba8) -> Rgba8 {
    let shaded = apply_color_transforms(
        (fill.r, fill.g, fill.b),
        &[ColorTransformOp::Shade(SMILEY_EYE_DARKEN_LESS_SHADE)],
    );
    Rgba8 {
        r: shaded.r,
        g: shaded.g,
        b: shaded.b,
        a: fill.a,
    }
}

/// The device-space quad of an axis-aligned `[x0, y0, x1, y1]`
/// sub-rectangle of the shared centered `[-1,1]^2` local frame, mapped
/// through `quad`'s own local-to-device affine — i.e. a true
/// sub-parallelogram of a possibly-rotated/flipped/sheared shape, not an
/// axis-aligned box (RN-REQ-16). Used for `smileyFace`'s eyes, each of
/// which is an ellipse inscribed in one of these.
///
/// Reuses `quad_polygon_device_points`, the identical mapping every
/// polygon-painting arm already goes through, so an eye can never drift
/// out of alignment with the face it sits on. Corners are emitted in the
/// same TL, TR, BR, BL perimeter order [`QuadPath`] documents.
fn local_rect_quad(quad: &QuadPath, rect: [f32; 4]) -> QuadPath {
    let [x0, y0, x1, y1] = rect;
    let mapped = quad_polygon_device_points(quad, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    // Exactly four in, four out (`quad_polygon_device_points` is
    // order- and length-preserving), but written as a zip rather than
    // four index expressions so a future change can never panic here
    // (REL-REQ-5).
    let mut corners = [(0.0_f32, 0.0_f32); 4];
    for (dst, src) in corners.iter_mut().zip(mapped) {
        *dst = src;
    }
    QuadPath { corners }
}

/// [`i64_to_f32`] applied to all four corners of a device-pixel quad;
/// `None` (skip the shape) if any coordinate is out of the exact range —
/// the same defensive posture as the rect path, never a silent precision
/// loss for pathological input.
fn quad_f32(quad_px: &[(i64, i64); 4]) -> Option<[(f32, f32); 4]> {
    let mut out = [(0.0f32, 0.0f32); 4];
    for (i, &(x, y)) in quad_px.iter().enumerate() {
        out[i] = (i64_to_f32(x)?, i64_to_f32(y)?);
    }
    Some(out)
}

/// [`quad_f32`]'s sub-pixel sibling: the same four corners carried in
/// 1/256-px units ([`SceneNode::Path::quad_subpx`],
/// [`xenon_layout::math::emu_to_subpx_scaled`]) divided down to device
/// pixels, so a stroke keeps its true fractional centreline instead of
/// the whole-pixel one [`quad_f32`] necessarily produces.
///
/// The division is by [`SUBPX_UNITS_PER_PX`] — 256, a power of two — and
/// the numerator is range-checked by [`i64_to_f32`] to be exactly
/// representable, so the result is exact in binary32 on every platform:
/// no accumulated float error, and nothing here that could make two runs
/// (or two machines) disagree (LR-INV-2). `None` for an out-of-range
/// coordinate, exactly like [`quad_f32`].
fn quad_subpx_f32(quad_subpx: &[(i64, i64); 4]) -> Option<[(f32, f32); 4]> {
    #[allow(clippy::cast_precision_loss)] // 256 is exact in f32
    let unit = SUBPX_UNITS_PER_PX as f32;
    let mut out = [(0.0f32, 0.0f32); 4];
    for (i, &(x, y)) in quad_subpx.iter().enumerate() {
        out[i] = (i64_to_f32(x)? / unit, i64_to_f32(y)? / unit);
    }
    Some(out)
}

/// [`arrowhead_triangle_points`]'s own arrowhead length, in multiples of
/// the line's own resolved stroke width — v1's single fixed size (`a:ln/
/// a:headEnd`/`a:tailEnd@w`/`@len`, ECMA's own three-value-each size
/// vocabulary, are not read; see [`LineEndArrows`]'s own doc comment).
/// `5.0` was tuned by eye against a real PowerPoint (16.0) PNG export of
/// `Test_Examples/pptx/python-pptx_test_slides.pptx` slide 1's own
/// `tailEnd type="arrow"` connector — not derived from any ECMA-376
/// formula (the spec gives named `sm`/`med`/`lg` buckets, not a stroke-
/// width multiple).
const ARROWHEAD_LENGTH_STROKE_MULTIPLE: f32 = 5.0;
/// [`arrowhead_triangle_points`]'s own arrowhead base width (tip-to-tip
/// across the triangle's own base), in the same stroke-width multiples
/// and tuned the same way as [`ARROWHEAD_LENGTH_STROKE_MULTIPLE`].
const ARROWHEAD_WIDTH_STROKE_MULTIPLE: f32 = 4.5;

/// The three device-pixel vertices of a filled-triangle arrowhead: `tip`
/// sits exactly at the line's own resolved endpoint (so the arrow's
/// point coincides with where [`RasterBackend::stroke_quad`] already
/// draws the line's own end, no gap or overlap), oriented along the true
/// device-space direction from `other_end` (the line's opposite
/// endpoint) to `tip` — this is what makes a rotated connector's
/// arrowhead follow the line's own real angle rather than assuming a
/// horizontal line, since both `tip`/`other_end` are already-resolved
/// `quad.corners` values with every ancestor transform baked in (RN-REQ-
/// 16), not re-derived from `rot_60kdeg` here. Sized proportional to
/// `width_px` ([`ARROWHEAD_LENGTH_STROKE_MULTIPLE`]/
/// [`ARROWHEAD_WIDTH_STROKE_MULTIPLE`]), so a thicker line gets a
/// proportionally bigger arrowhead, matching real PowerPoint's own
/// visual scaling rather than a fixed device-pixel size. `None` when
/// `tip == other_end` (a zero-length line has no direction to orient
/// along) or `width_px <= 0.0` — the same "nothing to paint" posture
/// [`quad_image_transform`]-style degenerate cases use throughout this
/// crate, never a fabricated fallback orientation.
#[must_use]
fn arrowhead_triangle_points(
    tip: (f32, f32),
    other_end: (f32, f32),
    width_px: f32,
) -> Option<[(f32, f32); 3]> {
    if width_px <= 0.0 {
        return None;
    }
    let (dx, dy) = (tip.0 - other_end.0, tip.1 - other_end.1);
    let len = dx.hypot(dy);
    if len <= 0.0 {
        return None;
    }
    // Unit vector from other_end toward tip (the direction the
    // arrowhead points), and its own perpendicular (rotate 90 degrees)
    // for the base's own half-width offset.
    let (ux, uy) = (dx / len, dy / len);
    let (perp_x, perp_y) = (-uy, ux);
    let arrow_len = width_px * ARROWHEAD_LENGTH_STROKE_MULTIPLE;
    let half_w = width_px * ARROWHEAD_WIDTH_STROKE_MULTIPLE * 0.5;
    let base_x = tip.0 - ux * arrow_len;
    let base_y = tip.1 - uy * arrow_len;
    Some([
        tip,
        (base_x + perp_x * half_w, base_y + perp_y * half_w),
        (base_x - perp_x * half_w, base_y - perp_y * half_w),
    ])
}

/// The pinned PNG encoder call site (App K B.10 / dep-intake-003): RGBA8,
/// bit depth 8, filter `NoFilter`, `DeflateCompression::Level(6)`, no
/// pixel-dimension/gamma/sRGB/text setters called, so `png` never emits
/// pHYs/gAMA/sRGB/tEXt — chunk order is IHDR->IDAT->IEND by construction.
fn encode_png(width: u32, height: u32, rgba8: &[u8]) -> Result<Vec<u8>, RasterError> {
    use png::{BitDepth, ColorType, DeflateCompression, Encoder, Filter};
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, width, height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_deflate_compression(DeflateCompression::Level(6));
        encoder.set_filter(Filter::NoFilter);
        let mut writer = encoder.write_header().map_err(|_| RasterError::Encode)?;
        writer
            .write_image_data(rgba8)
            .map_err(|_| RasterError::Encode)?;
    }
    Ok(out)
}

/// This engine's own fixed JPEG output quality (`docs/decisions/
/// dep-intake-010-jpeg-encoder.md` §5 / `docs/decisions/
/// media-intake-003-jpeg-raster-encode.md`) — "engine policy, not a
/// per-shape/spec-derived value" posture, same as
/// [`FAUX_BOLD_WIDTH_RATIO`]'s own fixed constant (no caller knob exists
/// to vary this; RN-INV-1 byte-determinism requires one fixed value, not
/// a range). `90` sits at/above `jpeg_encoder::Encoder::new`'s own
/// quality>=90 threshold for disabling chroma subsampling — chosen
/// explicitly below ([`encode_jpeg`] sets 4:4:4 sampling itself rather
/// than relying on that library default, see its own doc comment), so
/// this value's only remaining effect is the luma/chroma quantization
/// table scale (`jpeg_encoder::quantization`'s own Annex K tables,
/// scaled by quality): high enough to keep sharp text/shape edges (the
/// overwhelmingly common content on a rendered slide, and JPEG's own
/// worst case — the format was designed for photographic content) free
/// of visible blocking/ringing artifacts at ordinary render scales, at
/// the cost of a larger file than a lower-quality encode would produce.
const JPEG_QUALITY: u8 = 90;

/// The pinned JPEG encoder call site — `encode_png`'s direct sibling,
/// same "fixed settings, no per-call knob" contract, using the
/// `jpeg-encoder` crate pinned by `docs/decisions/
/// dep-intake-010-jpeg-encoder.md` (crate audit: licence, maintenance,
/// unsafe surface, determinism) and adopted for this exact use by
/// `docs/decisions/media-intake-003-jpeg-raster-encode.md` (why encoding
/// this engine's own already-rasterized pixel buffer is safe and
/// byte-deterministic — a different question from decoding untrusted
/// embedded picture bytes, which MEDIA-REQ-4 governs and this call site
/// does not touch at all).
///
/// **Fixed settings, spelled out (every one an explicit call, none left
/// to rely on a library default that could silently change under a
/// future crate version bump)**: quality [`JPEG_QUALITY`] (baseline,
/// non-progressive — `set_progressive(false)`); standard, non-optimized
/// Huffman tables (`set_optimized_huffman_tables(false)` — the well-known
/// fixed Annex K tables, not a second content-dependent entropy-coding
/// pass); no chroma subsampling (`SamplingFactor::F_1_1`, 4:4:4 — every
/// pixel's own chroma is preserved, not box-averaged/decimated); the
/// crate's own fixed `PixelDensity::default()` (a pixel-aspect-ratio of
/// 1:1, not a real DPI — `set_density` called explicitly rather than
/// left implicit, same defensiveness as every other setter here). No
/// call to `add_app_segment`/`add_icc_profile`/`add_exif_metadata`/
/// `set_restart_interval` — the output therefore carries exactly one
/// fixed-content APP0/JFIF segment (16 bytes: `"JFIF\0"`, version 1.02,
/// the fixed density above, zero thumbnail) and nothing else: no COM
/// marker, no EXIF, no ICC profile, no DRI restart-interval marker —
/// metadata-free in the same spirit as `encode_png`'s own "no ancillary
/// chunks" contract, so output bytes are a pure function of `width`/
/// `height`/`rgba8` alone. Verified empirically, not just reasoned from
/// the call sequence: a disposable scratch build with this exact call
/// sequence was run and its output byte-scanned for stray `0xFFFE` (COM)
/// or extra `0xFFEn` (APPn) markers before this crate's own committed
/// tests (below) pinned the same property.
///
/// **No alpha channel**: `rgba8` is straight RGBA8 (this crate's shared
/// [`RgbaBuf`] contract); `ColorType::Rgba` tells `jpeg_encoder` to read
/// R/G/B from each 4-byte pixel and simply ignore the 4th (alpha) byte
/// when converting to YCbCr (`jpeg_encoder::image_buffer`'s own
/// `RgbaImage` — read directly from its source, not assumed), producing
/// a standard 3-component (Y/Cb/Cr) baseline JPEG. Every pixel this
/// engine's own paint pipeline ever hands to this function is already
/// fully opaque in practice (see the caller's own doc comment,
/// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]),
/// so this drop is a lossless truncation for real output, not a
/// silent alpha-blending approximation.
///
/// `width`/`height` are converted to the `u16` JPEG's own frame header
/// requires (`write_frame_header`'s own two `write_u16` calls) —
/// `Err(RasterError::InvalidDimensions)` (REL-REQ-5: fail closed, never
/// panic) if either exceeds `u16::MAX`, the one dimension constraint
/// `encode_png` does not itself have (PNG's IHDR carries full `u32`
/// width/height fields); RN-INV-2's own 16384x16384 output cap already
/// keeps every real render far under this ceiling, but a future,
/// currently-unenforced larger `scale`/`sldSz` combination should not
/// panic here regardless.
fn encode_jpeg(width: u32, height: u32, rgba8: &[u8]) -> Result<Vec<u8>, RasterError> {
    use jpeg_encoder::{ColorType, Encoder, PixelDensity, SamplingFactor};
    let width_u16 = u16::try_from(width).map_err(|_| RasterError::InvalidDimensions)?;
    let height_u16 = u16::try_from(height).map_err(|_| RasterError::InvalidDimensions)?;
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, JPEG_QUALITY);
    encoder.set_progressive(false);
    encoder.set_optimized_huffman_tables(false);
    encoder.set_sampling_factor(SamplingFactor::F_1_1);
    encoder.set_density(PixelDensity::default());
    encoder
        .encode(rgba8, width_u16, height_u16, ColorType::Rgba)
        .map_err(|_| RasterError::JpegEncode)?;
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::backend::{DashPattern, LineCap, LineJoin};
    use xenon_layout::affine::{shape_local_transform, Affine2Fx};
    use xenon_layout::scene::{ObjectId, ResolvedShape};

    fn shape(id_key: &str, off: (i64, i64), ext: (i64, i64)) -> ResolvedShape {
        ResolvedShape {
            id: ObjectId::from_key(id_key),
            transform: Affine2Fx::IDENTITY,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        }
    }

    /// [`shadow_skew_path`]'s own arithmetic on the real
    /// `lo_sd_tdf114848.pptx` numbers: `@sy="30000"` and
    /// `@kx="-1800000"` (-30 degrees), anchored on a line bottom at
    /// y=124, offset by `@dist`/`@dir`'s own (-7.18, -19.73) px.
    ///
    /// Three points pin the whole map. A point ON the anchor line only
    /// translates (its distance from the anchor is zero, so neither the
    /// scale nor the shear can move it). A point 50px ABOVE the anchor --
    /// roughly this title's cap height -- must come back 30% as far above
    /// it, and must shift RIGHT, because `tan(-30deg)` times a negative
    /// (upward) distance is positive. And the shear must read the
    /// UNSCALED distance: 50px gives `0.57735 * 50 = 28.87`, where reading
    /// the scaled 15px would give only 8.66. That difference is exactly
    /// what the fit against PowerPoint's own render settled.
    #[test]
    fn shadow_skew_path_flattens_and_shears_about_the_anchor_line() {
        let anchor_y = 124.0_f32;
        let (sy, tan_kx) = (0.30_f32, (-30.0_f64).to_radians().tan() as f32);
        let (dx, dy) = (-7.182_f32, -19.734_f32);
        let path = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(100.0, anchor_y),
                GlyphPathCommand::LineTo(100.0, anchor_y - 50.0),
                GlyphPathCommand::Close,
            ],
        };
        let out = shadow_skew_path(&path, anchor_y, sy, tan_kx, dx, dy);
        let GlyphPathCommand::MoveTo(x0, y0) = out.commands[0] else {
            panic!("first command stays a MoveTo");
        };
        assert!(
            (x0 - (100.0 + dx)).abs() < 0.01 && (y0 - (anchor_y + dy)).abs() < 0.01,
            "a point on the anchor line only translates: got ({x0}, {y0})"
        );
        let GlyphPathCommand::LineTo(x1, y1) = out.commands[1] else {
            panic!("second command stays a LineTo");
        };
        assert!(
            (y1 - (anchor_y - 15.0 + dy)).abs() < 0.01,
            "50px above the anchor flattens to 30% = 15px above it: got y={y1}"
        );
        assert!(
            (x1 - (100.0 + 28.8675 + dx)).abs() < 0.02,
            "and shears right by tan(30deg) * the UNSCALED 50px = 28.87, \
             not by the scaled 15px (8.66): got x={x1}"
        );
        assert!(
            matches!(out.commands[2], GlyphPathCommand::Close),
            "Close carries through untouched"
        );
    }

    /// The identity transform is a pure translation -- what every corpus
    /// fixture but one authors, and the case that must not move.
    #[test]
    fn shadow_skew_path_with_identity_scale_and_no_shear_only_translates() {
        let path = GlyphPath {
            commands: vec![GlyphPathCommand::QuadTo(10.0, 20.0, 30.0, 40.0)],
        };
        let out = shadow_skew_path(&path, 100.0, 1.0, 0.0, 3.0, -4.0);
        let GlyphPathCommand::QuadTo(cx, cy, x, y) = out.commands[0] else {
            panic!("stays a QuadTo");
        };
        assert!((cx - 13.0).abs() < 1e-4 && (cy - 16.0).abs() < 1e-4);
        assert!((x - 33.0).abs() < 1e-4 && (y - 36.0).abs() < 1e-4);
    }

    /// `a:fillRect l="-18000" r="-18000"` -- the real
    /// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1
    /// background -- must place the destination quad *outside* the canvas
    /// on both sides: 136% of the canvas width, centred, so the image
    /// stretches across all of it and the pixmap crops the overhang.
    /// Flooring those two values to `0` gave the plain full canvas
    /// instead, i.e. the same photo at 73.5% of its correct width.
    #[test]
    fn bg_fill_rect_quad_lets_a_negative_inset_overflow_the_canvas() {
        let quad = bg_fill_rect_quad(
            960,
            720,
            &BgFillRect {
                l_pct1000: -18_000,
                t_pct1000: 0,
                r_pct1000: -18_000,
                b_pct1000: 0,
            },
        );
        let [(x0, y0), _, (x1, y1), _] = quad.corners;
        assert!((x0 - -172.8).abs() < 0.01, "left edge is off-canvas: {x0}");
        assert!((x1 - 1132.8).abs() < 0.01, "right edge is off-canvas: {x1}");
        assert!(
            ((x1 - x0) - 1305.6).abs() < 0.01,
            "and the span is 1.36x the canvas: {}",
            x1 - x0
        );
        assert!(
            (y0 - 0.0).abs() < 0.01 && (y1 - 720.0).abs() < 0.01,
            "the unauthored vertical axis is untouched: {y0}..{y1}"
        );
    }

    /// Both defensive properties survive the widened clamp: a jointly
    /// degenerate *positive* pair still collapses its axis to a single
    /// point rather than inverting the quad, and an absurd negative is
    /// still bounded rather than demanding an unboundedly large paint.
    #[test]
    fn bg_fill_rect_quad_still_bounds_a_negative_and_never_inverts() {
        let degenerate = bg_fill_rect_quad(
            100,
            100,
            &BgFillRect {
                l_pct1000: 60_000,
                t_pct1000: 0,
                r_pct1000: 60_000,
                b_pct1000: 0,
            },
        );
        let [(x0, _), _, (x1, _), _] = degenerate.corners;
        assert!(x1 >= x0, "never inverted: {x0}..{x1}");
        let extreme = bg_fill_rect_quad(
            100,
            100,
            &BgFillRect {
                l_pct1000: -9_999_999,
                t_pct1000: 0,
                r_pct1000: 0,
                b_pct1000: 0,
            },
        );
        let [(x0, _), _, (x1, _), _] = extreme.corners;
        assert!((x0 - -100.0).abs() < 0.01, "bounded at -100%: {x0}");
        assert!((x1 - 100.0).abs() < 0.01, "right edge unaffected: {x1}");
    }


    #[test]
    fn renders_a_valid_png_with_correct_dimensions() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let png_bytes = render_scene_png(&resolved).expect("render succeeds");
        assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");

        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let reader = decoder.read_info().expect("valid PNG");
        assert_eq!(reader.info().width, 1280);
        assert_eq!(reader.info().height, 720);
        assert_eq!(reader.info().color_type, png::ColorType::Rgba);
        assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    }

    /// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]'s
    /// own direct sibling proof to
    /// [`renders_a_valid_png_with_correct_dimensions`] above: same scene,
    /// same canvas dimensions, decoded via this crate's own already-pinned
    /// [`crate::image::decode_jpeg`] instead of `png::Decoder` -- proves
    /// the new JPEG top-rung entry point is actually wired end to end
    /// (paints through the shared [`paint_scene`], then really encodes),
    /// not just that `encode_jpeg` itself works in isolation (the tests
    /// below cover that).
    #[test]
    fn renders_a_valid_jpeg_with_correct_dimensions() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let jpeg_bytes = render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
            &resolved,
            &[],
            &[],
            &[],
            &[],
            &[],
            SCALE_FX_ONE,
            Rgba8::WHITE,
            &[],
            &[],
            &[],
            &[],
        )
        .expect("render succeeds");
        assert_eq!(&jpeg_bytes[0..2], &[0xFF, 0xD8], "JPEG SOI marker");

        let image =
            crate::image::decode_jpeg(&jpeg_bytes).expect("a real, well-formed JPEG must decode");
        assert_eq!(image.width, 1280);
        assert_eq!(image.height, 720);
    }

    /// A small, non-trivial straight RGBA8 test image: a two-axis
    /// gradient (not a flat color -- exercises real DCT/quantization
    /// across varied coefficients rather than a single, trivially
    /// DC-only-compressed block), alpha always 255 (this pipeline's own
    /// real-world invariant, see
    /// [`render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images`]'s
    /// own doc comment).
    fn gradient_rgba8(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let r = (x * 255 / width.max(1)) as u8;
                let g = (y * 255 / height.max(1)) as u8;
                let b = ((x + y) * 255 / (width + height).max(1)) as u8;
                out.extend_from_slice(&[r, g, b, 255]);
            }
        }
        out
    }

    /// `encode_jpeg`'s own decode-what-we-encode round trip, through this
    /// crate's own already-pinned [`crate::image::decode_jpeg`] (not a
    /// second, independent decoder) -- the same "reuse this workspace's
    /// own already-vetted decoder for the round trip" posture
    /// `image.rs`'s own JPEG-decode tests establish for their PNG
    /// counterpart. Approximate, not byte-exact, since JPEG is lossy:
    /// average per-channel difference must stay small at
    /// [`JPEG_QUALITY`]'s fixed setting.
    #[test]
    fn encode_jpeg_round_trips_through_the_already_pinned_jpeg_decoder() {
        let (w, h) = (48u32, 32u32);
        let original = gradient_rgba8(w, h);
        let jpeg_bytes = encode_jpeg(w, h, &original).expect("encodes");
        assert_eq!(&jpeg_bytes[0..2], &[0xFF, 0xD8], "JPEG SOI marker");
        assert_eq!(
            &jpeg_bytes[jpeg_bytes.len() - 2..],
            [0xFF, 0xD9],
            "JPEG EOI marker"
        );

        let image = crate::image::decode_jpeg(&jpeg_bytes).expect(
            "this crate's own already-pinned JPEG decoder must decode what encode_jpeg wrote",
        );
        assert_eq!(image.width, w);
        assert_eq!(image.height, h);
        assert_eq!(image.premultiplied_rgba.len(), original.len());

        let mut total_diff: i64 = 0;
        let mut n: i64 = 0;
        for (orig, decoded) in original
            .chunks_exact(4)
            .zip(image.premultiplied_rgba.chunks_exact(4))
        {
            for c in 0..3 {
                total_diff += (i64::from(orig[c]) - i64::from(decoded[c])).abs();
                n += 1;
            }
            // Alpha survives the round trip too (JPEG has none of its
            // own; decode_jpeg fabricates a constant 255, matching this
            // pipeline's own always-opaque real output).
            assert_eq!(decoded[3], 255);
        }
        #[allow(clippy::cast_precision_loss)]
        let avg_diff = total_diff as f64 / n as f64;
        assert!(
            avg_diff < 10.0,
            "round-trip average per-channel diff should be small at \
             JPEG_QUALITY=90 on a smooth gradient, got {avg_diff}"
        );
    }

    /// RN-INV-1 at `encode_jpeg`'s own level: identical input, byte-
    /// identical output. Odd (non-8-aligned) dimensions deliberately, so
    /// this also exercises MCU-boundary padding, not just the aligned
    /// case [`renders_a_valid_jpeg_with_correct_dimensions`] already
    /// covers via a 16:9 canvas.
    #[test]
    fn encode_jpeg_is_deterministic_across_repeated_encodes_of_the_same_input() {
        let (w, h) = (33u32, 17u32);
        let rgba = gradient_rgba8(w, h);
        let first = encode_jpeg(w, h, &rgba).expect("encodes");
        let second = encode_jpeg(w, h, &rgba).expect("encodes");
        assert_eq!(
            first, second,
            "RN-INV-1: encoding identical input twice must produce byte-identical output"
        );
    }

    /// The "fixed settings, no stray metadata" contract `encode_jpeg`'s
    /// own doc comment states: exactly one APP0 (JFIF) segment, no COM
    /// marker, no other APPn segment anywhere in the stream.
    #[test]
    fn encode_jpeg_carries_exactly_one_app0_segment_and_no_comment_marker() {
        let (w, h) = (16u32, 16u32);
        let rgba = gradient_rgba8(w, h);
        let jpeg_bytes = encode_jpeg(w, h, &rgba).expect("encodes");

        let mut appn_markers = Vec::new();
        let mut i = 0usize;
        while i + 1 < jpeg_bytes.len() {
            if jpeg_bytes[i] == 0xFF {
                let marker = jpeg_bytes[i + 1];
                assert_ne!(
                    marker, 0xFE,
                    "no COM (comment) marker anywhere in the stream"
                );
                if (0xE0..=0xEF).contains(&marker) {
                    appn_markers.push(marker);
                }
            }
            i += 1;
        }
        assert_eq!(
            appn_markers,
            vec![0xE0],
            "exactly one APP0 (JFIF) segment, no other APPn segment"
        );
    }

    /// `encode_jpeg`'s own dimension ceiling PNG's `encode_png` does not
    /// have: JPEG's frame header carries `u16` width/height fields, so a
    /// canvas exceeding `u16::MAX` on either axis must fail closed
    /// (REL-REQ-5), never panic on the `u16::try_from` conversion.
    #[test]
    fn encode_jpeg_rejects_dimensions_that_overflow_jpegs_own_u16_frame_header() {
        let rgba = vec![0u8; 4]; // never actually read: the dimension check runs first
        assert_eq!(
            encode_jpeg(u32::from(u16::MAX) + 1, 1, &rgba),
            Err(RasterError::InvalidDimensions)
        );
        assert_eq!(
            encode_jpeg(1, u32::from(u16::MAX) + 1, &rgba),
            Err(RasterError::InvalidDimensions)
        );
    }

    /// App K B.52's own worked example: scale "1.5" on the 16:9 default
    /// slide size maps to a 1920x1080 canvas exactly (not 1280x720 scaled
    /// by rounding drift) — proves the scale reaches the *canvas*
    /// dimensions, not just shape coordinates.
    #[test]
    fn renders_at_the_requested_render_scale() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let png_bytes = render_scene_png_with_fills_kinds_strokes_and_scale(
            &resolved,
            &[],
            &[],
            &[],
            98_304, // 1.5
        )
        .expect("render succeeds");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let reader = decoder.read_info().expect("valid PNG");
        assert_eq!(reader.info().width, 1920);
        assert_eq!(reader.info().height, 1080);
    }

    /// [`LineEndArrows`] reaches the backend through [`paint_scene`]'s new
    /// `line_ends` parameter and paints a real filled-triangle arrowhead,
    /// not just "the PNG bytes differ somewhere" -- a horizontal
    /// `straightConnector1`-style connector (`cy = 0`, so the shape's own
    /// degenerate quad is already just the line itself, `xenon-layout::
    /// scene`'s own doc comment) with `tail: true`/`head: false` must
    /// paint extra black pixels near its own tail end, well outside the
    /// plain 4px-wide stroke band, while the head end (no arrow marked)
    /// and the line's own interior stay exactly as a plain stroke would
    /// have left them.
    #[test]
    fn line_ends_paints_a_triangle_arrowhead_only_at_the_marked_endpoint() {
        use crate::backend::LineEndArrows;
        use crate::image::decode_png;

        // A 200px-long horizontal connector from (100, 100) to (300, 100)
        // at scale 1.0 (9525 EMU/px), 4px resolved stroke width.
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("cxn#1", (952_500, 952_500), (1_905_000, 0))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let strokes = [(ObjectId::from_key("cxn#1"), Rgba8::BLACK)];
        let widths = [(ObjectId::from_key("cxn#1"), 38_100)]; // 4px
        let line_ends = [(
            ObjectId::from_key("cxn#1"),
            LineEndArrows {
                head: false,
                tail: true,
            },
        )];

        let render = |line_ends: &[(ObjectId, LineEndArrows)]| {
            let bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
                &resolved, &[], &[], &strokes, &widths, &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[],
                &[], &[], &[], None, None, None, None, None, line_ends,
            )
            .expect("render succeeds");
            decode_png(&bytes).expect("valid PNG")
        };
        let plain = render(&[]);
        let arrowed = render(&line_ends);
        assert_ne!(
            plain.premultiplied_rgba, arrowed.premultiplied_rgba,
            "a marked line_ends entry must change the painted pixels"
        );

        let px = |img: &crate::backend::ImagePaint, x: u32, y: u32| -> [u8; 4] {
            let i = ((y * img.width + x) * 4) as usize;
            [
                img.premultiplied_rgba[i],
                img.premultiplied_rgba[i + 1],
                img.premultiplied_rgba[i + 2],
                img.premultiplied_rgba[i + 3],
            ]
        };
        // Well inside the tail arrowhead's own triangle (base near x=286,
        // half-width 6px around y=100) but outside the plain stroke's own
        // ~[98,102] band -- painted only because of the arrowhead.
        assert_eq!(
            px(&plain, 288, 96),
            [255, 255, 255, 255],
            "a plain stroke alone must not reach 6px off the centerline"
        );
        assert_eq!(
            px(&arrowed, 288, 96),
            [0, 0, 0, 255],
            "the tail arrowhead's own triangle must paint here"
        );
        // The mirrored position at the *head* end (no arrow marked) must
        // stay unpainted in both renders -- proves the arrowhead is
        // scoped to the one marked end, not both.
        assert_eq!(
            px(&plain, 112, 96),
            [255, 255, 255, 255],
            "sanity: unpainted without any arrowhead"
        );
        assert_eq!(
            px(&arrowed, 112, 96),
            [255, 255, 255, 255],
            "head end has no arrow marked -- must stay unpainted"
        );
        // The line's own interior, far from either end, is unaffected.
        assert_eq!(
            px(&plain, 200, 100),
            px(&arrowed, 200, 100),
            "the line's own interior must render identically either way"
        );
    }

    /// The confirmed bug (`Test_Examples/pptx/lo_oox_curvedConnectors.pptx`
    /// slide1's `curvedConnector3`/`curvedConnector5` tail arrows): the
    /// `PathKind::CurvedConnector2/3/4/5` arm used to orient its arrowhead
    /// along the straight `quad.corners[0]`-to-`quad.corners[2]` diagonal
    /// (the same approximation the genuinely-straight `PathKind::Rect` arm
    /// uses), not the curve's own tangent at its terminal point -- visibly
    /// wrong whenever the curve's own tangent differs from that diagonal,
    /// which it does here by construction.
    ///
    /// A `CurvedConnector3 { adj1: 50_000 }` (the preset's own documented
    /// default) shape, 200x100px unrotated (off `(100,100)`, ext
    /// `(200,100)`, matching this module's own `shape` test helper's px-
    /// per-EMU convention), 4px stroke, both ends marked: hand-derived from
    /// [`crate::scene::PathKind::curve_points`]'s own documented formula
    /// (`x2=100,x1=50,x3=150` at this `w=200,h=100`) and this module's own
    /// [`quad_ellipse_transform`]-equivalent local-to-device map, this
    /// shape's *true* end tangents are exactly horizontal at both ends
    /// (head: local `p0=(0,0)` to control `(50,0)`, same device `y`; tail:
    /// local control `(150,100)` to end `(200,100)`, same device `y`) --
    /// unlike the old diagonal approximation (`(100,100)` to `(300,200)`,
    /// a visibly non-horizontal ~26.57-degree direction). The four sample
    /// points below (each >=3.7 device-px from every relevant triangle
    /// edge and >=3.8px from the curve's own stroked centerline, so
    /// tiny_skia's own edge antialiasing cannot blur the assertion either
    /// way -- exact values independently computed and margin-checked, not
    /// guessed) distinguish the two orientations directly: two sit only
    /// inside the *correct* horizontal-tangent triangle (must paint), two
    /// sit only inside the *old, wrong* diagonal triangle the pre-fix code
    /// would have produced (must stay unpainted post-fix).
    #[test]
    fn curved_connector_arrowhead_follows_the_curves_own_tangent_not_the_corner_diagonal() {
        use crate::backend::LineEndArrows;
        use crate::image::decode_png;

        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("cxn#1", (952_500, 952_500), (1_905_000, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let id = ObjectId::from_key("cxn#1");
        let kinds = [(id, PathKind::CurvedConnector3 { adj1: 50_000 })];
        let strokes = [(id, Rgba8::BLACK)];
        let widths = [(id, 38_100)]; // 4px
        let line_ends = [(
            id,
            LineEndArrows {
                head: true,
                tail: true,
            },
        )];

        let bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
            &resolved, &[], &kinds, &strokes, &widths, &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[],
            &[], &[], &[], None, None, None, None, None, &line_ends,
        )
        .expect("render succeeds");
        let img = decode_png(&bytes).expect("valid PNG");

        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * img.width + x) * 4) as usize;
            [
                img.premultiplied_rgba[i],
                img.premultiplied_rgba[i + 1],
                img.premultiplied_rgba[i + 2],
                img.premultiplied_rgba[i + 3],
            ]
        };
        const BLACK: [u8; 4] = [0, 0, 0, 255];
        const WHITE: [u8; 4] = [255, 255, 255, 255];

        assert_eq!(
            px(284, 203),
            BLACK,
            "tail arrowhead: must paint inside the curve's true (horizontal-\
             tangent) triangle"
        );
        assert_eq!(
            px(287, 190),
            WHITE,
            "tail arrowhead: must NOT paint here -- inside only the old, \
             wrong diagonal-approximation triangle, well clear of both the \
             correct triangle and the curve's own stroked centerline"
        );
        assert_eq!(
            px(116, 97),
            BLACK,
            "head arrowhead: must paint inside the curve's true (horizontal-\
             tangent) triangle"
        );
        assert_eq!(
            px(113, 110),
            WHITE,
            "head arrowhead: must NOT paint here -- inside only the old, \
             wrong diagonal-approximation triangle, well clear of both the \
             correct triangle and the curve's own stroked centerline"
        );
    }

    #[test]
    fn rendering_twice_is_byte_identical() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![
                shape("a#1", (914_400, 914_400), (1_828_800, 914_400)),
                shape("a#2", (2_000_000, 2_000_000), (500_000, 500_000)),
            ],
            notes: vec![],
            child_space_scales: vec![],
        };
        let first = render_scene_png(&resolved).expect("render 1");
        let second = render_scene_png(&resolved).expect("render 2");
        assert_eq!(
            first, second,
            "RN-INV-1: identical input must render byte-identical PNG"
        );
    }

    #[test]
    fn invalid_dimensions_are_rejected_not_panicked() {
        let resolved = ResolvedScene {
            slide_w_emu: 0,
            slide_h_emu: 6_858_000,
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        assert_eq!(
            render_scene_png(&resolved),
            Err(RasterError::InvalidDimensions)
        );
    }

    /// The gap this run closes, through the exact live entry point
    /// `xenon_core::render::render_slide_png_with_theme` calls
    /// (`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_
    /// background_gradients_glyph_runs_and_images` -> this function's own
    /// `render_scene_png_core`): a `p:sldSz` resolving to a valid (not
    /// zero/negative/`u32`-overflowing) but wildly oversized canvas
    /// reached zero ceiling before this run — `InvalidDimensions` never
    /// fires here (20000/720 are perfectly valid `u32`s), so nothing
    /// stood between a hostile slide size and `TinySkiaBackend::begin`'s
    /// real `Pixmap::new(20000, 720)` allocation attempt. 20000x720's
    /// *area* (14.4M px) is nowhere near `MAX_RENDER_AREA_PX` (268.4M) —
    /// this fixture is caught only by the per-edge half of
    /// `check_pixel_cap`, which is the point: an area-only guard would
    /// have let it straight through.
    #[test]
    fn oversized_canvas_is_rejected_at_the_pixel_cap_before_any_allocation() {
        let resolved = ResolvedScene {
            slide_w_emu: 20_000 * xenon_layout::math::EMU_PER_PX_AT_SCALE_1, // 20000px
            slide_h_emu: 720 * xenon_layout::math::EMU_PER_PX_AT_SCALE_1,    // 720px
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        assert_eq!(render_scene_png(&resolved), Err(RasterError::PixelCap));
    }

    #[test]
    fn resolved_background_paints_the_canvas_base_layer_instead_of_white() {
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        let navy = Rgba8 {
            r: 0,
            g: 0,
            b: 128,
            a: 255,
        };
        let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_scale_and_background(
            &resolved,
            &[],
            &[],
            &[],
            &[],
            SCALE_FX_ONE,
            navy,
        )
        .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        assert_eq!(
            &buf[0..4],
            &[0, 0, 128, 255],
            "an empty scene's corner pixel must be the resolved background, not white"
        );
    }

    /// A resolved [`StrokeStyle`] reaches the backend without crashing
    /// and produces a valid, non-blank render -- the precise cap/join
    /// mapping itself is checked directly against `tiny_skia::Stroke` in
    /// `backend.rs`'s own `sk_stroke_maps_cap_and_join_with_a_fixed_
    /// miter_limit` test (a pixel-level check can't easily discriminate
    /// join kinds on this crate's shapes, which are always parallelogram
    /// quads with 90-degree corners — no acute angle or open path to
    /// show the visible difference on).
    #[test]
    fn resolved_stroke_style_reaches_the_backend_and_still_renders() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (190_500, 190_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let round_join = [(
            id,
            StrokeStyle {
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: DashPattern::Solid,
                subpixel_position: false,
            },
        )];
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_and_background(
                &resolved,
                &[],
                &[],
                &[(id, Rgba8::BLACK)], // a resolved color -- absent, this shape paints nothing
                &[(id, 76_200)],       // 8px width, wide enough for a join to matter
                &round_join,
                SCALE_FX_ONE,
                Rgba8::WHITE,
            )
            .expect("renders with a resolved stroke style");
        assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        assert!(
            buf.chunks_exact(4).any(|p| p != [255, 255, 255, 255]),
            "the styled stroke must still paint something"
        );
    }

    /// A resolved [`LinearGradient`] reaches the backend, through the
    /// real public entry point, and paints a genuine left-to-right color
    /// transition — not a flat average, not a crash, and not silently
    /// ignored in favor of `fills` (empty here, proving `gradients` alone
    /// drives the paint). The precise axis/stop-mapping math itself is
    /// checked directly in `backend.rs`'s own gradient tests; this test
    /// is the end-to-end wiring proof through
    /// `render_scene_png_with_fills_kinds_strokes_widths_styles_scale_
    /// background_and_gradients` specifically.
    #[test]
    fn resolved_gradient_reaches_the_backend_and_paints_a_real_transition() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (381_000, 190_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let gradient = LinearGradient {
            stops: vec![
                (
                    0,
                    Rgba8 {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                ),
                (
                    100_000,
                    Rgba8 {
                        r: 255,
                        g: 255,
                        b: 255,
                        a: 255,
                    },
                ),
            ]
            .into_iter()
            .map(|(pos, color)| crate::backend::GradientStop { pos, color })
            .collect(),
            angle_60000ths: 0,
            scaled: false,
        };
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_and_gradients(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[(id, gradient)],
            )
            .expect("renders with a resolved gradient");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        let info = reader.next_frame(&mut buf).expect("decode frame");
        let width = info.width;
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * width + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        let left = px(1, 10);
        let right = px(38, 10);
        assert!(
            left[0] < right[0],
            "left({left:?}) must be darker than right({right:?}) — a real gradient, \
             not a flat fill"
        );
    }

    /// Round 8's one *measured* constant, pinned against its own source
    /// of truth. `smileyFace`'s eye sub-path declares ECMA-376's
    /// `ST_PathFillMode` value `darkenLess`, for which the standard
    /// supplies no numeric factor at all (see
    /// [`SMILEY_EYE_DARKEN_LESS_SHADE`]'s doc comment). The numbers below
    /// come from a real PowerPoint 16.0 COM-automation export of
    /// `Test_Examples/pptx/lo_oox_ThemeShapesReference.pptx` slide 1,
    /// whose "Smiley Face 4" fills with plain `accent1` = `#A5B592`
    /// `(165, 181, 146)` and whose eyes PowerPoint paints `#859275`
    /// `(133, 146, 117)`. A 1/255 tolerance absorbs the last-bit rounding
    /// of this engine's own pinned linear-sRGB LUT versus the reference
    /// implementation -- it is not slack for a wrong constant: the
    /// neighbouring shade values (`60000`, `65000`) miss by 2-3 counts
    /// per channel and would fail this.
    /// The four shading tiers against the exact colours PowerPoint 16.0
    /// paints on `lo_sd_tdf114848.pptx` slide 6's "Bevel 15", whose face
    /// is `#C0504D`. These are the numbers `path_shade_fill`'s own doc
    /// comment derives, transcribed here as the measured oracle — so a
    /// later change to the factors has to argue with a real export
    /// rather than with a formula.
    #[test]
    fn path_shade_tiers_match_the_real_powerpoint_exports_measured_bevel_faces() {
        let face = Rgba8 {
            r: 192,
            g: 80,
            b: 77,
            a: 255,
        };
        // Measured, block-averaged over flat 5x5 interior samples.
        for (tier, want, tol) in [
            (PathShadeTier::Lighten, (217_u8, 150_u8, 148_u8), 1_i32),
            (PathShadeTier::LightenLess, (204, 114, 112), 1),
            (PathShadeTier::DarkenLess, (154, 64, 62), 1),
            (PathShadeTier::Darken, (115, 48, 46), 1),
        ] {
            let got = path_shade_fill(face, tier);
            for (ch, (g, w)) in [(got.r, want.0), (got.g, want.1), (got.b, want.2)]
                .into_iter()
                .enumerate()
            {
                assert!(
                    (i32::from(g) - i32::from(w)).abs() <= tol,
                    "{tier:?} channel {ch}: got {g}, PowerPoint paints {w}"
                );
            }
            assert_eq!(got.a, 255, "{tier:?} must not touch alpha");
        }
        assert_eq!(
            path_shade_fill(face, PathShadeTier::Norm),
            face,
            "Norm is the identity"
        );
    }

    /// Shading must never change coverage — the trap `smiley_eye_fill`
    /// already records, re-checked for the general resolver because a
    /// semi-transparent bevel silently going opaque is easy to miss.
    #[test]
    fn path_shade_tiers_carry_alpha_through_untouched() {
        let translucent = Rgba8 {
            r: 200,
            g: 100,
            b: 50,
            a: 96,
        };
        for tier in [
            PathShadeTier::Lighten,
            PathShadeTier::LightenLess,
            PathShadeTier::DarkenLess,
            PathShadeTier::Darken,
            PathShadeTier::Norm,
        ] {
            assert_eq!(path_shade_fill(translucent, tier).a, 96, "{tier:?}");
        }
    }

    /// The tiers must be strictly ordered light-to-dark on every channel,
    /// which is the property that makes the bevel read as lit from one
    /// side. Cheap, and it catches a swapped pair of constants that the
    /// per-colour assertions above would still pass if both were wrong
    /// in the same direction.
    #[test]
    fn path_shade_tiers_are_monotonic_from_lighten_to_darken() {
        let base = Rgba8 {
            r: 130,
            g: 90,
            b: 200,
            a: 255,
        };
        let seq = [
            PathShadeTier::Lighten,
            PathShadeTier::LightenLess,
            PathShadeTier::Norm,
            PathShadeTier::DarkenLess,
            PathShadeTier::Darken,
        ]
        .map(|t| path_shade_fill(base, t));
        for w in seq.windows(2) {
            assert!(
                w[0].r > w[1].r && w[0].g > w[1].g && w[0].b > w[1].b,
                "tiers must decrease monotonically: {:?} then {:?}",
                w[0],
                w[1]
            );
        }
    }

    #[test]
    fn smiley_eye_fill_matches_the_real_powerpoint_exports_own_measured_eye_color() {
        let face = Rgba8 {
            r: 165,
            g: 181,
            b: 146,
            a: 255,
        };
        let eye = smiley_eye_fill(face);
        for (got, want, ch) in [(eye.r, 133u8, 'r'), (eye.g, 146, 'g'), (eye.b, 117, 'b')] {
            assert!(
                u16::from(got).abs_diff(u16::from(want)) <= 1,
                "eye channel {ch}: engine gave {got}, real PowerPoint \
                 export measured {want}"
            );
        }
        assert!(
            eye.r < face.r && eye.g < face.g && eye.b < face.b,
            "`darkenLess` must darken every channel: {eye:?} vs {face:?}"
        );
    }

    /// A shade never touches coverage, so a semi-transparent smiley's
    /// eyes must stay exactly as transparent as its face -- guarding the
    /// one thing `apply_color_transforms` would otherwise reset (it
    /// reports the opaque default when no alpha op is in the chain).
    #[test]
    fn smiley_eye_fill_preserves_the_fills_own_alpha() {
        let translucent = Rgba8 {
            r: 200,
            g: 100,
            b: 50,
            a: 77,
        };
        assert_eq!(smiley_eye_fill(translucent).a, 77);
        // Pure black has nothing left to darken: the op must be a no-op
        // there rather than underflowing.
        let black = Rgba8 {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        };
        assert_eq!(smiley_eye_fill(black), black);
    }

    /// `local_rect_quad` maps a local-frame sub-rectangle through the
    /// shape's own quad -- including a genuinely rotated one (RN-REQ-16).
    /// A 90-degree-rotated square quad must send the local frame's own
    /// top-left sub-box to the *device* top-right region, which is
    /// exactly what keeps a rotated smiley's eyes on its face.
    #[test]
    fn local_rect_quad_follows_a_rotated_quad_rather_than_an_axis_aligned_box() {
        // Unrotated 100x100 box at the origin: corners TL, TR, BR, BL.
        let upright = QuadPath {
            corners: [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)],
        };
        // The local frame's whole extent maps back to the whole quad.
        let full = local_rect_quad(&upright, [-1.0, -1.0, 1.0, 1.0]);
        for (got, want) in full.corners.iter().zip(upright.corners.iter()) {
            assert!((got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 1e-3);
        }
        // The upper-left local quarter maps to device x,y in [0,50].
        let quarter = local_rect_quad(&upright, [-1.0, -1.0, 0.0, 0.0]);
        assert!((quarter.corners[0].0).abs() < 1e-3 && (quarter.corners[0].1).abs() < 1e-3);
        assert!(
            (quarter.corners[2].0 - 50.0).abs() < 1e-3
                && (quarter.corners[2].1 - 50.0).abs() < 1e-3
        );
        // Same quad rotated 90 degrees clockwise about its center: the
        // local frame's top-left corner now lives at device (100, 0).
        let rotated = QuadPath {
            corners: [(100.0, 0.0), (100.0, 100.0), (0.0, 100.0), (0.0, 0.0)],
        };
        let rotated_quarter = local_rect_quad(&rotated, [-1.0, -1.0, 0.0, 0.0]);
        assert!(
            (rotated_quarter.corners[0].0 - 100.0).abs() < 1e-3
                && (rotated_quarter.corners[0].1).abs() < 1e-3,
            "a rotated shape's own sub-rectangle must rotate with it, \
             not stay axis-aligned: {:?}",
            rotated_quarter.corners
        );
    }

    /// The whole-pipeline discriminating test: a filled shape marked
    /// `PathKind::Ellipse` must leave its bounding box's corner pixel
    /// white (filled by neither the ellipse nor the background-only
    /// case), while the same shape through the plain
    /// `render_scene_png_with_fills` path (always rect) paints that
    /// corner.
    #[test]
    fn ellipse_kind_leaves_the_bounding_box_corner_unpainted() {
        use crate::scene::PathKind;

        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (190_500, 190_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let fills = [(id, Rgba8::BLACK)];

        let rect_png = render_scene_png_with_fills(&resolved, &fills).expect("renders");
        let ellipse_png =
            render_scene_png_with_fills_and_kinds(&resolved, &fills, &[(id, PathKind::Ellipse)])
                .expect("renders");
        let diamond_png =
            render_scene_png_with_fills_and_kinds(&resolved, &fills, &[(id, PathKind::Diamond)])
                .expect("renders");

        let corner_pixel = |png_bytes: &[u8]| -> [u8; 4] {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            [buf[0], buf[1], buf[2], buf[3]]
        };
        // The 20x20 shape's own center pixel (10, 10) -- distinct from
        // `corner_pixel` so a bug that painted *nothing at all* for a new
        // `PathKind` (leaving the corner correctly white by coincidence,
        // not by actually painting a diamond) still gets caught: it
        // would leave this pixel wrongly white too, instead of painted.
        let center_pixel = |png_bytes: &[u8]| -> [u8; 4] {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let width = reader.info().width;
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            let i = ((10 * width + 10) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        assert_eq!(
            corner_pixel(&rect_png),
            [0, 0, 0, 255],
            "the rect path fills all the way to the corner"
        );
        assert_eq!(
            corner_pixel(&ellipse_png),
            [255, 255, 255, 255],
            "the ellipse path leaves the corner outside the inscribed ellipse"
        );
        assert_eq!(
            corner_pixel(&diamond_png),
            [255, 255, 255, 255],
            "the diamond path leaves the corner outside the inscribed rhombus"
        );
        assert_eq!(
            center_pixel(&diamond_png),
            [0, 0, 0, 255],
            "the diamond's own center must actually be painted, not just \
             leave the corner unpainted by painting nothing at all"
        );
    }

    /// A shape absent from `strokes` must paint no outline at all (no
    /// fabricated default), while a shape with a real resolved stroke
    /// color paints its outline in exactly that color — sampled on the
    /// top edge (never on a fill, since this shape has none), so the only
    /// way the pixel can be non-white is a painted stroke.
    #[test]
    fn shape_absent_from_strokes_paints_no_outline_but_a_resolved_stroke_color_paints_one() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (190_500, 190_500))],
            notes: vec![],
            child_space_scales: vec![],
        };

        let no_stroke_png = render_scene_png_with_fills_and_kinds(&resolved, &[], &[])
            .expect("renders with no resolved stroke");
        let red = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let red_stroke = [(id, red)];
        let red_png =
            render_scene_png_with_fills_kinds_and_strokes(&resolved, &[], &[], &red_stroke)
                .expect("renders with a resolved red stroke");

        let top_edge_pixel = |png_bytes: &[u8]| -> [u8; 4] {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            // Row 0 (the top edge), column 10 -- safely inside the
            // shape's horizontal span, away from corner AA.
            let idx = 10 * 4;
            [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
        };

        let no_stroke_px = top_edge_pixel(&no_stroke_png);
        let red_px = top_edge_pixel(&red_png);
        assert_eq!(
            no_stroke_px,
            [255, 255, 255, 255],
            "a shape absent from `strokes` must leave the canvas at the untouched \
             background color -- no fabricated outline, got {no_stroke_px:?}"
        );
        assert!(
            red_px[0] > red_px[1] && red_px[0] > red_px[2],
            "a resolved red stroke entry must tint the outline red, got {red_px:?}"
        );
        assert_ne!(
            no_stroke_px, red_px,
            "the resolved stroke color must actually change the painted pixel"
        );
    }

    /// A resolved stroke *width* must actually change how many pixels
    /// darken, not just the default flat hairline regardless of `a:ln@w`
    /// -- a backend-agnostic count comparison (more dark pixels for a
    /// wider stroke), robust to tiny-skia's exact AA coverage values. Both
    /// renders resolve the same real stroke *color* (a shape absent from
    /// `strokes` paints nothing at all, color and width alike, so a real
    /// color is the precondition for width to have anything to measure);
    /// only `widths` differs between them.
    #[test]
    fn resolved_stroke_width_darkens_more_pixels_than_the_default_hairline() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 476_250,                                             // 50px
            slide_h_emu: 476_250,                                             // 50px
            shapes: vec![shape("a#1", (95_250, 95_250), (285_750, 285_750))], // 10..40px box
            notes: vec![],
            child_space_scales: vec![],
        };
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };

        let stroke = [(id, Rgba8::BLACK)];
        let default_png =
            render_scene_png_with_fills_kinds_and_strokes(&resolved, &[], &[], &stroke)
                .expect("renders with a resolved color but the default hairline width");
        // 8px worth of EMU at scale 1.0 (8 * 9525).
        let wide = [(id, 76_200i64)];
        let wide_png = render_scene_png_with_fills_kinds_strokes_widths_and_scale(
            &resolved,
            &[],
            &[],
            &stroke,
            &wide,
            SCALE_FX_ONE,
        )
        .expect("renders with a resolved 8px stroke width");

        let default_dark = count_dark(&default_png);
        let wide_dark = count_dark(&wide_png);
        assert!(
            wide_dark > default_dark * 2,
            "an 8px resolved width must darken substantially more pixels than the \
             default ~1px hairline: default={default_dark} wide={wide_dark}"
        );
    }

    /// The flat hairline default itself scales with `k` -- the previous
    /// run's documented gap ("the hairline doesn't scale") closed by this
    /// run's change to route the default through `emu_to_px_scaled` too.
    /// Both renders resolve the same real stroke color (a shape absent
    /// from `strokes` paints nothing, at any scale, so a real color is
    /// the precondition here); `widths` stays unresolved in both so the
    /// *fallback* hairline width is what is under test.
    #[test]
    fn the_hairline_default_width_itself_scales_with_k() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (95_250, 95_250), (761_400, 761_400))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let stroke = [(id, Rgba8::BLACK)];
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        let scale_1_png = render_scene_png_with_fills_kinds_strokes_widths_and_scale(
            &resolved,
            &[],
            &[],
            &stroke,
            &[],
            SCALE_FX_ONE,
        )
        .expect("renders at scale 1.0");
        let scale_3_png = render_scene_png_with_fills_kinds_strokes_widths_and_scale(
            &resolved,
            &[],
            &[],
            &stroke,
            &[],
            SCALE_FX_ONE * 3,
        )
        .expect("renders at scale 3.0");
        assert!(
            count_dark(&scale_3_png) > count_dark(&scale_1_png) * 2,
            "the default hairline must itself get visibly thicker at a higher render scale"
        );
    }

    /// The whole-pipeline discriminating test for glyph runs, mirroring
    /// [`resolved_gradient_reaches_the_backend_and_paints_a_real_transition`]'s
    /// own posture for gradients: a resolved [`GlyphRunPaint`] reaches
    /// the backend, through the real public entry point, and paints
    /// genuine dark pixels — not a crash, not silently ignored. Uses
    /// Ahem (`font-test-data`, already this crate's own dev-dependency)
    /// rather than the real bundled Carlito font, which `xenon-raster`
    /// cannot depend on (ARCH-REQ-1's layering keeps bundled font
    /// assets in `xenon-core`, one layer above); glyph 0 (`.notdef`) is
    /// used since `crate::glyph`'s own tests already prove it resolves
    /// a real, nonempty outline on Ahem.
    #[test]
    fn glyph_run_paints_real_glyph_pixels_through_the_richest_entry_point() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (952_500, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        let without_glyphs_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                font_test_data::AHEM,
            )
            .expect("renders with no glyph runs");
        let with_glyphs_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run)],
                font_test_data::AHEM,
            )
            .expect("renders with a resolved glyph run");
        // No `strokes`/`fills` are resolved for this shape, so
        // `without_glyphs_png` is genuinely blank (0 dark pixels) -- this
        // compares dark-pixel *counts* anyway, the same "more dark
        // pixels" posture
        // `resolved_stroke_width_darkens_more_pixels_than_the_default_hairline`
        // already uses, rather than hardcoding the exact zero count here.
        assert!(
            count_dark(&with_glyphs_png) > count_dark(&without_glyphs_png),
            "a resolved glyph run must paint real dark pixels: without={} with={}",
            count_dark(&without_glyphs_png),
            count_dark(&with_glyphs_png)
        );
    }

    /// The em-normalized outline this crate paints for a symbol bullet is
    /// owned and measured one layer up (`xenon_core::fonts::
    /// known_symbol_font_bullet_outline`, which ARCH-REQ-1's layering
    /// keeps out of reach here). This local copy of that same arrowhead
    /// exists so the two tests below can exercise the *painting* without
    /// reaching across the layer boundary; it is a fixture, and nothing
    /// about the real mark's correctness is asserted from it.
    const TEST_ARROWHEAD: SymbolBulletOutline = SymbolBulletOutline {
        contours: &[
            &[(174, 0), (1454, 740), (174, 1480), (602, 740)],
            &[(1357, 740), (657, 740), (306, 1348)],
        ],
        advance: 1628,
    };

    #[test]
    fn symbol_bullet_path_scales_by_ppem_and_flips_y_up_onto_the_baseline() {
        let path = symbol_bullet_path_at(&TEST_ARROWHEAD, 2048.0, 10.0, 100.0);
        // One `ppem` of 2048 makes one font unit exactly one device px,
        // so every mapped coordinate is readable by eye: x adds to the
        // pen origin, y SUBTRACTS from the baseline.
        assert_eq!(path.commands[0], GlyphPathCommand::MoveTo(184.0, 100.0));
        assert_eq!(path.commands[1], GlyphPathCommand::LineTo(1464.0, -640.0));
        // Two closed contours, in authored order -- the counter must
        // survive as its own subpath or nonzero winding has nothing to
        // subtract.
        assert_eq!(
            path.commands
                .iter()
                .filter(|c| matches!(c, GlyphPathCommand::MoveTo(..)))
                .count(),
            2,
            "{path:?}"
        );
        assert_eq!(
            path.commands
                .iter()
                .filter(|c| matches!(c, GlyphPathCommand::Close))
                .count(),
            2,
            "{path:?}"
        );
        // Halving `ppem` halves every offset from the origin.
        let half = symbol_bullet_path_at(&TEST_ARROWHEAD, 1024.0, 10.0, 100.0);
        assert_eq!(half.commands[1], GlyphPathCommand::LineTo(737.0, -270.0));
    }

    /// A run carrying a synthesized outline paints that geometry rather
    /// than whatever glyph its font happens to hold at the same id --
    /// the whole point of the mechanism, since no bundled face contains
    /// these marks at all. Checks the three properties that would each
    /// silently produce a wrong-looking bullet on their own: the mark's
    /// aspect ratio, its counter surviving as a real hole, and its ink
    /// bottoming out on the run's own baseline rather than floating.
    #[test]
    fn a_synthesized_symbol_bullet_paints_its_own_geometry_not_a_font_glyph() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (952_500, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let sz_centipt = 4000i32; // 40pt -> ppem 53.33px
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: 0,
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |symbol_bullet| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            symbol_bullet,
            warp: None,
            text_image: None,
            highlight: None,
            baseline_from_line_index: None,
            unhinted_synthetic_bold: false,
        };
        let render = |run: GlyphRunPaint| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run)],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let decode = |png_bytes: &[u8]| -> (usize, Vec<(bool, bool)>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let w = reader.info().width as usize;
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            (
                w,
                buf.chunks_exact(4)
                    .map(|p| (p[0] < 128, p[0] < 255))
                    .collect::<Vec<_>>(),
            )
        };

        let (w, drawn) = decode(&render(run_with(Some(&TEST_ARROWHEAD))));
        let (_, from_font) = decode(&render(run_with(None)));
        assert_ne!(
            drawn, from_font,
            "the outline must replace the font glyph, not sit alongside it"
        );

        let ink: Vec<(usize, usize)> = drawn
            .iter()
            .enumerate()
            .filter(|(_, v)| v.0)
            .map(|(i, _)| (i % w, i / w))
            .collect();
        assert!(!ink.is_empty(), "the mark painted nothing at all");
        let (x0, x1) = (
            ink.iter().map(|p| p.0).min().unwrap(),
            ink.iter().map(|p| p.0).max().unwrap(),
        );
        let (y0, y1) = (
            ink.iter().map(|p| p.1).min().unwrap(),
            ink.iter().map(|p| p.1).max().unwrap(),
        );
        #[allow(clippy::cast_precision_loss)]
        let aspect = (x1 - x0) as f32 / (y1 - y0) as f32;
        assert!(
            (aspect - 0.865).abs() < 0.06,
            "painted aspect {aspect:.3}, authored 1280/1480 = 0.865"
        );
        // The counter: somewhere strictly inside the ink's own bounding
        // box, above its midline, the page must still be white. A hole
        // that filled in (both contours wound the same way) would fail
        // here while every extent above still passed.
        let mid = (y0 + y1) / 2;
        assert!(
            (y0 + 1..mid).any(|y| (x0 + 1..x1).any(|x| !drawn[y * w + x].1)),
            "the lighted upper facet painted solid; it must stay a hole"
        );
        // PowerPoint's own bullet bottoms out ON the text baseline (its
        // ink ends within half a pixel of that line's baseline in
        // ppt_png_multi/poi_aptia_s3.png), which is why the outline's
        // lowest authored y is 0. Here `ppem` rounds to 53px and a first
        // line's baseline sits one ppem below the shape's top, so the
        // mark must end in the pixel row immediately above y=53 and put
        // nothing at all below it.
        //
        // Measured on ANY ink rather than the dark mask used above: the
        // mark's bottom vertex is the apex of a wedge, so the last row or
        // two of it are a sub-pixel sliver that antialiases well below
        // half coverage -- thresholding those away would move the
        // apparent bottom edge up by a pixel or more and make this
        // assertion about the threshold instead of about the geometry.
        let bottom = drawn
            .iter()
            .enumerate()
            .filter(|(_, v)| v.1)
            .map(|(i, _)| i / w)
            .max()
            .expect("the mark painted something");
        assert!(
            (52..=53).contains(&bottom),
            "the mark's ink bottom is at y={bottom}, but this run's baseline is 53: \
             it must rest on that line, neither float above it nor hang below it"
        );
    }

    /// RN-REQ-16 extended to text — the exact gap `docs/PROGRESS.md`'s own
    /// eighty-seventh/eighty-ninth run entries flagged honestly: a
    /// shape's own outline already rotates correctly via `quad_px`'s true
    /// device-space corners, but before this fix a `GlyphRunPaint` used to
    /// paint at a raw axis-aligned `(pen_x, baseline_y)` in device space,
    /// completely ignoring `quad_px`'s own rotation — correct only when
    /// the shape itself carries no rotation at all. A WIDE, SHORT local
    /// box (50x16px) rotated 90 degrees becomes a NARROW, TALL device-
    /// space box (16x50px); the discriminating property this test checks
    /// is that the glyph's own ink lands inside that shape's true rotated
    /// device AABB ([`ResolvedShape::device_aabb`]), not smeared out
    /// along the shape's own un-rotated width — which, for a box this
    /// narrow post-rotation, would land almost the whole glyph *outside*
    /// the rotated AABB. **Proven load-bearing by sabotage-then-revert**:
    /// temporarily restoring the old `origin_x +`/`origin_y +`
    /// device-space pen math this fix replaced makes this exact test fail
    /// both assertions (zero dark pixels inside the AABB; nonzero dark
    /// pixels far outside it) — matching this project's own real-CLI
    /// evidence of a rotated shape's text rendering completely invisible
    /// (`corpus/00_smoke/ascii-text.pptx`, rotated 90 degrees via the
    /// write primitive and rendered through the real `xenon` CLI).
    #[test]
    fn glyph_run_paints_inside_its_own_rotated_shapes_true_device_aabb_not_smeared_axis_aligned() {
        let id = ObjectId::from_key("a#1");
        let off_px = (20i64, 40i64);
        let ext_px = (50i64, 16i64); // wide, short -- before rotation
        let to_emu = |px: i64| px * EMU_PER_PX_AT_SCALE_1;
        let off = (to_emu(off_px.0), to_emu(off_px.1));
        let ext = (to_emu(ext_px.0), to_emu(ext_px.1));
        let rot_60kdeg: i32 = 5_400_000; // 90 degrees clockwise, a:xfrm's own unit
        let transform = Affine2Fx::IDENTITY.compose(&shape_local_transform(
            off.0, off.1, ext.0, ext.1, rot_60kdeg, false, false,
        ));
        let rotated_shape = ResolvedShape {
            id,
            transform,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: i64::from(rot_60kdeg),
            flip_h: false,
            flip_v: false,
        };
        let (min_x_emu, min_y_emu, max_x_emu, max_y_emu) = rotated_shape.device_aabb();
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![rotated_shape],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 1000i32; // 10pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            // Six glyphs, not one: a single glyph's own modest advance
            // (~1 em) can coincidentally still overlap the rotated AABB's
            // own margin even under the old axis-aligned bug (`quad_px[0]`
            // itself sits exactly on the AABB's own corner) -- enough
            // glyphs that the *old* bug's own axis-aligned run of advances
            // travels well clear of the narrow rotated AABB is what
            // actually discriminates the two behaviors (confirmed via this
            // test's own sabotage-then-revert check, not assumed).
            glyphs: vec![glyph; 6],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run)],
                font_test_data::AHEM,
            )
            .expect("renders with a resolved rotated glyph run");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let width = i64::from(reader.info().width);

        // A margin around the true rotated AABB, in px, tolerating
        // ordinary font-metric overshoot (ascenders/descenders/
        // anti-aliasing) -- not a pixel-exact oracle, just enough slack
        // that this test isn't brittle to Ahem's own exact glyph geometry.
        const MARGIN_PX: i64 = 6;
        let min_x = min_x_emu / EMU_PER_PX_AT_SCALE_1 - MARGIN_PX;
        let max_x = max_x_emu / EMU_PER_PX_AT_SCALE_1 + MARGIN_PX;
        let min_y = min_y_emu / EMU_PER_PX_AT_SCALE_1 - MARGIN_PX;
        let max_y = max_y_emu / EMU_PER_PX_AT_SCALE_1 + MARGIN_PX;
        // "Far outside": well past the true rotated AABB's own right edge
        // -- exactly where the old axis-aligned bug would smear six
        // glyphs' worth of ink along the shape's own un-rotated width
        // (roughly 6 * ppem =~ 80px past `quad_px[0]`), not just
        // incidental anti-aliasing right at the AABB's own boundary.
        const FAR_PX: i64 = 20;

        let mut dark_inside_aabb = 0usize;
        let mut dark_far_outside_aabb = 0usize;
        for (i, px) in buf.chunks_exact(4).enumerate() {
            if px[0] == 255 && px[1] == 255 && px[2] == 255 {
                continue; // background (white)
            }
            let i = i as i64;
            let x = i % width;
            let y = i / width;
            if x >= min_x && x <= max_x && y >= min_y && y <= max_y {
                dark_inside_aabb += 1;
            }
            if x > max_x + FAR_PX {
                dark_far_outside_aabb += 1;
            }
        }
        assert!(
            dark_inside_aabb > 0,
            "a rotated shape's own text must paint inside its true rotated device AABB \
             ({min_x}..{max_x}, {min_y}..{max_y}); found none -- the exact symptom of the \
             old axis-aligned-pen-math bug (text rendered completely invisible)"
        );
        assert_eq!(
            dark_far_outside_aabb, 0,
            "a rotated shape's own text must not be smeared far outside its true rotated \
             device AABB along the shape's own un-rotated width axis -- the exact old \
             axis-aligned-pen-math bug"
        );
    }

    /// `GlyphRunPaint::line_index` must actually move the baseline down,
    /// not just be accepted and ignored — proven by comparing two
    /// separate single-line renders (`line_index` 0 vs 2) rather than
    /// asserting an exact pixel row (Ahem's own glyph geometry is an
    /// implementation detail of the font, not this crate's own logic).
    #[test]
    fn glyph_run_line_index_moves_the_baseline_down_not_just_accepted_and_ignored() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0 -- tall enough for 3 lines
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32; // 20pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_at = |line_index: u32| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with_line = |line_index: u32| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_at(line_index))],
                font_test_data::AHEM,
            )
            .expect("renders with a single glyph run")
        };
        // The topmost dark row *strictly inside* the canvas (rows/columns
        // 1..len-1), skipping the shape's own default hairline outline
        // painted along the outermost border -- isolating the glyph's
        // own paint from the unrelated stroke.
        let topmost_interior_dark_row = |png_bytes: &[u8]| -> Option<u32> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            let height = info.height;
            (1..height.saturating_sub(1)).find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        };
        let png_line0 = render_with_line(0);
        let png_line2 = render_with_line(2);
        let top0 = topmost_interior_dark_row(&png_line0)
            .expect("line_index 0 must paint something away from the border stroke");
        let top2 = topmost_interior_dark_row(&png_line2)
            .expect("line_index 2 must paint something away from the border stroke");
        assert!(
            top2 > top0,
            "line_index 2 must paint strictly below line_index 0: top0={top0} top2={top2}"
        );
    }

    /// The horizontal sibling of [`glyph_run_line_index_moves_the_baseline_
    /// down_not_just_accepted_and_ignored`] above, same technique: a
    /// nonzero [`GlyphRunPaint::line_start_offset_emu`] (`xenon_core::
    /// render::apply_paragraph_alignment`'s own resolved `a:pPr@algn`
    /// shift) must actually move painted ink to the right, not merely be
    /// accepted and ignored by [`paint_glyph_run`].
    #[test]
    fn glyph_run_line_start_offset_emu_moves_the_pen_right_not_just_accepted_and_ignored() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32; // 20pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_at = |line_start_offset_emu: i64| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with_offset = |line_start_offset_emu: i64| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_at(line_start_offset_emu))],
                font_test_data::AHEM,
            )
            .expect("renders with a single glyph run")
        };
        // The leftmost dark column *strictly inside* the canvas (rows/
        // columns 1..len-1), skipping the shape's own default hairline
        // outline painted along the outermost border -- isolating the
        // glyph's own paint from the unrelated stroke.
        let leftmost_interior_dark_col = |png_bytes: &[u8]| -> Option<u32> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            let height = info.height;
            (1..width.saturating_sub(1)).find(|&x| {
                (1..height.saturating_sub(1)).any(|y| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        };
        let png_zero = render_with_offset(0);
        let png_shifted = render_with_offset(300_000); // ~31.5px at scale 1.0
        let left0 = leftmost_interior_dark_col(&png_zero)
            .expect("offset 0 must paint something away from the border stroke");
        let left_shifted = leftmost_interior_dark_col(&png_shifted)
            .expect("a shifted offset must still paint something");
        assert!(
            left_shifted > left0,
            "a nonzero line_start_offset_emu must paint strictly to the \
             right of offset 0: left0={left0} left_shifted={left_shifted}"
        );
    }

    /// The gap the previous test alone doesn't close: it only ever
    /// passes **one** `glyph_runs` entry per render call (comparing two
    /// *separate* renders). If `render_scene_png_core`'s own loop were
    /// reverted from `.filter(...)` back to a `.find(...)` that only
    /// paints the first matching entry per shape id, every existing
    /// test in this file would still pass -- silently reintroducing
    /// "only a shape's first paragraph ever paints", the exact
    /// limitation this whole multi-line slice exists to remove. This
    /// test passes **two** entries sharing one `ObjectId` into a
    /// **single** render call and requires both to actually paint.
    #[test]
    fn multiple_glyph_run_entries_sharing_one_shape_id_all_paint_in_a_single_render_call() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0 -- tall enough for 3 lines
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32; // 20pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_at = |line_index: u32| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |entries: &[(ObjectId, GlyphRunPaint)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let dark_at_row = |png_bytes: &[u8], y: u32| -> bool {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            (1..width.saturating_sub(1)).any(|x| {
                let i = ((y * width + x) * 4) as usize;
                buf[i] < 200
            })
        };
        let topmost_interior_dark_row = |png_bytes: &[u8]| -> Option<u32> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            let height = info.height;
            (1..height.saturating_sub(1)).find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        };
        // Ground truth: each line's own row, painted in isolation.
        let top0 = topmost_interior_dark_row(&render_with(&[(id, run_at(0))]))
            .expect("line 0 paints something in isolation");
        let top2 = topmost_interior_dark_row(&render_with(&[(id, run_at(2))]))
            .expect("line 2 paints something in isolation");
        assert!(
            top2 > top0,
            "sanity: distinct rows, same as the sibling test"
        );

        // The real test: BOTH entries, sharing one `ObjectId`, in ONE call.
        let combined = render_with(&[(id, run_at(0)), (id, run_at(2))]);
        assert!(
            dark_at_row(&combined, top0),
            "line 0's own row must still paint when a second entry for the same \
             shape is also present in the same glyph_runs table"
        );
        assert!(
            dark_at_row(&combined, top2),
            "line 2's own row must ALSO paint -- every matching glyph_runs entry \
             must paint, not just the first one found for a given shape id"
        );
    }

    /// RN-INV-1 (identical input -> byte-identical PNG) re-verified with
    /// `glyph_runs` genuinely present -- every other determinism test in
    /// this module (`rendering_twice_is_byte_identical`) renders a
    /// text-free scene, so it cannot catch nondeterminism introduced by
    /// this diff's own new `line_index`-driven float arithmetic
    /// (`paint_glyph_run`'s `(line_index + 1) * ppem`) or by iterating
    /// multiple `glyph_runs` entries per shape.
    #[test]
    fn rendering_twice_with_multiple_glyph_runs_is_byte_identical() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000,
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32;
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_at = |line_index: u32| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let entries = [(id, run_at(0)), (id, run_at(2))];
        let render_once = || {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        assert_eq!(
            render_once(),
            render_once(),
            "RN-INV-1: identical input, including a multi-line glyph_runs table, \
             must render byte-identical PNG bytes"
        );
    }

    /// Multi-run-per-paragraph text (`xenon_core::text::ResolvedTextRun::
    /// run_index` -- real per-run resolution, not a paragraph-first-run-
    /// only simplification) produces several consecutive `GlyphRunPaint`
    /// entries sharing one `line_index`. This proves they paint as one
    /// continuous line: the second entry's own glyphs must start where
    /// the first entry's own pen left off, not reset back to the shape's
    /// own left corner (which would silently repaint on top of the
    /// first, not extend the line). Ground truth: a single glyph run
    /// alone establishes "how far right one run's own box reaches"; two
    /// entries sharing the same `line_index` in one render must reach
    /// strictly further right than that, proving the second entry's pen
    /// really did continue.
    #[test]
    fn consecutive_glyph_run_entries_sharing_one_line_index_continue_the_pen_position_not_overlapping(
    ) {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 2_857_500, // 300px at scale 1.0 -- wide enough for two boxes
            slide_h_emu: 952_500,   // 100px
            shapes: vec![shape("a#1", (0, 0), (2_857_500, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32; // 20pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0, // .notdef -- a real, full-em-box outline on Ahem
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let one_run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |entries: &[(ObjectId, GlyphRunPaint)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let rightmost_interior_dark_column = |png_bytes: &[u8]| -> Option<u32> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            let height = info.height;
            (1..width.saturating_sub(1)).rev().find(|&x| {
                (1..height.saturating_sub(1)).any(|y| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        };

        let single_run_png = render_with(&[(id, one_run.clone())]);
        let right_single = rightmost_interior_dark_column(&single_run_png)
            .expect("a single glyph run must paint something away from the border stroke");

        let two_runs_png = render_with(&[(id, one_run.clone()), (id, one_run.clone())]);
        let right_double = rightmost_interior_dark_column(&two_runs_png)
            .expect("two glyph runs sharing one line must also paint something");

        assert!(
            right_double > right_single,
            "a second GlyphRunPaint entry sharing the first's own line_index \
             must continue painting from the first entry's own final pen \
             position, extending strictly further right than a single entry \
             alone: right_single={right_single} right_double={right_double} \
             (equal would mean the second entry silently repainted on top of \
             the first at the shape's own left corner instead of continuing)"
        );
    }

    /// The sibling case the previous test alone doesn't cover: a
    /// *different* `line_index` immediately after one or more continued
    /// runs must still reset the pen to the shape's own left corner, not
    /// inherit the accumulated pen position from the previous line. Uses
    /// `line_index` 0 and 2 (not 0 and 1) for the same reason
    /// `glyph_run_line_index_moves_the_baseline_down_not_just_accepted_and_ignored`
    /// does: adjacent lines' own full-em glyph boxes can touch at their
    /// shared row boundary, so a two-line gap keeps the two lines'
    /// interior dark rows unambiguous.
    #[test]
    fn a_new_line_index_resets_the_pen_position_even_after_a_prior_continued_run() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 2_857_500, // 300px
            slide_h_emu: 1_905_000, // 200px -- tall enough for three lines
            shapes: vec![shape("a#1", (0, 0), (2_857_500, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32;
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_at = |line_index: u32| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |entries: &[(ObjectId, GlyphRunPaint)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let topmost_interior_dark_row = |png_bytes: &[u8]| -> Option<u32> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            let height = info.height;
            (1..height.saturating_sub(1)).find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        };
        let leftmost_dark_column_in_row = |png_bytes: &[u8], y: u32| -> Option<u32> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let width = info.width;
            (1..width.saturating_sub(1)).find(|&x| {
                let i = ((y * width + x) * 4) as usize;
                buf[i] < 200
            })
        };

        // Ground truth: line 2 painted alone -- its own topmost row and
        // the leftmost dark column on that row.
        let line2_alone = render_with(&[(id, run_at(2))]);
        let line2_top = topmost_interior_dark_row(&line2_alone).expect("line 2 paints alone");
        let line2_left_alone = leftmost_dark_column_in_row(&line2_alone, line2_top)
            .expect("line 2's own topmost row has real ink when painted alone");

        // The real subject: line 0 painted with TWO runs (so its own pen
        // ends up far to the right), immediately followed by a single
        // line-2 entry in the same render call.
        let combined = render_with(&[(id, run_at(0)), (id, run_at(0)), (id, run_at(2))]);
        let combined_left = leftmost_dark_column_in_row(&combined, line2_top)
            .expect("line 2 must still paint in the combined render");

        assert_eq!(
            combined_left, line2_left_alone,
            "a new line_index must reset the pen to the shape's own left \
             corner even immediately after two runs continued a prior line's \
             own pen far to the right: got {combined_left}, expected \
             {line2_left_alone}"
        );
    }

    /// A run's pen walks its glyphs' **exact** EMU advances; it is never
    /// the sum of per-glyph whole-pixel roundings ([`advance_subpx_to_px`],
    /// whose own doc comment carries the `poi_alterman_security.pptx`
    /// slide-1 measurement this test is the unit-level proof of).
    ///
    /// Exaggerated on purpose so the two possible outcomes cannot be
    /// confused: twenty AHEM glyphs at 11pt. An AHEM glyph's advance is
    /// its whole em, so each advance is `1100 * 127 = 139_700` EMU =
    /// 14.6667 device px, which [`emu_to_px_scaled`] rounds UP to 15.
    /// Twenty exact advances reach 293.33px; twenty rounded ones reach
    /// 300px -- 6.67px too far right, in the same direction as the real
    /// file's own drift.
    fn tile_test_image(w: u32, h: u32, tile: Option<ImageTilePx>) -> ImagePaint {
        ImagePaint {
            width: w,
            height: h,
            premultiplied_rgba: [10u8, 20, 30, 255].repeat((w * h) as usize),
            crop: ImageCrop::NONE,
            tile_px: tile,
        }
    }

    /// **A tiled picture on text repeats at whole pixels**, the picture resampled to the period and the phase kept.
    /// `lo_oox_tdf139618_WordArtBitmapFill`'s 94 px / 150 DPI picture is 60.16 px at 96 DPI and PowerPoint repeats it every 60.
    #[test]
    fn a_text_fills_tile_period_snaps_to_whole_pixels_and_its_picture_follows() {
        let subpx_60_16 = (60.16 * SUBPX_UNITS_PER_PX as f64).round() as i64;
        let tile = ImageTilePx {
            w_subpx: subpx_60_16,
            h_subpx: subpx_60_16,
            tx_subpx: 300,
            ty_subpx: -40,
        };
        let out = whole_pixel_text_tile(tile_test_image(94, 94, Some(tile)), (0, 0));
        assert_eq!((out.width, out.height), (60, 60), "the picture is the tile");
        assert_eq!(out.premultiplied_rgba, [10u8, 20, 30, 255].repeat(60 * 60));
        assert_eq!(
            out.tile_px,
            Some(ImageTilePx {
                w_subpx: 60 * SUBPX_UNITS_PER_PX,
                h_subpx: 60 * SUBPX_UNITS_PER_PX,
                tx_subpx: SUBPX_UNITS_PER_PX,
                ty_subpx: -SUBPX_UNITS_PER_PX,
            }),
            "a whole period; the phase's whole pixels stay with the grid (300 -> 1 px, -40 -> -1 px), its fractions go into the pixels"
        );
    }

    /// The period rounds to the NEAREST pixel, half up, on each axis separately, and never to nothing.
    #[test]
    fn a_text_fills_period_rounds_to_the_nearest_pixel_on_each_axis() {
        let at = |w: f64, h: f64| {
            let sub = |v: f64| (v * SUBPX_UNITS_PER_PX as f64).round() as i64;
            let tile = ImageTilePx {
                w_subpx: sub(w),
                h_subpx: sub(h),
                tx_subpx: 0,
                ty_subpx: 0,
            };
            let out = whole_pixel_text_tile(tile_test_image(20, 20, Some(tile)), (0, 0));
            let t = out.tile_px.expect("still tiled");
            (
                t.w_subpx / SUBPX_UNITS_PER_PX,
                t.h_subpx / SUBPX_UNITS_PER_PX,
            )
        };
        assert_eq!(at(60.49, 60.5), (60, 61));
        assert_eq!(at(59.5, 163.84), (60, 164));
        assert_eq!(
            at(0.2, 0.49),
            (1, 1),
            "a period that rounds to nothing is a pixel"
        );
    }

    /// A period that is already whole leaves the picture's bytes alone, and an untiled fill comes back as it went in.
    #[test]
    fn a_whole_period_or_no_tile_leaves_the_picture_untouched() {
        let whole = ImageTilePx {
            w_subpx: 20 * SUBPX_UNITS_PER_PX,
            h_subpx: 20 * SUBPX_UNITS_PER_PX,
            tx_subpx: 0,
            ty_subpx: 0,
        };
        let img = tile_test_image(20, 20, Some(whole));
        assert_eq!(whole_pixel_text_tile(img.clone(), (0, 0)), img);
        let untiled = tile_test_image(20, 20, None);
        assert_eq!(
            whole_pixel_text_tile(untiled.clone(), (-102, -115)),
            untiled
        );
    }

    /// The grid starts at the shape's exact corner: the corner's offset from the whole-pixel quad is added to the authored phase, and its
    /// fraction is in the tile's pixels. A four-pixel tile whose columns are `[0, 100, 200, 100]`, anchored a quarter pixel LEFT of the quad
    /// (`-64` in 1/256 px): the grid begins one pixel left (`tx = -1 px`) and the bitmap is the tile moved three quarters right,
    /// `0.25 * p[m] + 0.75 * p[m - 1]` = `[75, 25, 125, 175]`; checked against the definition (the exact origin is at -0.25, so device pixel `x`
    /// samples the tile at `x + 0.25`, which is `0.75 * p[x] + 0.25 * p[x + 1]`, and the baked tile read at `x + 1` is that).
    #[test]
    fn a_text_fills_grid_starts_at_the_shapes_exact_corner() {
        let columns: Vec<u8> = [0u8, 100, 200, 100]
            .into_iter()
            .flat_map(|v| [v, v, v, 255])
            .collect();
        let img = ImagePaint {
            width: 4,
            height: 1,
            premultiplied_rgba: columns,
            crop: ImageCrop::NONE,
            tile_px: Some(ImageTilePx {
                w_subpx: 4 * SUBPX_UNITS_PER_PX,
                h_subpx: SUBPX_UNITS_PER_PX,
                tx_subpx: 0,
                ty_subpx: 0,
            }),
        };
        let out = whole_pixel_text_tile(img, (-64, 0));
        let t = out.tile_px.expect("tiled");
        assert_eq!((t.tx_subpx, t.ty_subpx), (-SUBPX_UNITS_PER_PX, 0));
        assert_eq!(
            out.premultiplied_rgba
                .iter()
                .step_by(4)
                .copied()
                .collect::<Vec<u8>>(),
            vec![75, 25, 125, 175]
        );
    }

    #[test]
    fn a_runs_pen_sums_exact_emu_advances_not_per_glyph_rounded_pixels() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 3_429_000, // 360px -- room for either outcome
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (3_429_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 1100i32; // 11pt: one em is 14.6667 device px
        let advance_emu =
            xenon_layout::shape::advance_to_emu(i64::from(upem), i64::from(sz_centipt), upem);
        assert_eq!(
            advance_emu, 139_700,
            "an AHEM em at 11pt is 1100 * 127 EMU -- the premise of the \
             arithmetic in this test's own doc comment"
        );
        let run_of = |n: usize| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: (0..n)
                .map(|_| xenon_layout::shape::ShapedGlyphEmu {
                    glyph_id: 0,
                    x_advance: advance_emu,
                    y_advance: 0,
                    x_offset: 0,
                    y_offset: 0,
                })
                .collect(),
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let rightmost_ink_column = |n: usize| -> u32 {
            let png = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_of(n))],
                font_test_data::AHEM,
            )
            .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png.as_slice()));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            let (width, height) = (info.width, info.height);
            (0..width)
                .rev()
                .find(|&x| {
                    (0..height).any(|y| {
                        let i = ((y * width + x) * 4) as usize;
                        buf[i] < 200
                    })
                })
                .expect("an AHEM box must paint something")
        };
        // Measured as a DIFFERENCE between the same glyph's own right
        // edge painted once and painted last of twenty, so the assertion
        // is about the pen alone and carries no assumption about where
        // inside its own advance an AHEM box draws.
        let drift = f64::from(rightmost_ink_column(20)) - f64::from(rightmost_ink_column(1));
        #[allow(clippy::cast_precision_loss)]
        let exact = (advance_emu * 19) as f64 / EMU_PER_PX_AT_SCALE_1 as f64;
        #[allow(clippy::cast_precision_loss)]
        let per_glyph_rounded = (emu_to_px_scaled(advance_emu, SCALE_FX_ONE) * 19) as f64;
        assert!(
            drift < per_glyph_rounded - 3.0,
            "the pen must not accumulate one whole-pixel rounding per \
             glyph: nineteen advances moved the ink {drift} px, the \
             per-glyph-rounded prediction being {per_glyph_rounded} and \
             the exact one {exact:.2}"
        );
        assert!(
            (drift - exact).abs() <= 1.0,
            "the pen must land where the exact EMU total puts it: \
             nineteen advances moved the ink {drift} px against exact \
             {exact:.2} (per-glyph-rounded would be {per_glyph_rounded})"
        );
    }

    /// The real-file bug `paint_glyph_run`'s own doc comment now documents
    /// in full (`Test_Examples/pptx/poi_pptx2svg.pptx` slide1's pangram
    /// paragraph, `sz="2800"` throughout except one `sz="4700"` run): before
    /// this fix, a run sharing a line with an earlier, differently sized
    /// run recomputed its own baseline from its own size, landing on a
    /// visibly different row -- as if it had wrapped to its own line, which
    /// it had not. This proves the fix directly with an exaggerated size
    /// gap (10pt then 60pt) so the two possible outcomes land unambiguously
    /// far apart: a small run followed by a MUCH larger run, both sharing
    /// one `line_index`, must paint the larger run's own glyph so its
    /// bottom sits at the *small* run's own baseline (extending further
    /// above it, not shifting the whole line down).
    #[test]
    fn a_larger_second_run_sharing_one_line_shares_the_first_runs_own_baseline_not_its_own() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 2_857_500, // 300px -- tall enough to show either outcome
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 2_857_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let small_sz_centipt = 1000i32; // 10pt
        let large_sz_centipt = 6000i32; // 60pt -- deliberately much larger
        let glyph_at = |sz_centipt: i32| xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let small_run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 2,
            sz_centipt: small_sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph_at(small_sz_centipt)],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let large_run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 2,
            sz_centipt: large_sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph_at(large_sz_centipt)],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |entries: &[(ObjectId, GlyphRunPaint)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let bottommost_dark_row_in_columns =
            |png_bytes: &[u8], x_start: u32, x_end: u32| -> Option<u32> {
                let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
                let mut reader = decoder.read_info().expect("valid PNG");
                let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
                let info = reader.next_frame(&mut buf).expect("decode frame");
                let width = info.width;
                let height = info.height;
                (1..height.saturating_sub(1)).rev().find(|&y| {
                    (x_start.max(1)..x_end.min(width.saturating_sub(1))).any(|x| {
                        let i = ((y * width + x) * 4) as usize;
                        buf[i] < 200
                    })
                })
            };

        // Ground truth: the small run painted alone at line_index 2 -- its
        // own bottommost interior dark row, near its own baseline.
        let small_alone = render_with(&[(id, small_run.clone())]);
        let small_bottom = bottommost_dark_row_in_columns(&small_alone, 0, 200)
            .expect("the small run must paint something on its own");

        // The real subject: the small run then the large run, sharing
        // line_index 2 in ONE render call -- the large run's own glyph
        // occupies the column range to the right of the small glyph's own
        // advance (the same `emu_to_px_scaled` conversion the production
        // pen-advance code itself uses, not a hand-rolled approximation).
        let small_advance_px = emu_to_px_scaled(small_run.glyphs[0].x_advance, SCALE_FX_ONE);
        let large_column_start = u32::try_from(small_advance_px).unwrap_or(0);
        let combined = render_with(&[(id, small_run.clone()), (id, large_run.clone())]);
        let large_bottom_in_combined =
            bottommost_dark_row_in_columns(&combined, large_column_start, 200)
                .expect("the large run must paint something to the right of the small run");

        assert!(
            large_bottom_in_combined.abs_diff(small_bottom) <= 2,
            "the larger second run must share the small run's own baseline \
             (extending further above it), not recompute its own baseline \
             from its own much bigger size and land on a completely \
             different row: small_bottom={small_bottom} \
             large_bottom_in_combined={large_bottom_in_combined}"
        );
    }

    /// The pre-existing `a:buChar` baseline drift [`GlyphRunPaint::
    /// baseline_from_line_index`]'s own doc comment records, reproduced at
    /// exactly the arithmetic that produced it on `Test_Examples/pptx/
    /// poi_aptia.pptx` slide 3, and pinned here so it cannot come back.
    ///
    /// `xenon_core::render::build_glyph_runs` gives every bullet a
    /// synthetic `line_index` one past its own shape's highest, then used
    /// to solve this module's own `(line_index + 1) * sz_emu +
    /// line_top_offset_emu` baseline formula backwards **in exact EMU** so
    /// the mark would land back on its own paragraph's real baseline. That
    /// solve does not survive this module's own arithmetic, which runs in
    /// *integer device pixels*: at `sz="2000"` a true em is
    /// `254000 / 9525 = 26.667px`, painted at a rounded `27`, so each one
    /// of the nine `line_index` steps between the mark and its own text
    /// contributes a third of a pixel of drift -- a full 3px by the time
    /// the mark paints, unmissable beside the text it is meant to mark,
    /// and growing with the shape's own line count because the synthetic
    /// index does. Naming the line to share a baseline with drops that
    /// multiply entirely, so the mark lands on the line's own *painted*
    /// baseline whatever the scale rounds to.
    ///
    /// **Both halves are asserted**, because sharing the baseline must not
    /// also share the pen -- that is the sideways-shifted-body-text
    /// regression the synthetic `line_index` exists to avoid in the first
    /// place. The mark must land on the referenced line's own baseline
    /// *and* still start from its own `line_start_offset_emu`.
    ///
    /// **The drift the paragraph above describes is no longer
    /// reproducible, and this test records that too.** [`paint_glyph_run`]
    /// steps baselines at a 1/256-px quantum now rather than at a rounded
    /// whole pixel (its own "The em that STEPS baselines" comment), so the
    /// exact-EMU solve and the painter's own multiply are at last
    /// evaluated at comparable precision and cancel. The pre-solved mark
    /// is therefore pinned as an *equality* below -- it is the regression
    /// guard for the whole-pixel step coming back -- and this test's
    /// discriminating half is rebuilt on something that does not depend on
    /// rounding at all: a mark carrying its own later `line_index` with no
    /// solve paints a whole line low, and the reference alone is what
    /// seats it on the text's own painted baseline.
    #[test]
    fn a_baseline_from_line_index_run_shares_that_lines_painted_baseline_but_not_its_pen() {
        const SZ_CENTIPT: i32 = 2000; // 20pt -- a 26.667px em, painted at 27
        const SZ_EMU: i64 = SZ_CENTIPT as i64 * 127;
        // The mark's own synthetic line, and the real line it marks --
        // nine steps apart, exactly as on the real fixture.
        const TEXT_LINE: u32 = 0;
        const MARK_LINE: u32 = 9;
        // 120px, comfortably clear of the reference glyph's own ~27px
        // advance, so "started from its own offset" and "inherited the
        // reference line's own ending pen" cannot be confused.
        const MARK_START_EMU: i64 = 1_143_000;

        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 2_857_500, // 300px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (2_857_500, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(SZ_CENTIPT),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run = |line_index: u32,
                   line_start_offset_emu: i64,
                   line_top_offset_emu: i64,
                   baseline_from_line_index: Option<u32>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index,
            sz_centipt: SZ_CENTIPT,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu,
            line_top_offset_emu,
            baseline_from_line_index,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let text = run(TEXT_LINE, 0, 0, None);
        // Precisely what the old bullet pass produced: the exact-EMU solve
        // of the painter's own formula for this mark's own synthetic line.
        let solved_top_offset_emu =
            (i64::from(TEXT_LINE) + 1) * SZ_EMU - (i64::from(MARK_LINE) + 1) * SZ_EMU;
        let mark = run(
            MARK_LINE,
            MARK_START_EMU,
            solved_top_offset_emu,
            Some(TEXT_LINE),
        );
        let solved_only =
            run(MARK_LINE, MARK_START_EMU, solved_top_offset_emu, None);

        let render_with = |entries: &[(ObjectId, GlyphRunPaint)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let decode = |png_bytes: &[u8]| -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        };
        let bottom_in_columns = |png_bytes: &[u8], x_start: u32, x_end: u32| -> Option<u32> {
            let (width, height, buf) = decode(png_bytes);
            (1..height.saturating_sub(1)).rev().find(|&y| {
                (x_start.max(1)..x_end.min(width.saturating_sub(1)))
                    .any(|x| buf[((y * width + x) * 4) as usize] < 200)
            })
        };
        let leftmost_column = |png_bytes: &[u8]| -> Option<u32> {
            let (width, height, buf) = decode(png_bytes);
            (1..width.saturating_sub(1)).find(|&x| {
                (1..height.saturating_sub(1)).any(|y| buf[((y * width + x) * 4) as usize] < 200)
            })
        };

        // The real line's own painted baseline, measured off its own ink.
        let text_only = render_with(&[(id, text.clone())]);
        let text_bottom = bottom_in_columns(&text_only, 0, 60).expect("the text line paints");

        // The mark, painted alongside it, measured in its OWN columns.
        let with_mark = render_with(&[(id, text.clone()), (id, mark)]);
        let mark_bottom =
            bottom_in_columns(&with_mark, 110, 300).expect("the mark paints in its own columns");

        assert_eq!(
            mark_bottom, text_bottom,
            "a `baseline_from_line_index` mark must paint on the referenced \
             line's own PAINTED baseline: got {mark_bottom}, expected \
             {text_bottom}"
        );

        // The pre-solved control AGREES now, and that is a win rather
        // than a hole. The drift this test was first written to catch came
        // from the painter stepping baselines at a rounded whole pixel;
        // `paint_glyph_run` steps them at a 1/256-px quantum now, so
        // `xenon_core`'s exact-EMU solve finally cancels the painter's own
        // multiply as it was always meant to. Pinned as an equality so the
        // whole-pixel step cannot come back unnoticed.
        let with_solve = render_with(&[(id, text.clone()), (id, solved_only)]);
        let solved_bottom = bottom_in_columns(&with_solve, 110, 300)
            .expect("the unreferenced mark paints in its own columns");
        assert_eq!(
            solved_bottom, text_bottom,
            "the exact-EMU solve must survive the painter's own baseline \
             stepping now that the step is a 1/256-px quantum -- a \
             mismatch means the whole-pixel step is back: \
             solved_bottom={solved_bottom} text_bottom={text_bottom}"
        );

        // The discriminating half, rebuilt on something that does not
        // depend on rounding: the same mark carrying its own later
        // `line_index`, with no solve and no reference, paints a whole
        // line below the text -- and the single difference that pulls it
        // back onto the text's own baseline is the reference itself. That
        // is what makes the assertion above a real statement about
        // `baseline_from_line_index` rather than a restatement of
        // arithmetic that already agreed. One line, not nine: nine
        // 26.667px steps would land the mark past this 200px scene's own
        // bottom edge, painting nothing to measure.
        const NEXT_LINE: u32 = TEXT_LINE + 1;
        let with_unsolved = render_with(&[
            (id, text.clone()),
            (id, run(NEXT_LINE, MARK_START_EMU, 0, None)),
        ]);
        let unsolved_bottom = bottom_in_columns(&with_unsolved, 110, 300)
            .expect("the unreferenced mark paints in its own columns");
        assert!(
            unsolved_bottom > text_bottom,
            "a mark carrying its own later `line_index` and no reference \
             must paint on its own line, below the text: \
             unsolved_bottom={unsolved_bottom} text_bottom={text_bottom}"
        );
        let with_unsolved_ref = render_with(&[
            (id, text.clone()),
            (id, run(NEXT_LINE, MARK_START_EMU, 0, Some(TEXT_LINE))),
        ]);
        let unsolved_ref_bottom = bottom_in_columns(&with_unsolved_ref, 110, 300)
            .expect("the referenced mark paints in its own columns");
        assert_eq!(
            unsolved_ref_bottom, text_bottom,
            "the reference alone must seat that same mark on the text's \
             own painted baseline: got {unsolved_ref_bottom}, expected \
             {text_bottom}"
        );

        // ...and the mark must still start from its own offset, never from
        // the referenced line's own ending pen.
        let text_left = leftmost_column(&text_only).expect("the text line paints");
        let mark_left = leftmost_column(&with_mark).expect("something paints");
        assert_eq!(
            mark_left, text_left,
            "sharing a baseline must not move the referenced line itself"
        );
        let mark_own_left = {
            let (width, height, buf) = decode(&with_mark);
            (110..width.saturating_sub(1))
                .find(|&x| {
                    (1..height.saturating_sub(1))
                        .any(|y| buf[((y * width + x) * 4) as usize] < 200)
                })
                .expect("the mark paints in its own columns")
        };
        // Calibrated against the reference line's own ink rather than
        // against the raw pen position: `text_left` is where this exact
        // glyph's own ink begins for a pen at 0 (Ahem's own left side
        // bearing), so the same glyph drawn from a pen at
        // `MARK_START_EMU` must begin exactly that far right of it.
        let expected_left = u32::try_from(emu_to_px_scaled(MARK_START_EMU, SCALE_FX_ONE))
            .expect("in range")
            + text_left;
        assert!(
            mark_own_left.abs_diff(expected_left) <= 1,
            "the mark must start from its own line_start_offset_emu, not \
             from the referenced line's own ending pen: \
             mark_own_left={mark_own_left} expected_left={expected_left}"
        );
    }

    /// The whole-pipeline discriminating test for gap #2's faux-**bold**
    /// painting (`docs/PROGRESS.md`'s "sixty-second run" detection-only
    /// entry, now wired): [`GlyphRunPaint::bold`] reaching the real
    /// public entry point must paint strictly more ink than the
    /// identical run with `bold: false` -- not merely "doesn't crash",
    /// the same "more dark pixels" discriminating posture
    /// `resolved_stroke_width_darkens_more_pixels_than_the_default_hairline`/
    /// `glyph_run_paints_real_glyph_pixels_through_the_richest_entry_point`
    /// already establish for their own resolved quantities.
    #[test]
    fn glyph_run_bold_paints_strictly_more_ink_than_the_same_run_without_bold() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (952_500, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |bold: bool| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        let render_with = |bold: bool| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(bold))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let plain = count_dark(&render_with(false));
        let bold = count_dark(&render_with(true));
        assert!(plain > 0, "sanity: the plain run must paint real ink");
        assert!(
            bold > plain,
            "GlyphRunPaint::bold must paint strictly more ink than the identical \
             run with bold == false: plain={plain} bold={bold}"
        );
    }

    /// The whole-pipeline discriminating test for the run-level text-
    /// shadow fix (`Test_Examples/pptx/poi_45541_Footer.pptx` slide1's
    /// title/attribution text, previously painted completely flat):
    /// [`GlyphRunPaint::shadow`] reaching the real public entry point
    /// must paint strictly more ink than the identical run with
    /// `shadow: None` -- the same "more dark pixels" discriminating
    /// posture [`glyph_run_bold_paints_strictly_more_ink_than_the_same_run_without_bold`]
    /// already establishes for its own resolved quantity, applied here to
    /// prove [`paint_glyph_shadow`] actually reaches
    /// [`RasterBackend::fill_glyph_path`], not merely that it compiles.
    #[test]
    fn glyph_run_shadow_paints_strictly_more_ink_than_the_same_run_without_a_shadow() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (952_500, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        // A real, non-degenerate shadow -- the exact blurRad/dist/dir
        // triple `Test_Examples/pptx/poi_45541_Footer.pptx` slide1
        // authors, offset far enough (dist=38100 EMU =~ 4px at scale 1.0)
        // that its own ring stack extends visibly past the real glyph's
        // own footprint, not just repainting pixels the real glyph
        // already covers.
        let shadow = ShadowPaint {
            color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            dx_emu: 27_000,
            dy_emu: 27_000,
            blur_emu: 38_100,
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: true,
        };
        let run_with = |shadow: Option<ShadowPaint>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        let render_with = |shadow: Option<ShadowPaint>| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(shadow))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let plain = count_dark(&render_with(None));
        let shadowed = count_dark(&render_with(Some(shadow)));
        assert!(plain > 0, "sanity: the plain run must paint real ink");
        assert!(
            shadowed > plain,
            "GlyphRunPaint::shadow must paint strictly more ink than the identical \
             run with shadow == None: plain={plain} shadowed={shadowed}"
        );
    }

    /// A text reflection (`GlyphRunPaint::reflection`, PowerPoint's `a:reflection` on a run: rule 55 of `docs/PROGRESS.md`) mirrors the glyph about the line's baseline and fades the copy
    /// down a linear alpha ramp. Ahem's glyph is a solid square 0.8 em above the baseline and 0.2 em below it (a 40 px em: rows 8..48, baseline at row 40), so its mirror image
    /// fills rows 32..72, and below the glyph's own last row (48) only the reflection shows: black on white at `255 (1 - alpha)`, alpha = 1 - depth / L with L = 40 px. Nothing is
    /// painted past the mirror image's end (row 72) and the run without a reflection paints nothing below row 48.
    #[test]
    fn glyph_run_reflection_fades_the_mirrored_glyph_below_the_baseline_down_its_ramp() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500, // 100px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (952_500, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 3000i32; // 30pt = a 40px em

        // Ahem's `X` is the solid em box (glyph 0, `.notdef`, is only its frame)
        let solid = {
            use skrifa::MetadataProvider;
            skrifa::FontRef::new(font_test_data::AHEM)
                .expect("Ahem parses")
                .charmap()
                .map('X')
                .expect("Ahem maps X")
                .to_u32()
        };
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: solid,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let reflection = ReflectionPaint {
            blur_emu: 0,
            gap_emu: 0,
            fade_len_emu: 40 * 9525,
            st_alpha_pct1000: 100_000,
            st_pos_pct1000: 0,
            end_alpha_pct1000: 0,
            end_pos_pct1000: 100_000,
            scale_pct1000: 100_000,
        };
        let run_with = |reflection: Option<ReflectionPaint>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let pixels = |reflection: Option<ReflectionPaint>| {
            let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(reflection))],
                font_test_data::AHEM,
            )
            .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let gray = |buf: &[u8], x: usize, y: usize| f32::from(buf[(y * 100 + x) * 4]);
        let plain = pixels(None);
        let mirrored = pixels(Some(reflection));
        assert_eq!(
            gray(&plain, 20, 56),
            255.0,
            "sanity: nothing below the glyph without a reflection"
        );
        // row centres 56.5 and 66.5 are 16.5 and 26.5 px below the baseline: alpha 0.5875 and 0.3375
        for (y, want) in [(56usize, 105.2f32), (66, 168.9)] {
            let got = gray(&mirrored, 20, y);
            assert!(
                (got - want).abs() <= 3.0,
                "row {y}: the ramp gives gray {want}, painted {got}"
            );
        }
        assert_eq!(
            gray(&mirrored, 20, 72),
            255.0,
            "the mirror image ends at row 72"
        );
        assert_eq!(gray(&mirrored, 20, 90), 255.0);
        assert_eq!(
            gray(&mirrored, 20, 20),
            gray(&plain, 20, 20),
            "above the baseline the glyph itself is painted over its own mirror image"
        );
    }

    /// The ramp's device rows (rule 55): with no gap the span is the mirror image itself, `[baseline, baseline + s L]`; a gap moves the mirror image down by `gap` and the ramp's START
    /// to `gap (1 - s / 2)` below the baseline, its END to `gap + s L`. The lab (`gen_text_reflection_decks.py`, 72 pt, L 92.9) fitted alpha 1 at 21.9 px and alpha 0 at 136.9 px for a
    /// 44 px gap, and 16.5 / 68.6 px for a 22 px gap at half height.
    #[test]
    fn reflection_ramp_starts_at_the_gap_less_half_the_scaled_gap_and_ends_a_scaled_fade_past_it() {
        let paint = |gap_px: i64, scale_pct1000: i32| ReflectionPaint {
            blur_emu: 0,
            gap_emu: gap_px * 9525,
            fade_len_emu: 93 * 9525,
            st_alpha_pct1000: 100_000,
            st_pos_pct1000: 0,
            end_alpha_pct1000: 0,
            end_pos_pct1000: 100_000,
            scale_pct1000,
        };
        let ramp = reflection_ramp(&paint(0, 100_000), 113.0, 30.0, SCALE_FX_ONE);
        assert_eq!((ramp.y_start, ramp.y_end), (143.0, 236.0));
        let ramp = reflection_ramp(&paint(44, 100_000), 113.0, 0.0, SCALE_FX_ONE);
        assert_eq!((ramp.y_start, ramp.y_end), (135.0, 250.0));
        let ramp = reflection_ramp(&paint(22, 50_000), 0.0, 0.0, SCALE_FX_ONE);
        assert_eq!((ramp.y_start, ramp.y_end), (16.5, 68.5));
    }

    /// A gradient text fill runs over the run's whole LINE (rule 57 of `docs/PROGRESS.md`): four Ahem squares in TWO runs of two, each run carrying the same left-to-right
    /// black | grey staircase, come out black, black, grey, grey -- the line's halves -- where a gradient per run would give black, grey, black, grey. PowerPoint's own lab
    /// export (`gen_text_gradient_decks.py`, `h_two_runs`) is pixel-identical to its one-run sibling.
    #[test]
    fn a_gradient_text_fill_runs_over_the_whole_line_not_run_by_run() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200 x 100 px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 3750i32; // a 50px em: four advances fill the frame's 200px
        let square = {
            use skrifa::MetadataProvider;
            let glyph_id = skrifa::FontRef::new(font_test_data::AHEM)
                .expect("Ahem parses")
                .charmap()
                .map('X')
                .expect("Ahem maps X")
                .to_u32();
            xenon_layout::shape::ShapedGlyphEmu {
                glyph_id,
                x_advance: xenon_layout::shape::advance_to_emu(
                    i64::from(upem),
                    i64::from(sz_centipt),
                    upem,
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            }
        };
        let grey = Rgba8 {
            r: 144,
            g: 144,
            b: 144,
            a: 255,
        };
        let staircase = crate::backend::TextGradientPaint {
            gradient: crate::backend::LinearGradient {
                stops: vec![
                    GradientStop {
                        pos: 0,
                        color: Rgba8::BLACK,
                    },
                    GradientStop {
                        pos: 50_000,
                        color: Rgba8::BLACK,
                    },
                    GradientStop {
                        pos: 50_000,
                        color: grey,
                    },
                    GradientStop {
                        pos: 100_000,
                        color: grey,
                    },
                ],
                angle_60000ths: 0,
                scaled: false,
            },
            line_ascent_emu: 40 * 9525,
            line_descent_emu: 10 * 9525,
        };
        let two_squares = |fill: Option<crate::backend::TextGradientPaint>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8 {
                r: 200,
                g: 0,
                b: 0,
                a: 255,
            },
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![square, square],
            reflection: None,
            text_gradient: fill,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
            &resolved,
            &[],
            &[],
            &[],
            &[],
            &[],
            SCALE_FX_ONE,
            Rgba8::WHITE,
            &[],
            &[
                (id, two_squares(Some(staircase.clone()))),
                (id, two_squares(Some(staircase))),
            ],
            font_test_data::AHEM,
        )
        .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        // the squares' own row (the 50 px em's baseline is at row 50; Ahem's square stands 40 px above it)
        let red = |x: usize| buf[(30 * 200 + x) * 4];
        assert_eq!(
            [red(25), red(75), red(125), red(175)],
            [0, 0, 144, 144],
            "black, black, grey, grey: the line's halves (never the runs' flat colour, 200)"
        );
    }

    /// A ring (`a:prstTxWarp prst="textRingInside"`) spreads the WHOLE LINE round its path, whatever runs the line is made of, and a trailing space counts for its advance:
    /// four Ahem squares alone go right round a 200 x 100 frame (the fourth ends at the left vertex), and the same four followed by a second run of one space stop a fifth of
    /// the way short of it -- `lo_sd_tdf114848` slide 2's own "Ring Inside" + " ". The first half of the line stands on the far arc (ink in the top rows), the second on the
    /// near one (ink in the bottom rows).
    #[test]
    fn a_ring_line_is_spread_over_all_of_its_runs_and_a_trailing_space_counts() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200 x 100 px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 3750i32; // a 50px em: four advances fill the frame's 200px
        let glyph_of = |ch: char| {
            use skrifa::MetadataProvider;
            let glyph_id = skrifa::FontRef::new(font_test_data::AHEM)
                .expect("Ahem parses")
                .charmap()
                .map(ch)
                .expect("Ahem maps the character")
                .to_u32();
            xenon_layout::shape::ShapedGlyphEmu {
                glyph_id,
                x_advance: xenon_layout::shape::advance_to_emu(
                    i64::from(upem),
                    i64::from(sz_centipt),
                    upem,
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            }
        };
        let run_of = |text: &str| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: text.chars().map(glyph_of).collect(),
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: Some(crate::backend::TextWarpBand {
                preset: crate::backend::TextWarpPreset::RingInside,
                adj: 60_000,
                band: 0,
                align: crate::backend::TextWarpAlign::Centre,
                frame_emu: (0, 0),
            }),
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let pixels = |runs: Vec<(ObjectId, GlyphRunPaint)>| {
            let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &runs,
                font_test_data::AHEM,
            )
            .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        // the leftmost inked column in the rows only the NEAR arc's band reaches (the ring is 30 px high each way: the far arc's band ends at row 70, at the two vertices)
        let leftmost_near = |buf: &[u8]| {
            (0..200usize)
                .find(|&x| (78..98usize).any(|y| buf[(y * 200 + x) * 4] < 128))
                .expect("ink on the near arc")
        };
        let ink_at = |buf: &[u8], x: usize, y: usize| buf[(y * 200 + x) * 4] < 128;
        let alone = pixels(vec![(id, run_of("XXXX"))]);
        let spaced = pixels(vec![(id, run_of("XXXX")), (id, run_of(" "))]);
        assert!(
            ink_at(&alone, 60, 20) && ink_at(&spaced, 60, 20),
            "the first half of the line stands on the far arc"
        );
        assert!(
            ink_at(&alone, 60, 85),
            "four squares alone: the fourth comes back along the near arc"
        );
        let (a, b) = (leftmost_near(&alone), leftmost_near(&spaced));
        assert!(a <= 14, "four squares alone go right round to the left vertex: leftmost near-arc ink at x = {a}");
        assert!(
            (70..=95).contains(&b),
            "with a trailing space run the line is five advances long and the fourth square stops short of the bottom centre: x = {b}"
        );
    }

    /// A WordArt line is stretched by its INK, edge to edge, and a shape's lines share one scale (`crate::backend::WarpLineBox`): PowerPoint puts the first letter's left ink
    /// edge on the frame's left edge and the last letter's right ink edge on its right one, a trailing space counting for its advance, and places a narrower line by its
    /// paragraph's alignment at the WIDEST line's scale. Ahem squares in a 200 x 100 px frame: a line whose first square is drawn half an em right of its pen still starts at
    /// column 0 (its advance would start it 50 px in), two squares and a space leave the last third of the frame empty, and one square over four sits in the middle, at the
    /// left or at the right of the frame, 50 px wide.
    #[test]
    fn a_warped_line_is_stretched_by_its_ink_and_a_narrower_line_sits_by_its_alignment() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200 x 100 px at scale 1.0
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 1500i32; // a 20 px em: the line is laid out small and stretched
        let advance =
            xenon_layout::shape::advance_to_emu(i64::from(upem), i64::from(sz_centipt), upem);
        let glyph_of = |ch: char, x_offset: i64| {
            use skrifa::MetadataProvider;
            let glyph_id = skrifa::FontRef::new(font_test_data::AHEM)
                .expect("Ahem parses")
                .charmap()
                .map(ch)
                .expect("Ahem maps the character")
                .to_u32();
            xenon_layout::shape::ShapedGlyphEmu {
                glyph_id,
                x_advance: advance,
                y_advance: 0,
                x_offset,
                y_offset: 0,
            }
        };
        let squares = |n: usize| -> Vec<xenon_layout::shape::ShapedGlyphEmu> {
            (0..n).map(|_| glyph_of('X', 0)).collect()
        };
        let run_of = |glyphs: Vec<xenon_layout::shape::ShapedGlyphEmu>,
                      line_index: u32,
                      band: crate::backend::TextWarpBand| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs,
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: Some(band),
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let pixels = |runs: Vec<(ObjectId, GlyphRunPaint)>| {
            let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &runs,
                font_test_data::AHEM,
            )
            .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let ink = |buf: &[u8], x: usize, y: usize| buf[(y * 200 + x) * 4] < 128;
        // a plain band over the whole frame: `textTriangleInverted` at `adj` 100000
        let plain = crate::backend::TextWarpBand {
            preset: crate::backend::TextWarpPreset::TriangleInverted,
            adj: 100_000,
            band: 0,
            align: crate::backend::TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        // two squares, the first drawn half an em right of its pen: the ink is 1.5 em wide and it IS the frame, all four ways
        let shifted = pixels(vec![(
            id,
            run_of(vec![glyph_of('X', advance / 2), glyph_of('X', 0)], 0, plain),
        )]);
        for (x, y) in [(1, 50), (198, 50), (100, 1), (100, 98), (1, 1), (198, 98)] {
            assert!(ink(&shifted, x, y), "the ink reaches ({x}, {y})");
        }
        // two squares and a second run of one space: three advances across, the space's third of the frame empty
        let spaced = pixels(vec![
            (id, run_of(squares(2), 0, plain)),
            (id, run_of(vec![glyph_of(' ', 0)], 0, plain)),
        ]);
        assert!(
            ink(&spaced, 1, 50) && ink(&spaced, 130, 50),
            "the squares fill two thirds"
        );
        assert!(
            !ink(&spaced, 137, 50) && !ink(&spaced, 198, 50),
            "the space's third stays empty"
        );
        // one square over four under `textDeflateInflate`: the four are the frame's width, the one is a quarter of it, where its alignment puts it
        let two_lines = |align| {
            let band = |band| crate::backend::TextWarpBand {
                preset: crate::backend::TextWarpPreset::DeflateInflate,
                adj: 35_000,
                band,
                align,
                frame_emu: (0, 0),
            };
            pixels(vec![
                (id, run_of(squares(1), 0, band(0))),
                (id, run_of(squares(4), 1, band(1))),
            ])
        };
        let row = 5; // inside the first line's band all the way across
        for (align, inked, empty) in [
            (crate::backend::TextWarpAlign::Centre, 100, [20, 180]),
            (crate::backend::TextWarpAlign::Left, 20, [100, 180]),
            (crate::backend::TextWarpAlign::Right, 180, [20, 100]),
        ] {
            let buf = two_lines(align);
            assert!(
                ink(&buf, inked, row),
                "{align:?}: the one square is at x = {inked}"
            );
            for x in empty {
                assert!(!ink(&buf, x, row), "{align:?}: nothing at x = {x}");
            }
            assert!(
                ink(&buf, 2, 95) && ink(&buf, 197, 95),
                "{align:?}: the four squares are the frame's width"
            );
        }
    }

    /// A warped run's shadow must ride the SAME envelope its glyph does.
    ///
    /// A `TextWarpBand` moves a glyph by up to the shape's own height, so
    /// a shadow built from the raw pen position tears away from the glyph
    /// entirely and paints a second, blurred copy of the line at the
    /// unwarped baseline. Here the band carries the line into the frame's
    /// own bottom third while the shadow authors no offset at all, so a
    /// shadow that followed the warp adds ink only where the glyph
    /// already is: the topmost dark row must stay put. One that did not
    /// would put its copy roughly a frame-height higher.
    #[test]
    fn a_warped_runs_shadow_follows_its_glyph_through_the_envelope() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 952_500,   // 100px at scale 1.0
            slide_h_emu: 2_857_500, // 300px -- room for the band and the
            // unwarped pen line to be far apart
            shapes: vec![shape("a#1", (0, 0), (952_500, 2_857_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 2000i32; // 20pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        // No offset and a tight blur -- PowerPoint's own posture on the
        // one corpus fixture that pairs a warp with a shadow -- so the
        // shadow has nowhere of its own to go. Any ink it adds away from
        // the glyph is the tear this guards against.
        let shadow = ShadowPaint {
            color: Rgba8::BLACK,
            dx_emu: 0,
            dy_emu: 0,
            blur_emu: 19_050,
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: true,
        };
        // `textDeflateInflate`'s first band is the one envelope in the
        // table that squeezes its line into a small slice of the rect,
        // which is what lets the band and the unwarped pen line below
        // occupy disjoint rows at all -- every other modeled preset's
        // band spans most of the rect and would simply swallow the
        // torn copy.
        let band = crate::backend::TextWarpBand {
            preset: crate::backend::TextWarpPreset::DeflateInflate,
            adj: 35_000,
            band: 0,
            align: crate::backend::TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let run_with = |shadow: Option<ShadowPaint>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 2_286_000, // 240px: near the frame's bottom
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow,
            highlight: None,
            symbol_bullet: None,
            warp: Some(band),
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let dark_rows = |png_bytes: &[u8]| -> (usize, usize) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let w = usize::try_from(reader.info().width).expect("width fits");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            let rows: Vec<usize> = buf
                .chunks_exact(4)
                .enumerate()
                .filter(|(_, p)| p[0] < 200)
                .map(|(i, _)| i / w)
                .collect();
            (
                rows.first().copied().expect("the run paints ink"),
                rows.last().copied().expect("the run paints ink"),
            )
        };
        let render_with = |shadow: Option<ShadowPaint>| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(shadow))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let (_, plain_bottom) = dark_rows(&render_with(None));
        let (_, shadowed_bottom) = dark_rows(&render_with(Some(shadow)));
        assert!(
            plain_bottom < 200,
            "premise: the warped glyph sits in the band's own slice, well \
             above the unwarped pen line at row 240 -- got {plain_bottom}"
        );
        // The blur alone spreads a few rows; a torn shadow would put a
        // whole second copy of the line down at the pen line.
        assert!(
            shadowed_bottom <= plain_bottom + 8,
            "a warped run's shadow must ride the same envelope its glyph \
             does: bottom dark row {shadowed_bottom} with the shadow \
             against {plain_bottom} without it"
        );
    }

    /// [`paint_glyph_shadow`] must actually apply the shadow's own
    /// `(dx, dy)` offset, not just blur the glyph in place: painted alone
    /// (no real glyph on top to occlude it), a shadow offset hard right
    /// must extend the rightmost dark column strictly further right than
    /// the un-shadowed glyph's own rightmost column.
    #[test]
    fn glyph_run_shadow_extends_ink_toward_its_own_offset_direction() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0 -- room for the glyph to shift into
            slide_h_emu: 952_500,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 952_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        // Painted with `shadow.color.a == 0` (a real color, but the run's
        // own real glyph -- rather than the shadow -- is what must be
        // suppressed for this test's own "shadow ink only" measurement):
        // rendered with a fully transparent *foreground* run color and a
        // fully opaque black shadow offset hard right, only the shadow's
        // own ink should be visible at all.
        let shadow = ShadowPaint {
            color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            dx_emu: 476_250, // 50px at scale 1.0 -- large, unmissable
            dy_emu: 0,
            blur_emu: 0, // hard-edged: one exact offset copy, easiest to localize
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: true,
        };
        let run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            },
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: Some(shadow),
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run)],
                font_test_data::AHEM,
            )
            .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes));
        let mut reader = decoder.read_info().expect("valid PNG");
        let width = reader.info().width as usize;
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let rightmost_dark_x = buf
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, p)| p[0] < 255)
            .map(|(i, _)| i % width)
            .max()
            .expect("the offset shadow must paint some real ink");
        // Ahem's own `.notdef` at 40pt/upem-scaled ppem spans roughly one
        // em (~53px at this size); a 50px rightward shadow offset with no
        // blur must land its own rightmost ink measurably past where the
        // un-shadowed glyph's own rightmost column would sit (its left
        // edge starts at local x=0 -- device x=0 too, this shape's own
        // origin) -- comfortably inside this 200px-wide canvas but well
        // past a same-position glyph's own footprint.
        assert!(
            rightmost_dark_x > 60,
            "the shadow's own 50px rightward offset must move its ink well past the \
             glyph's own un-shifted ~53px-wide footprint: rightmost_dark_x={rightmost_dark_x}"
        );
    }

    /// The whole-pipeline discriminating test for gap #2's faux-
    /// **italic** painting: [`GlyphRunPaint::italic`] reaching the real
    /// public entry point must actually shear the glyph -- proven
    /// geometrically (the glyph's own top shifted right of its own
    /// bottom), not just "produces different bytes". Ahem's `.notdef`
    /// (glyph 0) is a box spanning from the baseline up to its own full
    /// ascent (`font-test-data`'s own well-known design), so its two
    /// vertical sides give this test a real "top edge" and "bottom edge"
    /// x position to compare, the same way
    /// `glyph_run_line_index_moves_the_baseline_down_not_just_accepted_and_ignored`
    /// already isolates "topmost interior dark row" from the shape's own
    /// default hairline border.
    #[test]
    fn glyph_run_italic_shears_the_glyphs_own_top_to_the_right_of_its_own_bottom() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 6000i32; // 60pt -- large enough for the 12deg shear to move several px
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |italic: bool| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |italic: bool| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(italic))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        }
        // Skips row/column 0 and the last row/column -- the shape's own
        // default hairline border -- the same "interior" convention
        // `glyph_run_line_index_moves_the_baseline_down_not_just_accepted_and_ignored`
        // already established.
        fn topmost_interior_dark_row(width: u32, height: u32, buf: &[u8]) -> Option<u32> {
            (1..height.saturating_sub(1)).find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        }
        fn bottommost_interior_dark_row(width: u32, height: u32, buf: &[u8]) -> Option<u32> {
            (1..height.saturating_sub(1)).rev().find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        }
        fn leftmost_dark_x(width: u32, y: u32, buf: &[u8]) -> Option<u32> {
            (1..width.saturating_sub(1)).find(|&x| {
                let i = ((y * width + x) * 4) as usize;
                buf[i] < 200
            })
        }

        let (pw, ph, plain_buf) = decode(&render_with(false));
        let plain_top = topmost_interior_dark_row(pw, ph, &plain_buf)
            .expect("the plain glyph must paint something away from the border");
        let plain_bottom = bottommost_interior_dark_row(pw, ph, &plain_buf)
            .expect("the plain glyph must paint something away from the border");
        let plain_top_x = leftmost_dark_x(pw, plain_top, &plain_buf)
            .expect("the plain glyph's own top row must have ink");
        let plain_bottom_x = leftmost_dark_x(pw, plain_bottom, &plain_buf)
            .expect("the plain glyph's own bottom row must have ink");
        assert!(
            plain_top_x.abs_diff(plain_bottom_x) <= 1,
            "sanity: an unsheared glyph's own left edge must stay (near-)vertical \
             top to bottom, got top_x={plain_top_x} bottom_x={plain_bottom_x}"
        );

        let (iw, ih, italic_buf) = decode(&render_with(true));
        let italic_top = topmost_interior_dark_row(iw, ih, &italic_buf)
            .expect("the italic glyph must paint something away from the border");
        let italic_bottom = bottommost_interior_dark_row(iw, ih, &italic_buf)
            .expect("the italic glyph must paint something away from the border");
        let italic_top_x = leftmost_dark_x(iw, italic_top, &italic_buf)
            .expect("the italic glyph's own top row must have ink");
        let italic_bottom_x = leftmost_dark_x(iw, italic_bottom, &italic_buf)
            .expect("the italic glyph's own bottom row must have ink");
        assert!(
            italic_top_x > italic_bottom_x + 2,
            "GlyphRunPaint::italic must shear the glyph's own top strictly to the \
             right of its own bottom (a real 12deg-shear discriminating amount, \
             not an off-by-one from anti-aliasing): top_x={italic_top_x} \
             bottom_x={italic_bottom_x}"
        );
    }

    /// `font-intake-002-carlito-weights.md`'s own real-weight-selection
    /// wiring, proven at this crate's lowest level (not through
    /// `xenon-core`'s own `text_run_to_glyph_run`, which this crate
    /// cannot see): [`GlyphRunPaint::font_bytes`], when `Some`, must
    /// actually reach [`crate::glyph::glyph_path_at`] as the font used for
    /// shaping/painting — proven the same way `glyph.rs`'s own
    /// `a_second_independent_font_reports_different_metadata_than_ahem`
    /// isolates "two real fonts differ" from "doesn't crash": the *same*
    /// glyph id (4 — both `font_test_data::AHEM` and `TINOS_SUBSET` report
    /// a real, non-empty outline at this id; id 0, `.notdef`, is real for
    /// AHEM but an empty contour for TINOS_SUBSET, verified empirically —
    /// probing, not assuming, matches this project's own "recompute,
    /// don't trust the doc comment" posture `glyph_path_at_scales_outline_
    /// width_proportionally_to_ppem`'s own doc comment already states)
    /// painted through the *same* `GlyphRunPaint` except for `font_bytes`
    /// must produce measurably different outline geometry (a different
    /// painted bounding box) depending on which of two genuinely different
    /// real fonts (`font_test_data::AHEM`/`TINOS_SUBSET`, already this
    /// crate's own dev-dependency, per `glyph.rs`'s own test module)
    /// `font_bytes` names — not just "renders without panicking".
    #[test]
    fn glyph_run_font_bytes_override_actually_reaches_glyph_path_at_for_shaping_and_painting() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let sz_centipt = 6000i32; // 60pt -- large enough for a real geometry difference
        const GLYPH_ID: u32 = 4; // real, non-empty outline in both AHEM and TINOS_SUBSET
                                 // Both fonts' own glyph 4 is used, at each font's own `x_advance`
                                 // for this size -- the two fonts' own real, different
                                 // `units_per_em`/outline data is exactly the "measurably different
                                 // outline geometry" this test needs, not a hand-tuned rig.
        let glyph_for = |font_bytes: &[u8]| {
            let (upem, _) = crate::glyph::font_summary(font_bytes).expect("font parses");
            xenon_layout::shape::ShapedGlyphEmu {
                glyph_id: GLYPH_ID,
                x_advance: xenon_layout::shape::advance_to_emu(
                    i64::from(upem),
                    i64::from(sz_centipt),
                    upem,
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            }
        };
        let run_with = |font_bytes: Option<&'static [u8]>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph_for(font_bytes.unwrap_or(font_test_data::AHEM))],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        // The shared `font_bytes` parameter is deliberately AHEM in both
        // calls -- only the per-run `GlyphRunPaint::font_bytes` override
        // differs, isolating this test to "does the per-run override
        // reach glyph_path_at", not "does the shared fallback work" (a
        // different, already-covered property).
        let render_with = |font_bytes_override: &'static [u8]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(Some(font_bytes_override)))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        }
        fn dark_bbox(width: u32, height: u32, buf: &[u8]) -> (u32, u32, u32, u32) {
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0u32, 0u32);
            for y in 1..height.saturating_sub(1) {
                for x in 1..width.saturating_sub(1) {
                    let i = ((y * width + x) * 4) as usize;
                    if buf[i] < 200 {
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                }
            }
            (min_x, min_y, max_x, max_y)
        }
        let (aw, ah, ahem_buf) = decode(&render_with(font_test_data::AHEM));
        let (tw, th, tinos_buf) = decode(&render_with(font_test_data::TINOS_SUBSET));
        assert_eq!(
            (aw, ah),
            (tw, th),
            "both renders must be the same canvas size"
        );
        let ahem_bbox = dark_bbox(aw, ah, &ahem_buf);
        let tinos_bbox = dark_bbox(tw, th, &tinos_buf);
        assert_ne!(
            ahem_bbox,
            (aw, ah, 0, 0),
            "sanity: the AHEM-overridden render must paint real ink"
        );
        assert_ne!(
            tinos_bbox,
            (tw, th, 0, 0),
            "sanity: the TINOS_SUBSET-overridden render must paint real ink"
        );
        assert_ne!(
            ahem_bbox, tinos_bbox,
            "GlyphRunPaint::font_bytes must actually reach glyph_path_at as the \
             font used for shaping/painting -- the same glyph id through two \
             genuinely different real fonts must not paint an identical bounding \
             box: ahem_bbox={ahem_bbox:?} tinos_bbox={tinos_bbox:?}"
        );
    }

    /// `font-intake-002-carlito-weights.md`'s own double-strengthening
    /// guard: a [`GlyphRunPaint`] with a real `font_bytes` override and
    /// `bold`/`italic` both `true` must paint **pixel-identical** to the
    /// same override with `bold`/`italic` both `false` -- proving the
    /// faux-bold stroke/faux-italic shear do not fire on top of an
    /// already-selected real weight file. Isolates "does the faux
    /// transform still fire" from "does font selection itself work" by
    /// using the *same* override in both renders (so any pixel difference
    /// can only come from the faux transforms, not from a font swap).
    #[test]
    fn glyph_run_with_a_font_bytes_override_ignores_bold_and_italic_flags_entirely() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::TINOS_SUBSET).expect("Tinos parses");
        let sz_centipt = 6000i32; // 60pt
                                  // Glyph 4, not 0 -- `.notdef` (id 0) is a real outline in AHEM but
                                  // an empty contour in TINOS_SUBSET (verified empirically, see
                                  // `glyph_run_font_bytes_override_actually_reaches_glyph_path_at_
                                  // for_shaping_and_painting`'s own doc comment); id 4 is real in
                                  // both, so this test's own sanity check below ("must paint real
                                  // ink") is a genuine assertion, not a vacuous one.
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 4,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |bold: bool, italic: bool| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold,
            italic,
            // A real override present in both renders -- the property
            // under test is "the faux transforms don't fire when this is
            // Some", not "font selection itself works" (a different test,
            // above).
            font_bytes: Some(font_test_data::TINOS_SUBSET),
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |bold: bool, italic: bool| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(bold, italic))],
                // The shared fallback font_bytes deliberately differs from
                // the per-run override (AHEM vs. Tinos) -- if the override
                // were somehow *not* reaching glyph_path_at, this render
                // would silently fall back to AHEM and this test would
                // give a false pass on the wrong font entirely.
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let plain = render_with(false, false);
        let bold_and_italic = render_with(true, true);
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        assert!(
            count_dark(&plain) > 0,
            "sanity: the plain render must paint real ink, not a blank canvas \
             (otherwise the pixel-identical assertion below would be vacuous)"
        );
        assert_eq!(
            plain, bold_and_italic,
            "GlyphRunPaint::bold/::italic must not apply the faux stroke/shear \
             when font_bytes is Some -- the real selected weight's own outline \
             already carries the correct design, so bold/italic true vs. false \
             must paint pixel-identical output when the override is the same in \
             both renders"
        );
    }

    /// The whole-pipeline discriminating test for underline
    /// (`a:rPr@u`, `docs/PROGRESS.md`'s sixty-fifth-run "not done" note,
    /// now closed): [`GlyphRunPaint::underline`] reaching the real public
    /// entry point must paint strictly more ink than the identical run
    /// with `underline: TextDecoration::None` — the same "more dark
    /// pixels" discriminating posture
    /// `glyph_run_bold_paints_strictly_more_ink_than_the_same_run_without_bold`
    /// already establishes for its own resolved quantity.
    #[test]
    fn glyph_run_underline_paints_strictly_more_ink_than_the_same_run_without_it() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |underline: TextDecoration| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        let render_with = |underline: TextDecoration| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(underline))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let plain = count_dark(&render_with(TextDecoration::None));
        let underlined = count_dark(&render_with(TextDecoration::Single));
        assert!(plain > 0, "sanity: the plain run must paint real ink");
        assert!(
            underlined > plain,
            "GlyphRunPaint::underline (Single) must paint strictly more ink than \
             the identical run with underline == None: plain={plain} \
             underlined={underlined}"
        );
    }

    /// **A chart label's synthetic bold is a smear of its own** (`GlyphRunPaint::unhinted_synthetic_bold`: Lucida Sans Unicode's chart text, measured on
    /// PowerPoint's regular and bold exports of the same labels at 10 to 72 pt): a device pixel while an em is under 42 px, a 42nd of the em from there up.
    /// Ahem's glyphs are one-em squares, so the smear is how much more ink a row of one has. A run that is not bold, and one that is bold but not flagged
    /// (a face with a bold file of its own), are not smeared.
    #[test]
    fn a_chart_labels_synthetic_bold_is_a_pixel_and_then_a_42nd_of_the_em() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let square =
            crate::glyph::glyph_id_for_char(font_test_data::AHEM, 'X').expect("Ahem has an X");
        // (size in centipoints, the glyph's em in px at 96 dpi, the smear): 14 px and 40 px take the one-pixel floor, 48, 64 and 96 px a 42nd of the em.
        for (sz_centipt, ppem, smear) in [
            (1050i32, 14.0f32, 1.0f32),
            (3000, 40.0, 1.0),
            (3600, 48.0, 48.0 / 42.0),
            (4800, 64.0, 64.0 / 42.0),
            (7200, 96.0, 96.0 / 42.0),
        ] {
            let glyph = xenon_layout::shape::ShapedGlyphEmu {
                glyph_id: u32::from(square),
                x_advance: xenon_layout::shape::advance_to_emu(
                    i64::from(upem),
                    i64::from(sz_centipt),
                    upem,
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            };
            // The ink on the middle row of the glyph, in pixels of width.
            let ink = |bold: bool, flagged: bool| -> f32 {
                let run = GlyphRunPaint {
                    width_scale_pct1000: 100_000,
                    glyph_zones: None,
                    italic_correction: None,
                    outline_fit: None,
                    text_top_emu: 0,
                    line_index: 0,
                    sz_centipt,
                    color: Rgba8::BLACK,
                    bold,
                    italic: false,
                    font_bytes: Some(font_test_data::AHEM),
                    underline: TextDecoration::None,
                    strike: TextDecoration::None,
                    baseline_shift_pct1000: 0,
                    line_start_offset_emu: 0,
                    line_top_offset_emu: 0,
                    baseline_from_line_index: None,
                    glyphs: vec![glyph],
                    reflection: None,
                    text_gradient: None,
                    shadow: None,
                    highlight: None,
                    symbol_bullet: None,
                    warp: None,
                    text_image: None,
                    unhinted_synthetic_bold: flagged,
                };
                let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                    &resolved,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[(id, run)],
                    font_test_data::AHEM,
                )
                .expect("renders");
                let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes[..]));
                let mut reader = decoder.read_info().expect("valid PNG");
                let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
                reader.next_frame(&mut buf).expect("decode frame");
                let dark = |x: usize, y: usize| 1.0 - f32::from(buf[(y * 200 + x) * 4]) / 255.0;
                let rows: Vec<usize> = (0..200)
                    .filter(|&y| (0..200).any(|x| dark(x, y) > 0.0))
                    .collect();
                assert!(!rows.is_empty(), "{sz_centipt}: the glyph paints");
                let middle = rows[rows.len() / 2];
                (0..200).map(|x| dark(x, middle)).sum()
            };
            let plain = ink(false, false);
            assert!(
                (plain - ppem).abs() < 0.2,
                "{sz_centipt}: Ahem's square is an em wide: {plain} px of ink against {ppem}"
            );
            // The rasteriser covers a pixel in quarters: the smear to within an eighth.
            let bold = ink(true, true);
            assert!(
                (bold - plain - smear).abs() < 0.13,
                "{sz_centipt}: a synthetic bold chart glyph is {smear} px wider: plain {plain}, bold {bold}"
            );
            assert!(
                (ink(true, false) - plain).abs() < f32::EPSILON,
                "{sz_centipt}: a bold run of a face with a bold of its own is not smeared"
            );
            assert!(
                (ink(false, true) - plain).abs() < f32::EPSILON,
                "{sz_centipt}: a run that is not bold is not smeared"
            );
        }
    }

    /// **A synthetic bold run is each glyph smeared to the right** (`GlyphZones::synthetic_bold`: what PowerPoint does to a face with one
    /// weight, measured on its Lucida Sans Unicode exports, `report_synth_style.py`): the regular's outline and a copy of it shifted right by
    /// 1.5 px where PowerPoint hints (an em under `GlyphZones::HINTED_BELOW_PPEM`) and by a 64th of the em above, so the glyph is that much
    /// wider and its left edge stays. Ahem's glyphs are one-em squares, so the smear is how much more ink a row of one has. A face with a
    /// bold of its own (`synthetic_bold == false`: its bold FILE is selected instead) and a run that is not bold are not smeared.
    #[test]
    fn a_synthetic_bold_run_is_each_glyph_smeared_to_the_right() {
        static ONE_WEIGHT: GlyphZones = GlyphZones {
            units: [1466, 1062, 1466, 407],
            decoration: [217, 150, 530, 102],
            deltas: ["", "", "", ""],
            synthetic_bold: true,
        };
        static OWN_BOLD: GlyphZones = GlyphZones {
            units: [1466, 1062, 1466, 407],
            decoration: [217, 150, 530, 102],
            deltas: ["", "", "", ""],
            synthetic_bold: false,
        };
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let square =
            crate::glyph::glyph_id_for_char(font_test_data::AHEM, 'X').expect("Ahem has an X");
        // (size in centipoints, the glyph's em in px -- a fitted run is drawn at the ROUNDED em, 26.67 -> 27 and 53.33 -> 53 -- and the smear)
        for (sz_centipt, ppem, smear) in [(2000i32, 27.0f32, 1.5f32), (4000, 53.0, 53.0 / 64.0)] {
            let glyph = xenon_layout::shape::ShapedGlyphEmu {
                glyph_id: u32::from(square),
                x_advance: xenon_layout::shape::advance_to_emu(
                    i64::from(upem),
                    i64::from(sz_centipt),
                    upem,
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            };
            // The ink on the middle row of the glyph, in pixels of width.
            let ink = |bold: bool, zones: &'static GlyphZones| -> f32 {
                let run = GlyphRunPaint {
                    width_scale_pct1000: 100_000,
                    glyph_zones: Some(zones),
                    italic_correction: None,
                    outline_fit: None,
                    text_top_emu: 0,
                    line_index: 0,
                    sz_centipt,
                    color: Rgba8::BLACK,
                    bold,
                    italic: false,
                    font_bytes: Some(font_test_data::AHEM),
                    underline: TextDecoration::None,
                    strike: TextDecoration::None,
                    baseline_shift_pct1000: 0,
                    line_start_offset_emu: 0,
                    line_top_offset_emu: 0,
                    baseline_from_line_index: None,
                    glyphs: vec![glyph],
                    reflection: None,
                    text_gradient: None,
                    shadow: None,
                    highlight: None,
                    symbol_bullet: None,
                    warp: None,
                    text_image: None,
                    unhinted_synthetic_bold: false,
                };
                let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                    &resolved,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[(id, run)],
                    font_test_data::AHEM,
                )
                .expect("renders");
                let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes[..]));
                let mut reader = decoder.read_info().expect("valid PNG");
                let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
                reader.next_frame(&mut buf).expect("decode frame");
                let dark = |x: usize, y: usize| 1.0 - f32::from(buf[(y * 200 + x) * 4]) / 255.0;
                let rows: Vec<usize> = (0..200)
                    .filter(|&y| (0..200).any(|x| dark(x, y) > 0.0))
                    .collect();
                assert!(!rows.is_empty(), "{sz_centipt}: the glyph paints");
                let middle = rows[rows.len() / 2];
                (0..200).map(|x| dark(x, middle)).sum()
            };
            let plain = ink(false, &ONE_WEIGHT);
            let bold = ink(true, &ONE_WEIGHT);
            assert!(
                (plain - ppem).abs() < 0.2,
                "{sz_centipt}: Ahem's square is an em wide: {plain} px of ink against {ppem}"
            );
            // The rasteriser covers a pixel in quarters (an edge at 53.83 shows as 53.75): the smear to within an eighth.
            assert!(
                (bold - plain - smear).abs() < 0.13,
                "{sz_centipt}: a synthetic bold glyph is {smear} px wider: plain {plain}, bold {bold}"
            );
            assert!(
                (ink(true, &OWN_BOLD) - plain).abs() < f32::EPSILON,
                "{sz_centipt}: a face with a bold of its own is not smeared"
            );
        }
    }

    /// A FITTED run (one with the authored face's table, `GlyphRunPaint::glyph_zones`) draws its underline and its strikethrough
    /// as whole, crisp pixel rows from that table at the integer em, anchored on the floor of the baseline -- what PowerPoint's
    /// export does (`GlyphZones::underline_rows`). Run of blank glyphs, so the only ink is the two strokes: at 18 pt (24 px) the
    /// strike is one row 6 above the baseline and the underline two rows 3 below, 9 rows apart top to top; at 44 pt (59 px) three
    /// rows 15 above and four rows 6 below, 21 apart. Every row is pure black across the run, not a soft edge.
    #[test]
    fn a_fitted_run_draws_its_underline_and_strike_as_whole_crisp_rows() {
        static ARIAL_STROKES: GlyphZones = GlyphZones {
            units: [1466, 1062, 1466, 407],
            decoration: [217, 150, 530, 102],
            deltas: ["", "", "", ""],
            synthetic_bold: false,
        };
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let space =
            crate::glyph::glyph_id_for_char(font_test_data::AHEM, ' ').expect("Ahem has a space");
        for (sz_centipt, ppem, top_to_top, underline_rows, strike_rows) in [
            (1800i32, 24usize, 9usize, 2usize, 1usize),
            (4400, 59, 21, 4, 3),
        ] {
            let glyph = xenon_layout::shape::ShapedGlyphEmu {
                glyph_id: u32::from(space),
                x_advance: xenon_layout::shape::advance_to_emu(
                    i64::from(upem),
                    i64::from(sz_centipt),
                    upem,
                ),
                y_advance: 0,
                x_offset: 0,
                y_offset: 0,
            };
            let run = GlyphRunPaint {
                width_scale_pct1000: 100_000,
                glyph_zones: Some(&ARIAL_STROKES),
                italic_correction: None,
                outline_fit: None,
                text_top_emu: 0,
                line_index: 0,
                sz_centipt,
                color: Rgba8::BLACK,
                bold: false,
                italic: false,
                font_bytes: Some(font_test_data::AHEM),
                underline: TextDecoration::Single,
                strike: TextDecoration::Single,
                baseline_shift_pct1000: 0,
                line_start_offset_emu: 0,
                line_top_offset_emu: 0,
                baseline_from_line_index: None,
                glyphs: vec![glyph, glyph],
                reflection: None,
                text_gradient: None,
                shadow: None,
                highlight: None,
                symbol_bullet: None,
                warp: None,
                text_image: None,
                unhinted_synthetic_bold: false,
            };
            let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run)],
                font_test_data::AHEM,
            )
            .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes[..]));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            let px = |x: usize, y: usize| -> [u8; 3] {
                let i = (y * 200 + x) * 4;
                [buf[i], buf[i + 1], buf[i + 2]]
            };
            // The run is two blank glyphs of one em: 2 * ppem px wide. Interior columns only, clear of the ends.
            let rows: Vec<usize> = (0..200)
                .filter(|&y| (4..2 * ppem - 4).any(|x| px(x, y) != [255, 255, 255]))
                .collect();
            for &y in &rows {
                for x in 4..2 * ppem - 4 {
                    assert_eq!(
                        px(x, y),
                        [0, 0, 0],
                        "{sz_centipt}: row {y} col {x} is a crisp black row"
                    );
                }
            }
            assert_eq!(
                rows.len(),
                strike_rows + underline_rows,
                "{sz_centipt}: the dark rows are {rows:?}"
            );
            assert_eq!(
                rows[strike_rows - 1] + 1 - rows[0],
                strike_rows,
                "{sz_centipt}: the strike is one band: {rows:?}"
            );
            assert_eq!(
                rows[strike_rows..].len(),
                underline_rows,
                "{sz_centipt}: {rows:?}"
            );
            assert_eq!(
                rows[strike_rows] - rows[0],
                top_to_top,
                "{sz_centipt}: strike top to underline top: {rows:?}"
            );
            assert_eq!(
                rows[rows.len() - 1] + 1 - rows[strike_rows],
                underline_rows,
                "{sz_centipt}: the underline is one band: {rows:?}"
            );
        }
    }

    /// The stroke is a rectangle whose ENDS are whole pixels, like PowerPoint's export, not the run's exact fractional start and pen end.
    /// 44 pt (58.67 px) is unhinted, so the line's origin sits on the nearest eighth of a pixel -- 4.8 px in is 4.75 -- and the two
    /// 352 master-unit glyphs end 704 mu = 117.33 px later, which the glyph grid rounds to 117. The export's underline starts on column
    /// 5 and ends on column 122 (no soft column on either side); the engine drew it from 4.75 to 122.08.
    #[test]
    fn an_unhinted_runs_stroke_ends_on_whole_pixels_the_way_its_glyph_positions_do() {
        static ARIAL_STROKES: GlyphZones = GlyphZones {
            units: [1466, 1062, 1466, 407],
            decoration: [217, 150, 530, 102],
            deltas: ["", "", "", ""],
            synthetic_bold: false,
        };
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let space =
            crate::glyph::glyph_id_for_char(font_test_data::AHEM, ' ').expect("Ahem has a space");
        let sz_centipt = 4400i32;
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: u32::from(space),
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: Some(&ARIAL_STROKES),
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: Some(font_test_data::AHEM),
            underline: TextDecoration::Single,
            strike: TextDecoration::Single,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 45_720, // 4.8 px
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph, glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let png_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
            &resolved,
            &[],
            &[],
            &[],
            &[],
            &[],
            SCALE_FX_ONE,
            Rgba8::WHITE,
            &[],
            &[(id, run)],
            font_test_data::AHEM,
        )
        .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes[..]));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let px = |x: usize, y: usize| -> [u8; 3] {
            let i = (y * 200 + x) * 4;
            [buf[i], buf[i + 1], buf[i + 2]]
        };
        let rows: Vec<usize> = (0..200)
            .filter(|&y| (10..110).any(|x| px(x, y) != [255, 255, 255]))
            .collect();
        assert_eq!(
            rows.len(),
            7,
            "a three-row strike and a four-row underline: {rows:?}"
        );
        for &y in &rows {
            assert_eq!(
                px(4, y),
                [255, 255, 255],
                "row {y}: nothing before column 5"
            );
            assert_eq!(
                px(5, y),
                [0, 0, 0],
                "row {y}: the stroke starts on column 5"
            );
            assert_eq!(px(121, y), [0, 0, 0], "row {y}: and runs to column 121");
            assert_eq!(
                px(122, y),
                [255, 255, 255],
                "row {y}: nothing from column 122"
            );
        }
    }

    /// [`GlyphRunPaint::strike`]'s own sibling of the underline test above
    /// — same discriminating posture, different resolved field.
    #[test]
    fn glyph_run_strike_paints_strictly_more_ink_than_the_same_run_without_it() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |strike: TextDecoration| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let count_dark = |png_bytes: &[u8]| -> usize {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf.chunks_exact(4).filter(|p| p[0] < 255).count()
        };
        let render_with = |strike: TextDecoration| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(strike))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        let plain = count_dark(&render_with(TextDecoration::None));
        let struck = count_dark(&render_with(TextDecoration::Single));
        assert!(plain > 0, "sanity: the plain run must paint real ink");
        assert!(
            struck > plain,
            "GlyphRunPaint::strike (Single) must paint strictly more ink than the \
             identical run with strike == None: plain={plain} struck={struck}"
        );
    }

    /// [`GlyphRunPaint::highlight`] must paint a real box of exactly the
    /// requested colour, spanning the run's own total ADVANCE (not its
    /// ink) horizontally and the painted face's own ascent-to-descent
    /// band vertically — the two claims
    /// [`crate::glyph::vertical_metrics`]'s own doc comment makes.
    ///
    /// The glyph is given a **two-em advance** while `.notdef` draws at
    /// most one em of ink, so the box's own right half is guaranteed to
    /// be bare highlight colour no glyph can cover. Without that, a
    /// version that sized the box to the glyph's ink instead of its
    /// advance would still pass on this font.
    ///
    /// Every bound below is a computed prediction, not an observation
    /// copied back from a first run: Ahem is `unitsPerEm=1000`,
    /// `hhea.ascender=800`, `hhea.descender=-200`, and at `sz=4000`
    /// centipt the engine's own `emu_to_px_scaled` resolves `ppem = 53`
    /// px, so the band is `0.8 * 53 = 42.4` px above the baseline and
    /// `0.2 * 53 = 10.6` below it, the baseline itself sits at
    /// `1 * ppem = 53`, and the advance is `2 * 53.33 -> 107` px.
    #[test]
    fn glyph_run_highlight_paints_its_own_exact_colour_across_the_runs_advance_and_font_band() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt -> ppem 53
        let highlight = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            // TWO ems of advance behind at most one em of ink -- see this
            // test's own doc comment.
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem) * 2,
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |highlight: Option<Rgba8>| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            baseline_from_line_index: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |highlight: Option<Rgba8>| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(highlight))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        // Bounding box of pixels that are EXACTLY the highlight colour --
        // exact, not near, so an anti-aliased edge or a blend with the
        // glyph fill can never be mistaken for the box's own interior.
        let exact_bbox = |png_bytes: &[u8]| -> Option<(u32, u32, u32, u32)> {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let info = reader.info().clone();
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
            let mut any = false;
            for (i, px) in buf.chunks_exact(4).enumerate() {
                if px[0] == highlight.r && px[1] == highlight.g && px[2] == highlight.b {
                    let x = u32::try_from(i).expect("in range") % info.width;
                    let y = u32::try_from(i).expect("in range") / info.width;
                    any = true;
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
            any.then_some((x0, y0, x1, y1))
        };

        assert!(
            exact_bbox(&render_with(None)).is_none(),
            "highlight == None must paint no box at all -- not a white one, not a \
             black one, none"
        );

        let (x0, y0, x1, y1) =
            exact_bbox(&render_with(Some(highlight))).expect("highlight == Some must paint a box");
        assert_eq!(
            x0, 0,
            "the box must start at the run's own pen origin, got x0={x0}"
        );
        assert!(
            (105..=107).contains(&x1),
            "the box must span the run's own two-em ADVANCE (~107px), not its \
             one-em ink: got x1={x1}"
        );
        assert!(
            (10..=12).contains(&y0),
            "the box's top must be Ahem's own 0.8em ascent above the baseline at \
             y=53, i.e. ~10.6: got y0={y0}"
        );
        assert!(
            (62..=64).contains(&y1),
            "the box's bottom must be Ahem's own 0.2em descent below the baseline \
             at y=53, i.e. ~63.6: got y1={y1}"
        );
        let height = y1 - y0 + 1;
        assert!(
            (51..=55).contains(&height),
            "Ahem's own ascent+descent is exactly 1.0em, so the band must be ~ppem \
             (53px) tall -- a regression that substituted a fixed multiple of ppem \
             for the FONT's own band is what this bound exists to catch: got \
             {height}"
        );
    }

    /// The box goes BEHIND the glyphs, not over them: a black glyph
    /// painted on a red highlight must still leave real black pixels.
    /// Ordering is the whole reason `paint_glyph_run` computes the run's
    /// advance up front instead of reusing the pen position its glyph
    /// loop leaves behind, so it gets its own test rather than riding on
    /// the geometry one above.
    #[test]
    fn glyph_run_highlight_paints_under_the_glyphs_not_over_them() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32;
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let png = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
            &resolved,
            &[],
            &[],
            &[],
            &[],
            &[],
            SCALE_FX_ONE,
            Rgba8::WHITE,
            &[],
            &[(
                id,
                GlyphRunPaint {
                    width_scale_pct1000: 100_000,
                    glyph_zones: None,
                    italic_correction: None,
                    outline_fit: None,
                    text_top_emu: 0,
                    line_index: 0,
                    sz_centipt,
                    color: Rgba8::BLACK,
                    bold: false,
                    italic: false,
                    font_bytes: None,
                    underline: TextDecoration::None,
                    strike: TextDecoration::None,
                    baseline_shift_pct1000: 0,
                    line_start_offset_emu: 0,
                    line_top_offset_emu: 0,
                    glyphs: vec![glyph],
                    reflection: None,
                    text_gradient: None,
                    shadow: None,
                    highlight: Some(Rgba8 {
                        r: 255,
                        g: 0,
                        b: 0,
                        a: 255,
                    }),
                    symbol_bullet: None,
                    warp: None,
                    text_image: None,
                    baseline_from_line_index: None,
                    unhinted_synthetic_bold: false,
                },
            )],
            font_test_data::AHEM,
        )
        .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let black = buf
            .chunks_exact(4)
            .filter(|p| p[0] < 40 && p[1] < 40 && p[2] < 40)
            .count();
        let red = buf
            .chunks_exact(4)
            .filter(|p| p[0] == 255 && p[1] == 0 && p[2] == 0)
            .count();
        assert!(
            black > 0,
            "the glyphs must survive on top of their own highlight box -- a box \
             painted AFTER the glyphs would erase them: black={black}"
        );
        assert!(
            red > 0,
            "sanity: the highlight box itself must still be visible around the \
             glyph ink: red={red}"
        );
    }

    /// [`TextDecoration::Double`] must paint genuinely **two** separate
    /// horizontal bands (with a real light gap row between them), not just
    /// "a thicker single line" — the one property that actually
    /// discriminates it from [`TextDecoration::Single`]. Uses a large
    /// `ppem` (240pt) so the real font-derived gap
    /// (`DOUBLE_DECORATION_OFFSET_MULTIPLE` times the real, non-trivial
    /// Ahem underline thickness) spans several whole device px, robust to
    /// anti-aliasing at each band's own edge.
    #[test]
    fn glyph_run_double_underline_paints_two_separate_bands_a_single_underline_does_not() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 4_762_500, // 500px
            slide_h_emu: 4_286_250, // 450px -- tall enough for the shifted-down bands
            shapes: vec![shape("a#1", (0, 0), (4_762_500, 4_286_250))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 24_000i32; // 240pt -- ppem == 320px exactly at scale 1.0
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |underline: TextDecoration| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |underline: TextDecoration| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(underline))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        }
        fn row_has_interior_ink(width: u32, y: u32, buf: &[u8]) -> bool {
            (1..width.saturating_sub(1)).any(|x| {
                let i = ((y * width + x) * 4) as usize;
                buf[i] < 200
            })
        }
        fn bottommost_interior_dark_row(width: u32, height: u32, buf: &[u8]) -> Option<u32> {
            (1..height.saturating_sub(1))
                .rev()
                .find(|&y| row_has_interior_ink(width, y, buf))
        }
        // Count maximal contiguous runs of `true` in a bool sequence — the
        // number of visually separate dark bands.
        fn count_true_bands(rows: &[bool]) -> usize {
            let mut count = 0;
            let mut prev = false;
            for &r in rows {
                if r && !prev {
                    count += 1;
                }
                prev = r;
            }
            count
        }

        // The glyph-only baseline (no decoration at all) establishes where
        // the glyph body's own ink ends -- everything strictly below that
        // row is decoration-only ink, never glyph-body ink.
        let (gw, gh, glyph_only_buf) = decode(&render_with(TextDecoration::None));
        let glyph_bottom = bottommost_interior_dark_row(gw, gh, &glyph_only_buf)
            .expect("the plain glyph must paint something on its own");

        let (sw, sh, single_buf) = decode(&render_with(TextDecoration::Single));
        let single_rows_below: Vec<bool> = (glyph_bottom + 1..sh.saturating_sub(1))
            .map(|y| row_has_interior_ink(sw, y, &single_buf))
            .collect();
        assert_eq!(
            count_true_bands(&single_rows_below),
            1,
            "a single underline must paint exactly one contiguous band below \
             the glyph body, got row pattern {single_rows_below:?}"
        );

        let (dw, dh, double_buf) = decode(&render_with(TextDecoration::Double));
        let double_rows_below: Vec<bool> = (glyph_bottom + 1..dh.saturating_sub(1))
            .map(|y| row_has_interior_ink(dw, y, &double_buf))
            .collect();
        assert_eq!(
            count_true_bands(&double_rows_below),
            2,
            "a double underline must paint exactly two separate bands (with a \
             real light gap row between them) below the glyph body, not one \
             thicker band, got row pattern {double_rows_below:?}"
        );
    }

    /// A run's own underline must span **only that run's own glyphs** —
    /// not bleed into a different run continuing the same
    /// `line_index`/pen position (real-file fidelity: `Test_Examples/
    /// pptx/poi_pptx2svg.pptx` slide1's pangram authors `u="sng"` on the
    /// single word "over", not the whole line). Two runs share one line:
    /// the first has no underline, the second (continuing the first's own
    /// ending pen position) does — the underline's own row must have ink
    /// only under the second run's own columns, never the first's.
    #[test]
    fn glyph_run_underline_only_spans_this_runs_own_glyphs_not_a_neighboring_run_sharing_the_line()
    {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 3_810_000, // 400px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (3_810_000, 1_905_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |underline: TextDecoration| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 0,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let no_underline = run_with(TextDecoration::None);
        let underlined = run_with(TextDecoration::Single);

        // Ground truth: the underlined run painted ALONE (at pen start 0)
        // establishes the underline's own row and its own column span.
        let alone_png = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[],
            &[(id, underlined.clone())], font_test_data::AHEM,
        ).expect("renders");
        fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        }
        fn bottommost_interior_dark_row(width: u32, height: u32, buf: &[u8]) -> Option<u32> {
            (1..height.saturating_sub(1)).rev().find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        }
        let (aw, ah, alone_buf) = decode(&alone_png);
        // A row strictly below the glyph body painted alone, without any
        // decoration, tells us where the glyph body's own ink ends.
        let (_, _, glyph_only_buf) = decode(
            &render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[],
                &[(id, no_underline.clone())], font_test_data::AHEM,
            ).expect("renders"),
        );
        let glyph_bottom = bottommost_interior_dark_row(aw, ah, &glyph_only_buf)
            .expect("the plain glyph must paint something on its own");
        let underline_row = bottommost_interior_dark_row(aw, ah, &alone_buf)
            .expect("the underlined run must paint something below its own glyph");
        assert!(
            underline_row > glyph_bottom,
            "sanity: the underline's own row must sit below the glyph body"
        );

        // The real subject: run 0 (no underline) then run 1 (underlined),
        // continuing one pen position on the same line_index.
        let combined = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[],
            &[(id, no_underline), (id, underlined)], font_test_data::AHEM,
        ).expect("renders");
        let (cw, _, combined_buf) = decode(&combined);
        let run0_advance_px = emu_to_px_scaled(glyph.x_advance, SCALE_FX_ONE);
        let run1_start_col = u32::try_from(run0_advance_px).unwrap_or(0);

        let row_has_ink_in = |buf: &[u8], width: u32, y: u32, x_start: u32, x_end: u32| -> bool {
            (x_start.max(1)..x_end.min(width.saturating_sub(1))).any(|x| {
                let i = ((y * width + x) * 4) as usize;
                buf[i] < 200
            })
        };
        assert!(
            !row_has_ink_in(&combined_buf, cw, underline_row, 0, run1_start_col),
            "the underline's own row must have NO ink under run 0's own columns \
             (0..{run1_start_col}) -- run 0 was never underlined"
        );
        assert!(
            row_has_ink_in(&combined_buf, cw, underline_row, run1_start_col, cw),
            "the underline's own row must still have real ink under run 1's own \
             columns ({run1_start_col}..{cw}) -- run 1 WAS underlined"
        );
    }

    /// [`GlyphRunPaint::baseline_shift_pct1000`] (`a:rPr@baseline`,
    /// superscript/subscript): a positive value must move the glyph's own
    /// ink strictly **up** (smaller device y) and a negative value
    /// strictly **down**, relative to the identical run with no shift —
    /// the directional half of App G's "super/subscript percent offset"
    /// row.
    #[test]
    fn glyph_run_positive_baseline_shift_moves_the_glyph_up_negative_moves_it_down() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 2_857_500, // 300px -- tall enough for either shift direction
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 2_857_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let run_with = |baseline_shift_pct1000: i32| GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 1, // away from row 0 so a downward (subscript) shift has room too
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let render_with = |baseline_shift_pct1000: i32| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[(id, run_with(baseline_shift_pct1000))],
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        }
        fn topmost_interior_dark_row(width: u32, height: u32, buf: &[u8]) -> Option<u32> {
            (1..height.saturating_sub(1)).find(|&y| {
                (1..width.saturating_sub(1)).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        }
        let (pw, ph, plain_buf) = decode(&render_with(0));
        let plain_top = topmost_interior_dark_row(pw, ph, &plain_buf)
            .expect("the plain glyph must paint something");
        let (sw, sh, super_buf) = decode(&render_with(50_000)); // +50%
        let super_top = topmost_interior_dark_row(sw, sh, &super_buf)
            .expect("the superscripted glyph must paint something");
        let (bw, bh, sub_buf) = decode(&render_with(-50_000)); // -50%
        let sub_top = topmost_interior_dark_row(bw, bh, &sub_buf)
            .expect("the subscripted glyph must paint something");

        assert!(
            super_top < plain_top,
            "a positive baseline shift (superscript) must move the glyph's own \
             topmost ink strictly up: plain_top={plain_top} super_top={super_top}"
        );
        assert!(
            sub_top > plain_top,
            "a negative baseline shift (subscript) must move the glyph's own \
             topmost ink strictly down: plain_top={plain_top} sub_top={sub_top}"
        );
    }

    /// The correctness rule [`paint_glyph_run`]'s own doc comment states
    /// for superscript/subscript: a run's own baseline shift is a private
    /// paint offset that must **never** become the next same-line run's
    /// own `shared_baseline_y` — the identical "ground truth vs combined"
    /// technique
    /// `a_larger_second_run_sharing_one_line_shares_the_first_runs_own_baseline_not_its_own`
    /// already establishes, applied to baseline shift instead of size.
    #[test]
    fn glyph_run_baseline_shift_never_becomes_the_next_same_line_runs_shared_baseline() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 2_857_500, // 300px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 2_857_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 4000i32; // 40pt
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: xenon_layout::shape::advance_to_emu(
                i64::from(upem),
                i64::from(sz_centipt),
                upem,
            ),
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        let plain_run = GlyphRunPaint {
            width_scale_pct1000: 100_000,
            glyph_zones: None,
            italic_correction: None,
            outline_fit: None,
            text_top_emu: 0,
            line_index: 1,
            sz_centipt,
            color: Rgba8::BLACK,
            bold: false,
            italic: false,
            font_bytes: None,
            underline: TextDecoration::None,
            strike: TextDecoration::None,
            baseline_shift_pct1000: 0,
            line_start_offset_emu: 0,
            line_top_offset_emu: 0,
            baseline_from_line_index: None,
            glyphs: vec![glyph],
            reflection: None,
            text_gradient: None,
            shadow: None,
            highlight: None,
            symbol_bullet: None,
            warp: None,
            text_image: None,
            unhinted_synthetic_bold: false,
        };
        let mut superscripted_run = plain_run.clone();
        superscripted_run.baseline_shift_pct1000 = 50_000; // +50%, a large, unmissable shift

        let render_with = |entries: &[(ObjectId, GlyphRunPaint)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_and_glyph_runs(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                entries,
                font_test_data::AHEM,
            )
            .expect("renders")
        };
        fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            let info = reader.next_frame(&mut buf).expect("decode frame");
            (info.width, info.height, buf)
        }
        fn bottommost_interior_dark_row_in_columns(
            width: u32,
            height: u32,
            buf: &[u8],
            x_start: u32,
            x_end: u32,
        ) -> Option<u32> {
            (1..height.saturating_sub(1)).rev().find(|&y| {
                (x_start.max(1)..x_end.min(width.saturating_sub(1))).any(|x| {
                    let i = ((y * width + x) * 4) as usize;
                    buf[i] < 200
                })
            })
        }

        // Ground truth: the plain (unshifted) run painted alone at
        // line_index 1 -- its own bottommost row.
        let (pw, ph, plain_alone_buf) = decode(&render_with(&[(id, plain_run.clone())]));
        let plain_bottom = bottommost_interior_dark_row_in_columns(pw, ph, &plain_alone_buf, 0, pw)
            .expect("the plain run must paint something on its own");

        // The real subject: the superscripted run first, then the plain
        // run second, sharing line_index 1 -- the plain run's own column
        // range sits to the right of the superscripted glyph's own advance.
        let super_advance_px = emu_to_px_scaled(glyph.x_advance, SCALE_FX_ONE);
        let plain_column_start = u32::try_from(super_advance_px).unwrap_or(0);
        let combined = render_with(&[(id, superscripted_run), (id, plain_run)]);
        let (cw, ch, combined_buf) = decode(&combined);
        let plain_bottom_in_combined =
            bottommost_interior_dark_row_in_columns(cw, ch, &combined_buf, plain_column_start, cw)
                .expect(
                "the plain run must still paint something to the right of the superscripted run",
            );

        assert!(
            plain_bottom_in_combined.abs_diff(plain_bottom) <= 2,
            "the plain second run must sit on the LINE's own real (unshifted) \
             baseline, not the first run's own superscript-shifted baseline: \
             plain_bottom={plain_bottom} plain_bottom_in_combined={plain_bottom_in_combined}"
        );
    }

    /// The whole-pipeline discriminating test for images, mirroring
    /// [`resolved_gradient_reaches_the_backend_and_paints_a_real_transition`]'s
    /// own posture: a resolved image entry reaches the backend, through
    /// the real public entry point, and paints genuine, correctly
    /// mapped pixels — not a crash, not silently ignored, and (via
    /// `images` carrying real *encoded* PNG bytes, not a hand-built
    /// [`crate::backend::ImagePaint`]) proving the decode step this
    /// function's own doc comment says happens at this layer actually
    /// runs.
    #[test]
    fn image_reaches_the_backend_through_the_richest_entry_point_and_paints_real_pixels() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        // A real, small, encoded PNG (2x2, solid opaque red) -- built
        // with the same `png::Encoder` this crate's own output path
        // uses, not a pre-made fixture file.
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            let red_pixels = [255u8, 0, 0, 255].repeat(4);
            writer
                .write_image_data(&red_pixels)
                .expect("valid image data");
        }
        let without_images_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
            )
            .expect("renders with no images");
        let with_images_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[(id, png_bytes, ImageCrop::NONE)],
            )
            .expect("renders with a resolved, real-encoded PNG image");
        let decode = |bytes: &[u8]| -> Vec<u8> {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let without = decode(&without_images_png);
        let with = decode(&with_images_png);
        // The shape's own default hairline stroke paints in both
        // renders (unrelated to images) -- sample well inside the
        // shape's own interior, away from that border, where only the
        // image itself could ever paint anything.
        let idx = ((20 * 40 + 20) * 4) as usize; // (20, 20), center-ish
        assert_eq!(
            &without[idx..idx + 4],
            &[255, 255, 255, 255],
            "sanity: with no image resolved, the shape's own interior stays \
             the white background"
        );
        assert_eq!(
            &with[idx..idx + 4],
            &[255, 0, 0, 255],
            "a resolved, real-encoded PNG image must actually decode and paint \
             its own real red pixels, not just be accepted and ignored"
        );
    }

    /// The outer-drop-shadow paint op ([`paint_outer_shadow`], reached
    /// through the new richest `..._background_image_line_ends_and_shadows`
    /// entry point): a filled 20x20px shape at (10,10) on a 40x40 white canvas,
    /// with the real Office default theme's own shadow parameters
    /// (`dist` 23000 EMU = 2.415px straight down, `blurRad` 40000 EMU =
    /// 4.199px) at 50% black, must paint a soft neutral-gray ramp *below*
    /// the shape — real non-canvas pixels strictly outside the shape's
    /// own quad, in the offset direction — that (a) does not exist at all
    /// through the pre-existing shadowless entry point (the red half of
    /// this test's own red-then-green obligation, kept as a permanent
    /// regression guard), (b) fades monotonically to pure white within
    /// `dist + 2σ` (~5.8px), (c) never leaks above the shape's own top
    /// edge beyond the ring stack's `2σ − dist` (~0.9px) overhang, and
    /// (d) never tints the shape's own interior fill.
    #[test]
    fn outer_shadow_paints_a_soft_offset_ramp_below_the_shape_and_never_tints_it() {
        let id = ObjectId::from_key("shadowed#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,                                                    // 40px
            slide_h_emu: 381_000,                                                    // 40px
            shapes: vec![shape("shadowed#1", (95_250, 95_250), (190_500, 190_500))], // (10,10) 20x20px
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 51,
            g: 51,
            b: 204,
            a: 255,
        };
        let shadow = ShadowPaint {
            color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 128,
            },
            dx_emu: 0,
            dy_emu: 23_000,
            blur_emu: 40_000,
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: true,
        };
        let without_shadow_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
                &resolved,
                &[(id, fill)],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None, None,
                &[],
            )
            .expect("renders without shadows");
        let with_shadow_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                &resolved,
                &[(id, fill)],
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None, None,
                &[],
                &[(id, shadow)],
                &[],
                &[],
                &[],
                None,
                &crate::wmf::NoFaces,
                None,
            )
            .expect("renders with a shadow");
        let decode = |bytes: &[u8]| -> Vec<u8> {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let without = decode(&without_shadow_png);
        let with = decode(&with_shadow_png);
        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 40 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        // (a) Red half: below the shape's bottom edge (y=30), the
        // shadowless render stays pure canvas white — the ramp asserted
        // below is genuinely the new paint op's own work.
        assert_eq!(
            px(&without, 20, 33),
            [255, 255, 255, 255],
            "no shadows passed: nothing may paint below the shape"
        );

        // The ramp: a real, neutral-gray, non-canvas pixel strictly
        // outside the shape's own quad, in the offset direction.
        let ramp = px(&with, 20, 33);
        assert_eq!(
            (ramp[0], ramp[3]),
            (ramp[1], 255),
            "shadow pixels are opaque neutral gray (r==g==b) over white"
        );
        assert_eq!(ramp[1], ramp[2], "neutral gray: g==b too");
        assert!(
            ramp[0] > 100 && ramp[0] < 250,
            "row 33 sits inside the falloff: got {ramp:?}"
        );

        // (b) Monotone fade to pure white within dist + 2σ: gray value
        // never decreases going down away from the edge, and rows past
        // ~30 + 2.415 + 2*1.68 = 35.8 are untouched canvas again.
        let mut prev = 0u8;
        for y in 30..=38u32 {
            let v = px(&with, 20, y)[0];
            assert!(
                v >= prev,
                "shadow must only fade with distance: row {y} gray {v} < row {} gray {prev}",
                y - 1
            );
            prev = v;
        }
        assert_eq!(
            px(&with, 20, 37),
            [255, 255, 255, 255],
            "beyond dist + 2σ (+1px margin) the canvas is untouched"
        );

        // (c) The straight-down offset never casts above the shape: the
        // outermost ring overhangs the top edge by at most 2σ − dist
        // (~0.9px), so 2px above the edge is already untouched canvas.
        assert_eq!(
            px(&with, 20, 8),
            [255, 255, 255, 255],
            "a dir=90° shadow must not paint 2px above the shape's top edge"
        );

        // (d) The shape's own interior fill is byte-identical with and
        // without the shadow — an outer shadow never tints the shape.
        assert_eq!(px(&with, 20, 20), [51, 51, 204, 255]);
        assert_eq!(px(&without, 20, 20), [51, 51, 204, 255]);
    }

    /// The rotated extension of
    /// [`outer_shadow_paints_a_soft_offset_ramp_below_the_shape_and_never_tints_it`]
    /// — the exact gap that test's v1 scope note disclosed (a rotated
    /// quad painted no shadow at all). A 20x20px square rotated 45°
    /// (a diamond) with the same real-theme shadow must now paint (a) a
    /// gray ramp below the diamond's own *bottom vertex* — pixels the
    /// shadowless render leaves pure white; written and run RED against
    /// the pre-fix axis-aligned gate before the parallelogram-ring fix
    /// existed — and (b) **nothing** at the diamond AABB's own bottom-
    /// right corner region, which the true rotated silhouette never
    /// reaches: the one assertion that distinguishes real parallelogram
    /// rings from the rejected paint-the-AABB's-shadow fallback, which
    /// would blanket that corner in gray.
    /// `a:glow` paints a coloured halo OUTSIDE the shape, never inside
    /// it, and that halo fades with distance and stops at about `@rad`.
    ///
    /// Four separate claims, because each is a way the effect could be
    /// wrong independently: nothing changes inside the silhouette (the
    /// shape's own opaque fill must cover the stack's inner half), the
    /// halo is the authored COLOUR (not the shadow's neutral grey), it
    /// is monotonically fainter further out, and it is gone by `@rad`.
    ///
    /// A 40px square at the middle of a 160px canvas with a 40px red
    /// glow, so every sample below has room on all sides.
    #[test]
    fn paint_glow_paints_a_fading_coloured_halo_outside_the_shape_only() {
        const CANVAS: u32 = 160;
        let id = ObjectId::from_key("glow#1");
        let off = (571_500i64, 571_500i64); // 60px
        let ext = (381_000i64, 381_000i64); // 40px
        let shape = ResolvedShape {
            id,
            transform: Affine2Fx::IDENTITY.compose(&shape_local_transform(
                off.0, off.1, ext.0, ext.1, 0, false, false,
            )),
            local_off: off,
            local_ext: ext,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        };
        let resolved = ResolvedScene {
            slide_w_emu: 1_524_000, // 160px
            slide_h_emu: 1_524_000,
            shapes: vec![shape],
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        };
        let glow = GlowPaint {
            color: Rgba8 {
                r: 255,
                g: 0,
                b: 0,
                a: 242, // the fixture's own 95%
            },
            rad_emu: 381_000, // 40px
        };
        let render = |glows: &[(ObjectId, GlowPaint)]| -> Vec<u8> {
            let png_bytes =
                render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                    &resolved,
                    &[(id, fill)],
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    None,
                    None,
                    None, None, None,
                    &[],
                    &[],
                    glows,
                    &[],
                    &[],
                    None,
                    &crate::wmf::NoFaces,
                    None,
                )
                .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let without = render(&[]);
        let with = render(&[(id, glow)]);
        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * CANVAS + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        // (a) Inside the shape: byte-identical. An outer glow that showed
        // through its own caster would be visible here immediately.
        for (x, y) in [(70u32, 70u32), (80, 80), (90, 90), (62, 78)] {
            assert_eq!(
                px(&with, x, y),
                px(&without, x, y),
                "({x},{y}) is inside the square -- the glow must not reach it"
            );
        }

        // (b) Just outside the left edge (the square spans x 60..100):
        // white without the glow, and really red with it.
        assert_eq!(
            px(&without, 56, 80),
            [255, 255, 255, 255],
            "no glow passed: the canvas stays white outside the square"
        );
        let near = px(&with, 56, 80);
        assert!(
            near[0] > near[1] && near[1] == near[2] && near[0] > 200,
            "the halo must carry the AUTHORED colour (red: r high, g==b low), \
             not a neutral shadow grey: {near:?}"
        );
        assert!(
            near[1] < 200,
            "and must actually tint the white canvas: {near:?}"
        );

        // (c) Monotonically fainter outward. `g` rises back toward 255 as
        // the red coverage drops, so it is the cleanest single channel to
        // read the ramp off.
        let g_at = |dx: u32| px(&with, 60 - dx, 80)[1];
        let (g4, g12, g20, g28) = (g_at(4), g_at(12), g_at(20), g_at(28));
        assert!(
            g4 < g12 && g12 < g20 && g20 < g28,
            "the halo must fade with distance: g at 4/12/20/28px out = \
             {g4}/{g12}/{g20}/{g28}"
        );

        // (d) Gone by `@rad`. The outermost ring sits at 0.833 x rad
        // (`paint_glow`'s own doc comment), so a sample a clear margin
        // past 40px must be untouched canvas.
        assert_eq!(
            px(&with, 60 - 44, 80),
            [255, 255, 255, 255],
            "44px out is past the authored 40px radius -- nothing may paint"
        );

        // (e) A zero radius and a fully transparent colour are both real
        // authored cases and both paint nothing at all (REL-REQ-5:
        // degenerate input degrades to "no effect", never to a spike).
        for degenerate in [
            GlowPaint { rad_emu: 0, ..glow },
            GlowPaint {
                color: Rgba8 { a: 0, ..glow.color },
                ..glow
            },
        ] {
            assert_eq!(
                render(&[(id, degenerate)]),
                without,
                "a degenerate glow must render byte-identically to no glow \
                 at all: {degenerate:?}"
            );
        }
    }

    /// A shape's shadow is the shadow of its fill AND its outline: a 20x20 px box at (10,10) with a 4 px line (the line
    /// straddles the edge, 2 px each side) and a hard shadow 3 px straight down reaches y = 30 + 2 + 3 = 35, not 33.
    /// PowerPoint's export of a SmartArt box with a 4 px white line, blur 4.2 px and dist 2.1 px has its shadow's edge
    /// 2.2 px past the line's OUTER edge; the silhouette without the line put it 2 px short.
    #[test]
    fn a_shapes_shadow_includes_half_the_width_of_its_outline() {
        let id = ObjectId::from_key("shadowed_outlined#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape(
                "shadowed_outlined#1",
                (95_250, 95_250),
                (190_500, 190_500),
            )],
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 51,
            g: 51,
            b: 204,
            a: 255,
        };
        let line = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let shadow = ShadowPaint {
            color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            dx_emu: 0,
            dy_emu: 28_575, // 3 px
            blur_emu: 0,
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: true,
        };
        let render = |strokes: &[(ObjectId, Rgba8)], widths: &[(ObjectId, i64)]| {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                &resolved,
                &[(id, fill)],
                &[],
                &[],
                strokes,
                widths,
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None, None,
                &[],
                &[(id, shadow)],
                &[],
                &[],
                &[],
                None,
                &crate::wmf::NoFaces,
                None,
            )
            .expect("renders")
        };
        let decode = |bytes: &[u8]| -> Vec<u8> {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 3] {
            let i = ((y * 40 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2]]
        };
        let outlined = decode(&render(&[(id, line)], &[(id, 4 * 9_525)]));
        // The line paints rows 28..32 at the box's bottom; the shadow shows below it, out to row 35.
        assert_eq!(
            px(&outlined, 20, 33),
            [0, 0, 0],
            "inside the shadow of fill + line"
        );
        assert_eq!(
            px(&outlined, 20, 34),
            [0, 0, 0],
            "inside the shadow of fill + line"
        );
        assert_eq!(px(&outlined, 20, 35), [255, 255, 255], "past it");
        // With no outline the shadow stops where the fill's own offset silhouette does: row 33.
        let plain = decode(&render(&[], &[]));
        assert_eq!(px(&plain, 20, 32), [0, 0, 0]);
        assert_eq!(
            px(&plain, 20, 33),
            [255, 255, 255],
            "no line, no extra reach"
        );
    }

    /// PowerPoint's blur is a Gaussian of sigma = blurRad / 3 (a rectangle's shadow edge, fitted at blurRad 4, 8, 16 and 24 px
    /// and at six fractional radii in the export: 1.34, 2.65, 5.28, 7.98 px).
    #[test]
    fn a_shadows_gaussian_sigma_is_a_third_of_its_blur_radius() {
        for (blur_px, want) in [(4.0_f32, 1.333), (8.0, 2.667), (16.0, 5.333), (24.0, 8.0)] {
            assert!((shadow_sigma_px(blur_px) - want).abs() < 0.01, "{blur_px}");
        }
        assert_eq!(shadow_sigma_px(0.0), 0.0);
    }

    /// The coverage-weighted centroid of a black square of `side_px` rotated by `rot_60kdeg` about the whole-pixel centre `(60, 60)` of a 120 px
    /// slide, as this engine renders it.
    fn rotated_square_centroid(side_px: i64, rot_60kdeg: i32) -> (f64, f64) {
        let id = ObjectId::from_key("spun#1");
        let to_emu = |px: i64| px * EMU_PER_PX_AT_SCALE_1;
        let off = (to_emu(60 - side_px / 2), to_emu(60 - side_px / 2));
        let ext = (to_emu(side_px), to_emu(side_px));
        let transform = Affine2Fx::IDENTITY.compose(&shape_local_transform(
            off.0, off.1, ext.0, ext.1, rot_60kdeg, false, false,
        ));
        let spun = ResolvedShape {
            id,
            transform,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: i64::from(rot_60kdeg),
            flip_h: false,
            flip_v: false,
        };
        let resolved = ResolvedScene {
            slide_w_emu: 120 * EMU_PER_PX_AT_SCALE_1,
            slide_h_emu: 120 * EMU_PER_PX_AT_SCALE_1,
            shapes: vec![spun],
            notes: vec![],
            child_space_scales: vec![],
        };
        let black = Rgba8 {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        };
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                &resolved,
                &[(id, black)],
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None, None,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                &crate::wmf::NoFaces,
                None,
            )
            .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let (mut mass, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64);
        for y in 0..120usize {
            for x in 0..120usize {
                let w = (255.0 - f64::from(buf[(y * 120 + x) * 4])) / 255.0;
                mass += w;
                sx += w * (x as f64 + 0.5);
                sy += w * (y as f64 + 0.5);
            }
        }
        (sx / mass, sy / mass)
    }

    /// **A shape rotated by anything but a multiple of 90 degrees is not snapped to the pixel grid, and PowerPoint draws it `(+3/32, +5/32)` px
    /// from where its exact geometry puts it.** `tools/ppt-calibration/gen_rot_offset_decks.py` rotates squares, ellipses, triangles and diamonds
    /// 5 to 85 degrees about whole-pixel centres (40 and 60 px): the export's coverage-weighted centroid is `(+0.093, +0.156)` from the exact one
    /// at every angle (+-0.01; a 45 degree square alone reads `(+0.063, +0.126)`), while an axis-aligned shape just lands on whole pixels
    /// (`gen_shape_aa_decks.py`). This engine put a rotated shape's four corners on whole pixels, a jitter of about 0.1 px, and no offset.
    #[test]
    fn a_rotated_shape_sits_three_thirty_seconds_right_and_five_down_of_its_exact_geometry() {
        for (side, rot_deg) in [(40, 15), (40, 30), (40, 75), (60, 15), (60, 20), (60, 50)] {
            let (cx, cy) = rotated_square_centroid(side, rot_deg * 60_000);
            assert!(
                (cx - 60.093_75).abs() < 0.02 && (cy - 60.156_25).abs() < 0.02,
                "{side} px square rotated {rot_deg} degrees has its centroid at ({cx:.3}, {cy:.3}), PowerPoint's is (60.094, 60.156)"
            );
        }
    }

    /// The staircase an export that rounds the slide's height up puts on a shape's edges, from `gen_odd_scan_decks.py`: a quarter pixel up to row 339, a
    /// half to 679, three quarters after, the step landing on the row itself.
    #[test]
    fn the_odd_height_offset_steps_a_quarter_pixel_every_340_rows() {
        for (y, want) in [
            (0.0, 0.25),
            (113.0, 0.25),
            (333.0, 0.25),
            (339.0, 0.25),
            (340.0, 0.5),
            (491.0, 0.5),
            (679.0, 0.5),
            (680.0, 0.75),
            (793.0, 0.75),
        ] {
            assert!(
                (odd_height_row_offset(y) - want).abs() < 1e-6,
                "row {y}: got {}, want {want}",
                odd_height_row_offset(y)
            );
        }
        // A rect whose two edges straddle a step is a quarter pixel taller (the scan's 8 px rect at row 335).
        let quad = QuadPath {
            corners: [(10.0, 335.0), (50.0, 335.0), (50.0, 343.0), (10.0, 343.0)],
        };
        let moved = odd_height_quad(&quad);
        assert!(
            (moved.corners[0].1 - 335.25).abs() < 1e-6 && (moved.corners[2].1 - 343.5).abs() < 1e-6
        );
        assert!((moved.corners[0].0 - 10.0).abs() < 1e-6, "x is untouched");
    }

    /// Only a canvas taller than the slide takes it: 605 px for 5,759,450 EMU (604.67 px) and 794 for 793.67 px do; 595 for 595.17 (rounded down), a slide
    /// that is a whole number of pixels, and a render at any other scale do not.
    #[test]
    fn the_odd_height_offset_applies_only_when_the_canvas_rounds_the_slide_up() {
        assert!(canvas_rounds_height_up(5_759_450, 605, SCALE_FX_ONE));
        assert!(canvas_rounds_height_up(7_559_675, 794, SCALE_FX_ONE));
        assert!(!canvas_rounds_height_up(5_668_963, 595, SCALE_FX_ONE));
        assert!(!canvas_rounds_height_up(6_858_000, 720, SCALE_FX_ONE));
        assert!(!canvas_rounds_height_up(5_759_450, 1210, SCALE_FX_ONE * 2));
    }

    #[test]
    fn outer_shadow_follows_a_rotated_quads_true_silhouette_not_its_aabb() {
        let id = ObjectId::from_key("spun#1");
        let to_emu = |px: i64| px * EMU_PER_PX_AT_SCALE_1;
        let off = (to_emu(20), to_emu(20));
        let ext = (to_emu(20), to_emu(20));
        let rot_60kdeg: i32 = 2_700_000; // 45 degrees
        let transform = Affine2Fx::IDENTITY.compose(&shape_local_transform(
            off.0, off.1, ext.0, ext.1, rot_60kdeg, false, false,
        ));
        let spun = ResolvedShape {
            id,
            transform,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: i64::from(rot_60kdeg),
            flip_h: false,
            flip_v: false,
        };
        let resolved = ResolvedScene {
            slide_w_emu: 571_500, // 60px
            slide_h_emu: 571_500, // 60px
            shapes: vec![spun],
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 51,
            g: 51,
            b: 204,
            a: 255,
        };
        let shadow = ShadowPaint {
            color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 128,
            },
            dx_emu: 0,
            dy_emu: 23_000,   // 2.415px straight down (real theme dist)
            blur_emu: 40_000, // 4.199px (real theme blurRad)
            sy_pct1000: 100_000,
            kx_60000ths: 0,
            algn_bottom: true,
        };
        let render = |shadows: &[(ObjectId, ShadowPaint)]| -> Vec<u8> {
            let png_bytes =
                render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                    &resolved,
                    &[(id, fill)],
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    None,
                    None,
                    None, None, None,
                    &[],
                    shadows,
                    &[],
                    &[],
                    &[],
                    None,
                    &crate::wmf::NoFaces,
                    None,
                )
                .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let without = render(&[]);
        let with = render(&[(id, shadow)]);
        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 60 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        // (a) Below the diamond's bottom vertex (center (30,30), half-
        // diagonal 14.14 => vertex at y≈44.1; offset silhouette vertex at
        // y≈46.6): the shadowless render is pure white here — and the
        // shadowed render paints a real neutral-gray ramp.
        assert_eq!(
            px(&without, 30, 47),
            [255, 255, 255, 255],
            "no shadows passed: nothing may paint below the diamond's own vertex"
        );
        let ramp = px(&with, 30, 47);
        assert_eq!(
            (ramp[0], ramp[3]),
            (ramp[1], 255),
            "rotated shadow pixels are opaque neutral gray (r==g==b): {ramp:?}"
        );
        assert_eq!(ramp[1], ramp[2], "neutral gray: g==b too: {ramp:?}");
        assert!(
            ramp[0] < 250,
            "a real ramp pixel must be visibly darker than canvas white: {ramp:?}"
        );

        // (b) The diamond's AABB corner region stays untouched: (44, 46)
        // sits inside where the AABB's own offset shadow would fall, but
        // ~9px outside the true rotated silhouette's nearest edge — far
        // past the outermost ring. Gray here would mean the shadow is
        // hanging off the bounding box, not the shape.
        assert_eq!(
            px(&with, 44, 46),
            [255, 255, 255, 255],
            "the shadow must follow the rotated silhouette, never the AABB"
        );

        // (c) The diamond's own interior stays untinted.
        assert_eq!(px(&with, 30, 30), [51, 51, 204, 255]);
        assert_eq!(px(&without, 30, 30), [51, 51, 204, 255]);
    }

    /// The soft-edge paint op ([`paint_soft_edge_fill`], reached through
    /// the richest `..._line_ends_and_shadows` entry point's own
    /// `soft_edges` parameter): a filled 40x40px rect at (10,10) on a
    /// 60x60 white canvas, `rad_emu` ~= 5.25px (deliberately small next to
    /// the shape's own 20px half-extent, so the top and bottom edges'
    /// own feathering never overlaps -- a shape only `~2*rad` tall would
    /// legitimately never reach full opacity anywhere, a real convolution
    /// effect, not a bug; this test's own job is the edge behavior, so it
    /// keeps that overlap out of the picture), must feather its own edge
    /// *inward* only — (a) strictly outside the shape, and even exactly on
    /// its own nominal edge, stays pure canvas white — no outward bleed at
    /// all (the empirical finding [`paint_soft_edge_fill`]'s own doc
    /// comment discloses); (b) coverage rises monotonically moving further
    /// inward from the edge, within a small antialiasing tolerance (a
    /// ring's own rasterized boundary can sit close enough to a sampled
    /// integer row to blend partially rather than fully, right at that one
    /// transition); (c) deep inside (well past `2*rad` from every edge)
    /// the fill reaches true full opacity, byte-identical to the crisp
    /// (non-soft-edge) render — not the ~2.3% short asymptote a naive
    /// reuse of `paint_outer_shadow`'s own ring table alone would leave
    /// (the `last_ring` snap-to-`peak` fix this function's own doc
    /// comment discloses).
    #[test]
    fn soft_edge_fill_feathers_a_rects_own_edge_inward_never_bleeding_outward() {
        let id = ObjectId::from_key("softedge#1");
        let resolved = ResolvedScene {
            slide_w_emu: 571_500,                                                    // 60px
            slide_h_emu: 571_500,                                                    // 60px
            shapes: vec![shape("softedge#1", (95_250, 95_250), (381_000, 381_000))], // (10,10) 40x40px
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 51,
            g: 51,
            b: 204,
            a: 255,
        };
        let rad_emu = 50_000; // ~5.25px
        let render = |soft_edges: &[(ObjectId, SoftEdgePaint)]| -> Vec<u8> {
            let png_bytes =
                render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                    &resolved,
                    &[(id, fill)],
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    None,
                    None,
                    None, None, None,
                    &[],
                    &[],
                    &[],
                    soft_edges,
                    &[],
                    None,
                    &crate::wmf::NoFaces,
                    None,
                )
                .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let crisp = render(&[]);
        let soft = render(&[(id, SoftEdgePaint { rad_emu })]);
        let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 60 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        // Sanity: the crisp render's top edge sits exactly at row 10 (no
        // partial-coverage AA row to confuse the comparison below).
        assert_eq!(px(&crisp, 30, 9), [255, 255, 255, 255]);
        assert_eq!(px(&crisp, 30, 10), [51, 51, 204, 255]);

        // (a) No outward bleed at all: strictly outside the shape, and
        // even the row exactly on its own nominal edge, stay pure white.
        assert_eq!(
            px(&soft, 30, 9),
            [255, 255, 255, 255],
            "1px outside the shape must never show any soft-edge tint"
        );
        assert_eq!(
            px(&soft, 30, 10),
            [255, 255, 255, 255],
            "the shape's own nominal edge itself carries negligible alpha \
             (Phi(-2.5) ~= 0.6%) -- rounds to fully transparent"
        );

        // (b) Monotonic rise (R channel falls) moving inward from the
        // edge toward the shape's own center (row 30), within a small
        // antialiasing tolerance at ring-boundary transitions.
        let mut prev = 255i16;
        for y in 10..=30u32 {
            let v = i16::from(px(&soft, 30, y)[0]);
            assert!(
                v <= prev + 4,
                "coverage must only grow moving inward: row {y} R={v} > row {} R={prev}",
                y - 1
            );
            prev = v;
        }

        // (c) Deep inside (row 30, the shape's own center, 20px from the
        // top edge and 20px from every other edge too -- well past
        // 2*rad ~= 10.5px), soft-edge and crisp must be byte-identical:
        // true full opacity, not a ~2.3% short asymptote.
        assert_eq!(px(&soft, 30, 30), [51, 51, 204, 255]);
        assert_eq!(px(&crisp, 30, 30), [51, 51, 204, 255]);
    }

    /// [`paint_soft_edge_fill`]'s own straight-edge-polygon dispatch
    /// (`crate::backend::quad_polygon_device_points`, the diamond's *true*
    /// device-space vertices, not `quad`'s bounding corners): a diamond
    /// preset inscribed in a 20x20px box at (10,10) must feather along its
    /// own diagonal edges only — a point safely outside the true rhombus
    /// but well inside its bounding box (where a wrongly-box-based ring
    /// approximation would still paint a faint tint) must stay pure white,
    /// while the diamond's own deep interior reaches true full opacity.
    #[test]
    fn soft_edge_fill_follows_a_diamonds_own_silhouette_not_its_aabb() {
        let id = ObjectId::from_key("softedge_diamond#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            // (10,10), 20x20px box -- diamond vertices at top (20,10),
            // right (30,20), bottom (20,30), left (10,20).
            shapes: vec![shape(
                "softedge_diamond#1",
                (95_250, 95_250),
                (190_500, 190_500),
            )],
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 51,
            g: 51,
            b: 204,
            a: 255,
        };
        // 2px -- small enough that the deepest ring's own footprint
        // (~1.8*rad = 3.6px) stays well inside the diamond's own ~7.07px
        // perpendicular inradius (10/sqrt(2), the distance from center
        // (20,20) to any of its four edge lines), so the degenerate-ring
        // guard never trips and the center reaches true full opacity.
        let rad_emu = 19_050;
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                &resolved,
                &[(id, fill)],
                &[(id, PathKind::Diamond)],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None, None,
                &[],
                &[],
                &[],
                &[(id, SoftEdgePaint { rad_emu })],
                &[],
                None,
                &crate::wmf::NoFaces,
                None,
            )
            .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 40 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        // (11, 11) sits well inside the 20x20 bounding box (whose own
        // corner is (10,10)) but ~5.7px outside the true diamond's
        // nearest edge (the line x+y=30, since 11+11=22 < 30): a
        // box-based ring approximation would still paint a faint tint
        // there (its own least-deflated ring alone spans nearly the whole
        // box); the true-silhouette approximation must not.
        assert_eq!(
            px(11, 11),
            [255, 255, 255, 255],
            "a point outside the true diamond but inside its AABB must stay \
             untouched -- proves the ring stack follows the diamond's own \
             vertices, not its bounding box"
        );

        // Deep in the diamond's own center: true full opacity.
        assert_eq!(px(20, 20), [51, 51, 204, 255]);
    }

    /// `rad_emu <= 0` (an authored-but-zero radius) degrades to the exact
    /// crisp hard edge, byte-identical to no soft edge at all — the
    /// `paint_scene`-level dispatch gate ([`paint_scene`]'s own doc
    /// comment: `rad_emu > 0`), not [`paint_soft_edge_fill`]'s own
    /// internal `rad_px <= 0.0` fallback (never reached through this
    /// path, since the gate keeps a non-positive radius from calling in
    /// at all) — mirrors `paint_outer_shadow`'s identical `blur_emu = 0`
    /// degrade one layer up.
    #[test]
    fn soft_edge_fill_zero_radius_degrades_to_the_crisp_hard_edge() {
        let id = ObjectId::from_key("softedge_zero#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape(
                "softedge_zero#1",
                (95_250, 95_250),
                (190_500, 190_500),
            )],
            notes: vec![],
            child_space_scales: vec![],
        };
        let fill = Rgba8 {
            r: 51,
            g: 51,
            b: 204,
            a: 255,
        };
        let render = |soft_edges: &[(ObjectId, SoftEdgePaint)]| -> Vec<u8> {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
                &resolved,
                &[(id, fill)],
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None, None,
                &[],
                &[],
                &[],
                soft_edges,
                &[],
                None,
                &crate::wmf::NoFaces,
                None,
            )
            .expect("renders")
        };
        let crisp = render(&[]);
        let zero_rad = render(&[(id, SoftEdgePaint { rad_emu: 0 })]);
        assert_eq!(
            crisp, zero_rad,
            "rad_emu = 0 must render byte-identical to no soft edge at all"
        );
    }

    /// A real, small, encoded 2x2 PNG whose own top-left pixel is opaque
    /// red and every other pixel is opaque white -- deliberately
    /// non-uniform (unlike the solid-color fixtures above) so a tiled
    /// render and a stretched render of the *same* image produce
    /// genuinely different pixels at the same canvas coordinate, which a
    /// solid color could never distinguish.
    fn red_corner_2x2_png() -> Vec<u8> {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            #[rustfmt::skip]
            let pixels: [u8; 16] = [
                255, 0, 0, 255,      255, 255, 255, 255,
                255, 255, 255, 255,  255, 255, 255, 255,
            ];
            writer.write_image_data(&pixels).expect("valid image data");
        }
        png_bytes
    }

    /// Renders an 8x8px canvas (`76_200` EMU/side at scale 1.0) whose
    /// background is [`red_corner_2x2_png`], with `tile` passed straight
    /// through to the real, richest PNG entry point's own new
    /// `background_tile` parameter -- decodes the result back to raw
    /// RGBA8 for per-pixel assertions.
    fn render_bg_tile_test_canvas(tile: Option<&BgTileInfo>) -> Vec<u8> {
        render_bg_tile_test_canvas_with_image(tile, &red_corner_2x2_png())
    }

    /// [`render_bg_tile_test_canvas`]'s own explicit-image sibling, so a
    /// test can vary the background image's *metadata* (its declared
    /// physical resolution) and not just the `a:tile` parameters.
    fn render_bg_tile_test_canvas_with_image(tile: Option<&BgTileInfo>, image: &[u8]) -> Vec<u8> {
        let resolved = ResolvedScene {
            slide_w_emu: 76_200, // 8px
            slide_h_emu: 76_200, // 8px
            shapes: vec![],
            notes: vec![],
            child_space_scales: vec![],
        };
        let png_bytes =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                Some(image),
                tile,
                None, None, None,
                &[],
            )
            .expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().expect("valid PNG");
        assert_eq!(reader.info().width, 8);
        assert_eq!(reader.info().height, 8);
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        buf
    }

    fn px(buf: &[u8], x: u32, y: u32) -> &[u8] {
        let i = ((y * 8 + x) * 4) as usize;
        &buf[i..i + 4]
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];

    /// The real, motivating fix (`Test_Examples/pptx/poi_pptx2svg.pptx`
    /// slide1's own `a:tile tx="0" ty="0" sx="100000" sy="100000"
    /// flip="none" algn="tl"`): with `background_tile` `Some` at 100%
    /// scale and zero phase, the 2x2 source image repeats every 2 device
    /// px in both axes, `tl`-anchored, across the whole canvas -- not
    /// stretched once across all 8. Every tile's own top-left pixel (the
    /// only red source pixel) must land at `(0,0)`, `(2,0)`, `(4,0)`,
    /// `(6,0)`, `(0,2)`, ... i.e. wherever `x % 2 == 0 && y % 2 == 0`;
    /// every other pixel must stay white.
    #[test]
    fn background_tile_paints_a_repeating_grid_not_one_stretched_image() {
        let tile = BgTileInfo {
            sx_pct1000: 100_000,
            sy_pct1000: 100_000,
            tx_emu: 0,
            ty_emu: 0,
        };
        let buf = render_bg_tile_test_canvas(Some(&tile));
        for y in 0..8u32 {
            for x in 0..8u32 {
                let expected = if x % 2 == 0 && y % 2 == 0 { RED } else { WHITE };
                assert_eq!(
                    px(&buf, x, y),
                    &expected,
                    "pixel ({x},{y}): a correctly tiled 2x2-native-size image on an \
                     8x8 canvas must repeat its own red top-left corner every 2px, \
                     not just once near the canvas's own top-left corner"
                );
            }
        }
    }

    /// The negative control [`background_tile_paints_a_repeating_grid_not_one_stretched_image`]
    /// needs: `background_tile = None` (no authored `a:tile`, or an
    /// authored `a:stretch` -- `xenon_core::theme::bg_blip_fill_tile`
    /// returns `None` for both) must keep this module's own pre-existing
    /// behavior, stretching the whole 2x2 source once across the full 8x8
    /// canvas. `(6, 6)` is the discriminating sample: under real tiling
    /// (the test above) it is the *next tile's own* red corner; under a
    /// stretch, device px `(6, 6)` maps to source-local `(1.5, 1.5)` --
    /// deep in the image's own white bottom-right quadrant -- so it must
    /// stay white here.
    #[test]
    fn background_tile_none_keeps_the_pre_existing_stretch_behavior() {
        let buf = render_bg_tile_test_canvas(None);
        assert_eq!(
            px(&buf, 6, 6),
            &WHITE,
            "with no tile info at all, (6,6) must be the stretched image's own \
             white bottom-right region, not a repeated red tile corner"
        );
        assert_eq!(
            px(&buf, 0, 0),
            &RED,
            "sanity: the canvas's own true top-left corner still samples the \
             source image's own red corner either way"
        );
    }

    /// A 2x2 PNG whose own `pHYs` chunk declares 1890 px/m (48.006
    /// DPI, half of 96) -- so each image pixel is *two* device pixels
    /// wide at scale 1.0 and the tile's own native repeat period is
    /// 4 device px, not 2.
    fn red_corner_2x2_png_at_half_dpi() -> Vec<u8> {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_pixel_dims(Some(png::PixelDimensions {
                xppu: 1890,
                yppu: 1890,
                unit: png::Unit::Meter,
            }));
            let mut writer = encoder.write_header().expect("valid header");
            #[rustfmt::skip]
            let pixels: [u8; 16] = [
                255, 0, 0, 255,      255, 255, 255, 255,
                255, 255, 255, 255,  255, 255, 255, 255,
            ];
            writer.write_image_data(&pixels).expect("valid image data");
        }
        png_bytes
    }

    /// ECMA-376 `a:tile`'s repeat period is the image's own **native**
    /// size, and native size is what the image's bytes declare as their
    /// physical resolution -- not a bare pixel count at an assumed 96
    /// DPI. Same 8x8 canvas and same 2x2 red-corner image as
    /// [`background_tile_paints_a_repeating_grid_not_one_stretched_image`],
    /// but the PNG now carries `pHYs` at half of 96 DPI, so the grid must
    /// repeat every **4** device px instead of 2.
    ///
    /// `(5, 5)` is the discriminating sample and the reason this test
    /// cannot pass by accident: under the old 96-DPI-assumed 2px period
    /// it is a tile's own local `(1, 1)` -- the source image's white
    /// bottom-right pixel. Under the correct 4px period it is tile
    /// `(1, 1)`'s local `(1, 1)`, which lands inside the source's *red*
    /// top-left pixel (magnified 2x). The assertion is on channel
    /// dominance rather than an exact triple because a magnifying map
    /// samples through [`image_filter_quality`]'s own bicubic filter,
    /// whose interpolated values near a hard colour edge are not the
    /// source triples exactly.
    #[test]
    fn background_tile_period_follows_the_image_s_declared_dpi_not_96() {
        let tile = BgTileInfo {
            sx_pct1000: 100_000,
            sy_pct1000: 100_000,
            tx_emu: 0,
            ty_emu: 0,
        };
        let buf = render_bg_tile_test_canvas_with_image(Some(&tile), &red_corner_2x2_png_at_half_dpi());
        let reddish = |x: u32, y: u32| {
            let p = px(&buf, x, y);
            p[0] > 200 && p[1] < 128 && p[2] < 128
        };
        for (x, y) in [(0u32, 0u32), (1, 1), (4, 4), (5, 5), (0, 4), (5, 1)] {
            assert!(
                reddish(x, y),
                "pixel ({x},{y}) = {:?}: a 2x2 image declaring half of 96 DPI must                  tile with a 4px period, putting this pixel inside a tile's own                  magnified red top-left quadrant",
                px(&buf, x, y)
            );
        }
        for (x, y) in [(3u32, 3u32), (7, 7), (3, 7)] {
            assert!(
                !reddish(x, y),
                "pixel ({x},{y}) = {:?}: this is the white three-quarters of a 4px                  tile and must not be painted red",
                px(&buf, x, y)
            );
        }
    }

    /// REL-REQ-5: a degenerate authored `sx`/`sy` (here, `1` -- 0.001%,
    /// far below any sane percentage) must never hang or panic computing
    /// a tile grid -- [`paint_tiled_background`]'s own `tile_w_px <= 0`
    /// guard catches the resulting near-zero device-pixel tile size and
    /// signals its caller to fall back to the ordinary stretch path
    /// instead, byte-for-byte identical to passing `background_tile =
    /// None` outright.
    #[test]
    fn background_tile_with_a_degenerate_scale_falls_back_to_stretch_without_crashing() {
        let tile = BgTileInfo {
            sx_pct1000: 1,
            sy_pct1000: 1,
            tx_emu: 0,
            ty_emu: 0,
        };
        let degenerate = render_bg_tile_test_canvas(Some(&tile));
        let no_tile = render_bg_tile_test_canvas(None);
        assert_eq!(
            degenerate, no_tile,
            "a tile scale so small it rounds to a zero/negative device-pixel tile \
             size must fall back to the exact pre-existing stretch render, not \
             paint a degenerate/partial grid"
        );
    }

    /// RN-REQ-17's own "fill then stroke" paint order, extended to
    /// images: a picture's own resolved stroke color must still paint
    /// *on top of* its image content, not be masked by it (the image
    /// paints where a shape's `fill` normally would; the stroke, a
    /// border, still needs to remain visible on top). The previous test
    /// only ever exercised the shape's own *default* hairline black
    /// stroke, sampled deliberately away from the border -- this test
    /// uses a genuinely resolved, non-default stroke color and width,
    /// and samples *inside* the stroke's own band specifically, so a
    /// future accidental reorder of the image-paint step to run after
    /// (instead of before) the fill/stroke `match kind` block would
    /// fail this test even though it would leave every other existing
    /// test green.
    #[test]
    fn image_paints_first_so_a_resolved_stroke_still_shows_on_top_of_it() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        // A real, solid opaque BLUE PNG -- chosen to contrast clearly
        // with the RED stroke below.
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            let blue_pixels = [0u8, 0, 255, 255].repeat(4);
            writer
                .write_image_data(&blue_pixels)
                .expect("valid image data");
        }
        let red = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        // 8px-wide stroke (76_200 EMU at scale 1.0, the same width this
        // file's own `resolved_stroke_width_darkens_more_pixels_...`
        // test already uses) -- wide enough to sample reliably well
        // inside its own band, clear of antialiasing.
        let png_bytes_result =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[(id, red)],
                &[(id, 76_200i64)],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[(id, png_bytes, ImageCrop::NONE)],
            )
            .expect("renders with both a resolved image and a resolved stroke");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes_result.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 40 + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        let near_edge = px(2, 20); // well inside the 8px stroke band
        let center = px(20, 20); // well inside, past the stroke
        assert!(
            near_edge[0] > near_edge[2],
            "the resolved red stroke must paint on top of the image near the \
             shape's own edge, not be hidden underneath it: {near_edge:?}"
        );
        assert!(
            center[2] > center[0],
            "the image's own blue must still show through at the shape's own \
             interior, past the stroke's own band: {center:?}"
        );
    }

    /// RN-INV-1 (identical input -> byte-identical PNG) re-verified with
    /// a genuinely resolved, real-encoded image present — the same
    /// posture `rendering_twice_with_multiple_glyph_runs_is_byte_identical`
    /// already established for text: every other determinism test in
    /// this module renders an image-free scene, so none of them can
    /// catch nondeterminism introduced by this diff's own new per-pixel
    /// arithmetic (`crate::image::decode_png`'s integer premultiplication,
    /// `quad_image_transform`'s affine build, or `tiny_skia::Pattern`
    /// with the scale-chosen `FilterQuality` at the backend --
    /// `crate::backend::image_filter_quality`, whose own doc comment
    /// records why neither branch can vary across runs or machines).
    #[test]
    fn rendering_twice_with_a_resolved_image_is_byte_identical() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 3, 3);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            // 3x3, varied per-pixel colors/alphas -- not a flat fill, so
            // the sampling filter and premultiplication both have real,
            // non-trivial work to do identically on each call.
            let pixels: Vec<u8> = (0..9)
                .flat_map(|i| [(i * 25) as u8, (255 - i * 20) as u8, 128, (i * 28) as u8])
                .collect();
            writer.write_image_data(&pixels).expect("valid image data");
        }
        let entries = [(id, png_bytes, ImageCrop::NONE)];
        let render_once = || {
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &entries,
            )
            .expect("renders")
        };
        assert_eq!(
            render_once(),
            render_once(),
            "RN-INV-1: identical input, including a genuinely resolved, \
             real-encoded image, must render byte-identical PNG bytes"
        );
    }

    /// A shape's own `images` entry must win over a `fills` entry
    /// sharing the same `ObjectId` — not merely because
    /// `xenon-core::theme` never actually produces both for one shape
    /// today (a different-crate invariant this function's own logic
    /// does not itself see), but as a real, directly tested property of
    /// `render_scene_png_core` itself. Constructs the combination no
    /// real caller can produce today, the same "prove it at the layer
    /// that actually enforces it, not just at the layer that happens
    /// not to violate it" posture
    /// `multiple_glyph_run_entries_sharing_one_shape_id_all_paint_in_a_single_render_call`
    /// already established for `glyph_runs`.
    #[test]
    fn image_wins_over_a_same_shape_fill_entry_even_though_no_real_caller_supplies_both() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (190_500, 190_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            let blue_pixels = [0u8, 0, 255, 255].repeat(4);
            writer
                .write_image_data(&blue_pixels)
                .expect("valid image data");
        }
        // A `fills` entry for the identical `ObjectId` -- a combination
        // `xenon-core::theme` itself never actually produces (Picture
        // shapes are fill-excluded there), constructed directly here to
        // test this function's own paint-order logic in isolation.
        let green = Rgba8 {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        };
        let png_bytes_result =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[(id, green)],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[(id, png_bytes, ImageCrop::NONE)],
            )
            .expect("renders with both an image and a fill sharing one id");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes_result.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        // Center of the shape, well clear of the default hairline
        // stroke at the edges.
        let idx = ((10 * 20 + 10) * 4) as usize;
        assert_eq!(
            &buf[idx..idx + 4],
            &[0, 0, 255, 255],
            "the image's own blue must win -- the green fill must not paint \
             over it"
        );
    }

    /// `ImageCrop::grayscale` (`p:blipFill/a:blip/a:grayscl`, root-caused
    /// on `Test_Examples/pptx/oxpt_PB001-Input1.pptx` slide1's own layout
    /// photo) actually reaches this paint layer and converts the shape's
    /// own decoded pixels to gray, in one real render call through the
    /// full public entry point -- not just at the isolated
    /// `apply_grayscale` unit level (`xenon_raster::image`'s own tests).
    /// A flat, known solid color (200, 100, 50) lets the expected gray be
    /// hand-computed independently: BT.601 luma `(299*200 + 587*100 +
    /// 114*50 + 500) / 1000 = 124700 / 1000 = 124`.
    #[test]
    fn image_crop_grayscale_flag_converts_the_shapes_own_painted_pixels_to_gray() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (190_500, 190_500))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            let solid = [200u8, 100, 50, 255].repeat(4);
            writer.write_image_data(&solid).expect("valid image data");
        }
        let crop = ImageCrop {
            grayscale: true,
            ..ImageCrop::NONE
        };
        let png_result =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[(id, png_bytes, crop)],
            )
            .expect("renders with a resolved image and grayscale: true");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_result.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let idx = ((10 * 20 + 10) * 4) as usize; // center of the shape
        assert_eq!(
            &buf[idx..idx + 4],
            &[124, 124, 124, 255],
            "grayscale: true must convert the image's own (200,100,50) \
             solid color to its BT.601 luma (124,124,124), not leave it \
             in color"
        );
    }

    /// The JPEG sibling of
    /// [`image_reaches_the_backend_through_the_richest_entry_point_and_paints_real_pixels`]:
    /// this function's own doc comment now describes a "try PNG, then
    /// JPEG on PNG failure" dispatch (`docs/decisions/
    /// media-intake-002-jpeg-raster-decode.md`'s own named wiring
    /// choice) — this test proves that fallback branch actually reaches
    /// the backend and paints real pixels through the real public entry
    /// point, using a real, extracted JPEG (a sanity assertion below
    /// confirms `decode_png` alone cannot decode these bytes, so any
    /// painted content here can only have come from the `decode_jpeg`
    /// fallback actually running, not an accidental PNG decode). Unlike
    /// the PNG sibling test's solid, controlled color, this fixture is a
    /// real photograph (`crates/xenon-raster/tests/fixtures/
    /// lo_sd_greysscale_image1.jpeg`, the same fixture
    /// `xenon-raster::image`'s own JPEG unit tests use) with no single
    /// known-in-advance pixel value, so this test asserts the weaker but
    /// still discriminating property `decode_jpeg`'s own dedicated unit
    /// tests don't already cover at this layer: the shape's own interior
    /// stops being the plain white background and becomes fully opaque
    /// non-white content once a real JPEG is resolved.
    #[test]
    fn jpeg_backed_image_reaches_the_backend_through_the_png_then_jpeg_fallback() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let jpeg_bytes: &[u8] = include_bytes!("../tests/fixtures/lo_sd_greysscale_image1.jpeg");
        assert!(
            crate::image::decode_png(jpeg_bytes).is_none(),
            "sanity: a real JPEG must not also be decodable as a PNG -- \
             otherwise this test could not tell the two decoders apart"
        );
        let without_images_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
            )
            .expect("renders with no images");
        let with_images_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved,
                &[],
                &[],
                &[],
                &[],
                &[],
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[(id, jpeg_bytes.to_vec(), ImageCrop::NONE)],
            )
            .expect("renders with a resolved, real-encoded JPEG image");
        let decode = |bytes: &[u8]| -> Vec<u8> {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            buf
        };
        let without = decode(&without_images_png);
        let with = decode(&with_images_png);
        // Center of the shape, well clear of the default hairline stroke
        // at the edges (same coordinate the PNG sibling test samples).
        let idx = ((20 * 40 + 20) * 4) as usize;
        assert_eq!(
            &without[idx..idx + 4],
            &[255, 255, 255, 255],
            "sanity: with no image resolved, the shape's own interior stays \
             the white background"
        );
        assert_ne!(
            &with[idx..idx + 4],
            &[255, 255, 255, 255],
            "a resolved, real-encoded JPEG image must actually decode and \
             paint its own real (non-white) pixels through the PNG-then-\
             JPEG fallback, not just be accepted and ignored"
        );
        assert_eq!(
            with[idx + 3],
            255,
            "the painted pixel must be fully opaque, matching JPEG's own \
             no-alpha contract"
        );
    }

    /// The GIF sibling of the JPEG dispatch test above — proves
    /// `crate::image::decode_gif` is actually reached through this
    /// function's own "PNG, then JPEG, then GIF" fallback chain
    /// (`docs/decisions/media-intake-004-gif-raster-decode.md`'s own
    /// named wiring choice), using the real `python-logo.gif` fixture
    /// this whole fix targets (`crates/xenon-raster/tests/fixtures/
    /// python_pptx_test_slides_image1.gif`, extracted from
    /// `Test_Examples/pptx/python-pptx_test_slides.pptx`'s own
    /// `ppt/media/image1.gif` — the exact media part that rendered as an
    /// empty rectangle before `decode_gif` existed). Sanity assertions
    /// confirm neither `decode_png` nor `decode_jpeg` can decode these
    /// bytes, so any painted content can only have come from the GIF
    /// fallback actually running. Unlike the JPEG sibling test's single
    /// sampled center pixel (a real photograph with no one known-in-
    /// advance value), this fixture's own logo artwork is not guaranteed
    /// to place a fully opaque pixel at any one specific scaled
    /// coordinate (the real GIF carries a transparent background), so
    /// this test instead reuses [`distinct_interior_colors`]/[`round16`]
    /// (the same structure-not-just-presence check the EMF placeholder
    /// tests below already establish) to prove the shape's own interior
    /// genuinely varies once the real GIF is resolved, rather than
    /// staying the flat white background.
    #[test]
    fn gif_backed_image_reaches_the_backend_through_the_png_then_jpeg_then_gif_fallback() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let gif_bytes: &[u8] =
            include_bytes!("../tests/fixtures/python_pptx_test_slides_image1.gif");
        assert!(
            crate::image::decode_png(gif_bytes).is_none()
                && crate::image::decode_jpeg(gif_bytes).is_none(),
            "sanity: a real GIF must not also decode as PNG or JPEG -- \
             otherwise this test could not tell the GIF fallback apart \
             from an accidental decode by an earlier link in the chain"
        );
        let without =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[], &[],
            )
            .expect("renders with no images");
        let with =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, gif_bytes.to_vec(), ImageCrop::NONE)],
            )
            .expect("renders with a resolved, real-encoded GIF image");
        let decode = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let (w, h) = (reader.info().width, reader.info().height);
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            (w, h, buf)
        };
        let (w, h, without_buf) = decode(&without);
        let (_, _, with_buf) = decode(&with);
        let without_colors = distinct_interior_colors(w, h, &without_buf, 4);
        let with_colors = distinct_interior_colors(w, h, &with_buf, 4);
        assert_eq!(
            without_colors.len(),
            1,
            "sanity: with no image resolved, the shape's own interior stays \
             the white background: {without_colors:?}"
        );
        assert!(
            with_colors.len() >= 2,
            "a real, resolved GIF image must paint genuinely varied image \
             content through the PNG-then-JPEG-then-GIF fallback, not a \
             flat color and not nothing: {with_colors:?}"
        );
    }

    /// A real, structurally self-consistent minimal EMF (`ENHMETAHEADER`
    /// plus `EMR_EOF`, nothing else) — the exact same construction
    /// `crate::placeholder`'s own unit tests use, duplicated here per
    /// this workspace's established "no shared `tests/common` module
    /// across separate compilation units" posture (`xenon_core::image`'s
    /// own test module doc comment states the identical reasoning for
    /// its `build_zip` helper).
    fn build_minimal_emf() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&1u32.to_le_bytes()); // iType = EMR_HEADER
        out.extend_from_slice(&88u32.to_le_bytes()); // nSize
        out.extend_from_slice(&[0u8; 16]); // rclBounds
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&2540i32.to_le_bytes());
        out.extend_from_slice(&2540i32.to_le_bytes()); // rclFrame
        out.extend_from_slice(b" EMF"); // dSignature
        out.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // nVersion
        out.extend_from_slice(&108u32.to_le_bytes()); // nBytes
        out.extend_from_slice(&2u32.to_le_bytes()); // nRecords
        out.extend_from_slice(&[0u8; 4]); // nHandles + sReserved
        out.extend_from_slice(&[0u8; 12]); // nDescription/offDescription/nPalEntries
        out.extend_from_slice(&[0u8; 16]); // szlDevice + szlMillimeters
        assert_eq!(out.len(), 88);
        out.extend_from_slice(&14u32.to_le_bytes()); // iType = EMR_EOF
        out.extend_from_slice(&20u32.to_le_bytes()); // nSize
        out.extend_from_slice(&0u32.to_le_bytes()); // nPalEntries
        out.extend_from_slice(&16u32.to_le_bytes()); // offPalEntries
        out.extend_from_slice(&20u32.to_le_bytes()); // nSizeLast
        assert_eq!(out.len(), 108);
        out
    }

    /// A real, extracted WMF header prefix — see `crate::placeholder`'s
    /// own `REAL_BARE_WMF_PREFIX` doc comment for provenance (the exact
    /// first bytes of a real `.wmf` part found in this project's own
    /// `Test_Examples` corpus).
    const REAL_BARE_WMF_PREFIX: [u8; 8] = [0x01, 0x00, 0x09, 0x00, 0x00, 0x03, 0xbc, 0x01];

    /// Coarse per-channel rounding (floor to the nearest 16), applied
    /// identically by [`distinct_interior_colors`] and by any test that
    /// needs to compare a *literal* expected color against that
    /// function's own rounded output — a hand-typed "what I expect the
    /// rounded value to be" is exactly the kind of easy-to-get-wrong
    /// arithmetic this shared helper exists to avoid (255 rounds down to
    /// 240, not 255 — a mistake this module's own tests caught making
    /// once already; see `git log`/`docs/PROGRESS.md` for this run's own
    /// account of the sabotage-then-revert check that surfaced it).
    fn round16(px: [u8; 4]) -> [u8; 4] {
        px.map(|c| (c / 16) * 16)
    }

    /// Distinct (coarsely rounded via [`round16`], to tolerate anti-
    /// aliasing/bilinear rounding noise) colors sampled along one
    /// interior horizontal scanline of a decoded RGBA8 buffer, `margin`
    /// pixels in from every edge (clear of the shape's own default
    /// hairline stroke border — the same margin discipline
    /// [`image_reaches_the_backend_through_the_richest_entry_point_and_paints_real_pixels`]'s
    /// own comment already documents needing). **16 is coarse enough**
    /// to collapse AA/bilinear noise around a stripe boundary into one of
    /// the two real stripe colors, and fine enough that the hatch's own
    /// two colors (amber `[224,150,40,255]` vs. light gray
    /// `[232,232,232,255]`) never collapse into each other (rounded:
    /// `[224,144,32,240]` vs. `[224,224,224,240]` — still distinct in
    /// every channel that differs between the two source colors).
    fn distinct_interior_colors(
        w: u32,
        h: u32,
        rgba: &[u8],
        margin: u32,
    ) -> std::collections::BTreeSet<[u8; 4]> {
        let y = h / 2;
        let mut set = std::collections::BTreeSet::new();
        for x in margin..(w - margin) {
            let i = ((y * w + x) * 4) as usize;
            set.insert(round16([rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]));
        }
        set
    }

    /// The core discriminating test for SPEC-17 MEDIA-REQ-3's own
    /// addition this round: bytes that decode as *neither* PNG nor JPEG
    /// but *are* a real, recognized EMF must paint a genuinely structured
    /// placeholder — not a flat single color (which could be confused
    /// with an ordinary resolved fill) and not nothing at all (the
    /// pre-existing, now-superseded-for-this-class behavior).
    #[test]
    fn emf_bytes_paint_a_structured_placeholder_instead_of_nothing() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let emf_bytes = build_minimal_emf();
        assert!(
            crate::image::decode_png(&emf_bytes).is_none()
                && crate::image::decode_jpeg(&emf_bytes).is_none(),
            "sanity: a real EMF must not decode as either PNG or JPEG -- \
             otherwise this test could not tell the placeholder path from \
             an accidental real decode"
        );
        let without =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[], &[],
            )
            .expect("renders with no images");
        let with =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, emf_bytes, ImageCrop::NONE)],
            )
            .expect("renders with a resolved EMF-backed image entry");
        let decode = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let (w, h) = (reader.info().width, reader.info().height);
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            (w, h, buf)
        };
        let (w, h, without_buf) = decode(&without);
        let (_, _, with_buf) = decode(&with);
        let without_colors = distinct_interior_colors(w, h, &without_buf, 4);
        let with_colors = distinct_interior_colors(w, h, &with_buf, 4);
        assert_eq!(
            without_colors.len(),
            1,
            "sanity: with no image resolved, the interior stays one flat \
             color (the white background): {without_colors:?}"
        );
        assert_ne!(
            with_colors, without_colors,
            "an EMF-backed image entry must paint *something* different \
             from the plain white background"
        );
        assert!(
            with_colors.len() >= 2,
            "MEDIA-REQ-3: the placeholder must be a genuinely structured \
             hatch (at least two distinct colors along one interior \
             scanline), not a flat single-color placeholder: {with_colors:?}"
        );
    }

    /// The WMF sibling of the EMF test above — SPEC-17's own table row
    /// covers both container formats identically ("EMF/WMF/EMF+: not
    /// interpreted; placeholder"), so both must reach the same code path.
    #[test]
    fn wmf_signature_bytes_also_trigger_the_placeholder() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let wmf_bytes = REAL_BARE_WMF_PREFIX.to_vec();
        let with =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, wmf_bytes, ImageCrop::NONE)],
            )
            .expect("renders with a resolved WMF-backed image entry");
        let decoder = png::Decoder::new(std::io::Cursor::new(with.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let (w, h) = (reader.info().width, reader.info().height);
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let colors = distinct_interior_colors(w, h, &buf, 4);
        assert!(
            colors.len() >= 2,
            "a real WMF header must also paint the structured placeholder: \
             {colors:?}"
        );
    }

    /// The regression guard this addition must not break: bytes that are
    /// *not* PNG, JPEG, EMF, or WMF (a still-genuinely-unhandled format,
    /// or plain garbage) must keep painting nothing at all — this
    /// function must never grow into a general "unknown bytes get a
    /// placeholder" catch-all, only the two container formats SPEC-17
    /// names. Proven by the strongest available equality, not a coarse
    /// color sample: a shape whose `images` entry fails every recognized
    /// path (PNG, JPEG, GIF, and the metafile sniff) must render
    /// **byte-for-byte identical** PNG output to the exact same scene
    /// with no `images` entry at all — anything else would mean some
    /// code path treated the unrecognized bytes as meaningfully
    /// different from "absent."
    #[test]
    fn bytes_matching_no_recognized_format_still_paint_nothing() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        // A plausible-looking but unrecognized blob: a BMP-style "BM"
        // prefix (still out of MEDIA-REQ-1's decode scope) plus filler --
        // sanity-checked below to genuinely not match any recognized
        // format at all, so this test cannot pass by accident.
        let bmp_like: Vec<u8> = b"BM".iter().chain([0u8; 32].iter()).copied().collect();
        assert!(crate::image::decode_png(&bmp_like).is_none());
        assert!(crate::image::decode_jpeg(&bmp_like).is_none());
        assert!(crate::image::decode_gif(&bmp_like).is_none());
        assert!(crate::placeholder::sniff_metafile(&bmp_like).is_none());
        let without =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[], &[],
            )
            .expect("renders with no images entry at all");
        let with =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, bmp_like, ImageCrop::NONE)],
            )
            .expect("renders with an unrecognized images entry");
        assert_eq!(
            with, without,
            "an unrecognized images entry must render byte-identical output \
             to having no images entry at all -- it must never be treated \
             as a recognized-but-undecodable metafile"
        );
    }

    /// The "overwriting an already-populated value" case this project's
    /// own standing test-coverage discipline calls for: a shape with a
    /// *pre-existing* resolved `fills` entry, not just an absent one —
    /// the placeholder must still win, the same "image always wins over
    /// fill" property
    /// [`image_wins_over_a_same_shape_fill_entry_even_though_no_real_caller_supplies_both`]
    /// already pins for a real decoded image, now re-checked for the
    /// placeholder path specifically (a genuinely different code branch,
    /// not exercised by that test).
    #[test]
    fn metafile_placeholder_wins_over_an_already_populated_fill_entry() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let green = Rgba8 {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        };
        // The "fill alone, no image" baseline: what this same shape
        // renders as with *only* the green fill populated -- a flat
        // single color, computed from the real render rather than
        // hand-typed (hand-typing this module's own coarse-rounded
        // literal is exactly the mistake this run's own sabotage-then-
        // revert check caught once already, in a sibling test).
        let fill_only =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[(id, green)], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[],
                &[], &[], &[],
            )
            .expect("renders with only the fill, no image entry");
        let with =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[(id, green)], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[],
                &[], &[], &[(id, build_minimal_emf(), ImageCrop::NONE)],
            )
            .expect("renders with both a pre-populated fill and an EMF image entry");
        let decode = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let (w, h) = (reader.info().width, reader.info().height);
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            (w, h, buf)
        };
        let (w, h, fill_only_buf) = decode(&fill_only);
        let (_, _, with_buf) = decode(&with);
        let fill_only_colors = distinct_interior_colors(w, h, &fill_only_buf, 4);
        let colors = distinct_interior_colors(w, h, &with_buf, 4);
        assert_eq!(
            fill_only_colors.len(),
            1,
            "sanity: the fill-only baseline is a flat single green: \
             {fill_only_colors:?}"
        );
        let rounded_green = round16([green.r, green.g, green.b, green.a]);
        assert!(
            fill_only_colors.contains(&rounded_green),
            "sanity: the fill-only baseline's one color really is the \
             (rounded) resolved green fill: {fill_only_colors:?}"
        );
        assert!(
            !colors.contains(&rounded_green),
            "the placeholder hatch must overwrite the pre-populated green \
             fill entirely, not blend with or defer to it: {colors:?}"
        );
        assert_ne!(
            colors, fill_only_colors,
            "an already-populated fill entry must not survive once an EMF \
             image entry is also present for the same shape"
        );
        assert!(
            colors.len() >= 2,
            "the overwriting placeholder must still be the genuine \
             structured hatch, not a flat color: {colors:?}"
        );
    }

    /// The core discriminating test for this round's own addition
    /// (SPEC-17 MEDIA-REQ-3's OLE "poster honesty" placeholder, now
    /// correctly scoped to the genuinely-no-preview case): an id in
    /// `ole_placeholders` with a real, resolvable `images` entry
    /// (mirroring `xenon_core::image::resolve_slide_ole_preview_images`'s
    /// own output shape — a legacy VML preview decoded through the exact
    /// same `p:pic`-style bytes) must paint that real picture, not
    /// [`crate::placeholder::ole_object_placeholder`]'s deterministic
    /// grid tile — while the identical shape with no `images` entry at
    /// all still falls back to the grid exactly as before this addition.
    #[test]
    fn ole_placeholder_id_with_a_resolved_image_entry_paints_the_real_picture_not_the_grid() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        // A real, small, encoded PNG (2x2, solid opaque red) -- the same
        // "real encoder round-trip, not a hand-built ImagePaint" posture
        // `image_reaches_the_backend_through_the_richest_entry_point_and_
        // paints_real_pixels`'s own doc comment states, standing in for
        // `resolve_slide_ole_preview_images`'s own resolved VML-preview
        // bytes.
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            let red_pixels = [255u8, 0, 0, 255].repeat(4);
            writer
                .write_image_data(&red_pixels)
                .expect("valid image data");
        }

        let without_images = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[], &[id],
        )
        .expect("renders with no images entry at all");
        let with_resolved_image = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[(id, png_bytes, ImageCrop::NONE)], &[id],
        )
        .expect("renders with a resolved image entry for the OLE-placeholder id");

        let decode = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let (w, h) = (reader.info().width, reader.info().height);
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            (w, h, buf)
        };
        let (w, h, without_buf) = decode(&without_images);
        let (_, _, with_buf) = decode(&with_resolved_image);
        let without_colors = distinct_interior_colors(w, h, &without_buf, 4);
        let with_colors = distinct_interior_colors(w, h, &with_buf, 4);

        assert!(
            without_colors.len() >= 2,
            "sanity: with no images entry, an OLE-placeholder id must \
             still paint the real, genuinely structured grid placeholder, \
             unchanged from before this round: {without_colors:?}"
        );
        assert_eq!(
            with_colors,
            std::collections::BTreeSet::from([round16([255, 0, 0, 255])]),
            "a resolved images entry must paint the real decoded picture \
             (flat solid red, stretched from the 2x2 source) across the \
             whole interior and nothing else -- not the grid placeholder, \
             not a blend of the two: {with_colors:?}"
        );
        assert_ne!(
            with_colors, without_colors,
            "a resolved image entry must change what paints at this id \
             relative to the no-preview baseline"
        );
    }

    /// An `ole_placeholders` id whose own `images` entry is a metafile
    /// **no decoder in this crate can read** paints
    /// [`crate::placeholder::ole_object_placeholder`]'s grid — its own
    /// asset class's placeholder — and *not* [`crate::placeholder::
    /// metafile_placeholder`]'s hatch. An ordinary, non-OLE `p:pic` given
    /// the identical bytes still paints the hatch, unchanged.
    ///
    /// **This reverses an earlier decision, on a measurement.** This test
    /// previously asserted the opposite (the OLE frame had to render
    /// byte-identical to a plain `p:pic` with the same bytes, i.e. reach
    /// the hatch), on the internal-consistency argument that one set of
    /// bytes should decode one way. That argument never checked
    /// PowerPoint. `Test_Examples/pptx/poi_bug64693.pptx` is an OLE
    /// package icon whose VML preview is exactly such an undecodable
    /// metafile, and against PowerPoint 16.0's own COM-automation render
    /// of it the grid scores blurred mean absolute error **1.012** where
    /// the hatch scores **1.157**: PowerPoint draws a small icon on
    /// mostly white, and the pale grid is nearer that than a block of
    /// saturated orange stripes. The grid is also the more accurate
    /// statement — "an OLE object we did not render", which is what the
    /// frame is — where the hatch describes only the preview we went
    /// looking for and failed to read.
    ///
    /// Honest limit on that evidence: the fixture the previous version of
    /// this test named (`poi_45541_Footer.pptx` slide 8's `image2.wmf`)
    /// has no ground-truth render of that slide in the corpus, so it
    /// could not be measured either way. One measured fixture favours the
    /// grid and none favours the hatch.
    ///
    /// A metafile this crate *can* decode is untouched by any of this —
    /// it is a real image and paints as one, on both paths.
    #[test]
    fn ole_placeholder_id_with_an_unreadable_metafile_preview_paints_the_ole_grid_not_the_hatch() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let wmf_bytes = REAL_BARE_WMF_PREFIX.to_vec();
        // The premise: recognized as a metafile container, decodable by
        // nothing. If this ever stops holding the test below is vacuous.
        assert!(
            crate::placeholder::sniff_metafile(&wmf_bytes).is_some(),
            "premise: these bytes are recognized as a metafile"
        );
        assert!(
            crate::wmf::decode_wmf(&wmf_bytes, &crate::wmf::NoFaces).is_none()
                && crate::emf::decode_emf(&wmf_bytes, &crate::wmf::NoFaces).is_none(),
            "premise: no decoder in this crate can actually read them"
        );

        let ole_with_wmf = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[(id, wmf_bytes.clone(), ImageCrop::NONE)], &[id],
        )
        .expect("renders an OLE-placeholder id with a WMF-backed images entry");
        let ole_with_no_entry = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[], &[id],
        )
        .expect("renders the same OLE-placeholder id with no images entry at all");
        let plain_shape_with_wmf =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, wmf_bytes, ImageCrop::NONE)],
            )
            .expect("renders an ordinary (non-OLE) shape with the identical WMF-backed images entry");

        assert_eq!(
            ole_with_wmf, ole_with_no_entry,
            "an OLE frame whose preview cannot be decoded must paint the \
             same ole_object_placeholder grid as a frame with no preview \
             at all -- the failed preview changes nothing about what the \
             frame is"
        );
        assert_ne!(
            ole_with_wmf, plain_shape_with_wmf,
            "and this must stay scoped to the OLE branch: an ordinary \
             p:pic with the identical unreadable-metafile bytes has no OLE \
             frame to describe and still paints the metafile hatch"
        );
    }

    /// The regression guard: an `ole_placeholders` id whose own `images`
    /// entry is present but undecodable by every recognized format (not
    /// PNG/JPEG/GIF, and not a recognized EMF/WMF signature either) must
    /// still fall back to [`crate::placeholder::ole_object_placeholder`]'s
    /// grid tile, byte-identical to having no `images` entry for that id
    /// at all — proving [`decode_paintable_image`]'s own `None` case (not
    /// just its `Some` case) is wired correctly into the OLE branch's own
    /// fallback, never silently left blank.
    #[test]
    fn ole_placeholder_id_with_an_undecodable_images_entry_still_falls_back_to_the_grid() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
            child_space_scales: vec![],
        };
        let bmp_like: Vec<u8> = b"BM".iter().chain([0u8; 32].iter()).copied().collect();
        assert!(crate::image::decode_png(&bmp_like).is_none());
        assert!(crate::image::decode_jpeg(&bmp_like).is_none());
        assert!(crate::image::decode_gif(&bmp_like).is_none());
        assert!(crate::placeholder::sniff_metafile(&bmp_like).is_none());

        let no_images_entry = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[], &[id],
        )
        .expect("renders with no images entry at all");
        let with_undecodable_entry = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[(id, bmp_like, ImageCrop::NONE)], &[id],
        )
        .expect("renders with an undecodable images entry for the OLE-placeholder id");

        assert_eq!(
            no_images_entry, with_undecodable_entry,
            "an undecodable images entry must fall back to the exact same \
             grid placeholder as having no images entry at all -- never \
             blank, and never a crash"
        );
    }

    // -- PowerPoint's grid-fitted baseline ----------------------------------

    /// 1/256 px units of a device-pixel length, for the tests below.
    fn sub_px(px: f32) -> i64 {
        #[allow(clippy::cast_possible_truncation)]
        let sub = (px * 256.0).round() as i64;
        sub
    }

    #[test]
    fn a_hinted_baseline_with_no_block_top_rounds_half_up_to_a_whole_row() {
        assert_eq!(snap_hinted_baseline(100.0, 0, 0), 100.0);
        assert_eq!(snap_hinted_baseline(100.49, 0, 0), 100.0);
        assert_eq!(snap_hinted_baseline(100.5, 0, 0), 101.0);
        assert_eq!(snap_hinted_baseline(100.99, 0, 0), 101.0);
        assert_eq!(snap_hinted_baseline(101.0, 0, 0), 101.0);
    }

    #[test]
    fn the_blocks_top_and_the_baseline_below_it_are_rounded_separately() {
        // An inset of 4.4 px with the baseline 24.4 px below it is 4 + 24; the
        // sum, 28.8, would round to 29.
        assert_eq!(snap_hinted_baseline(28.8, sub_px(4.4), 0), 28.0);
        // 4.6 + 24.6 is 5 + 25, where the sum, 29.2, would round to 29.
        assert_eq!(snap_hinted_baseline(29.2, sub_px(4.6), 0), 30.0);
        // A whole inset leaves nothing to split.
        assert_eq!(snap_hinted_baseline(29.2, sub_px(5.0), 0), 29.0);
        // The measured case: PowerPoint's 24 pt Arial line in a box whose text
        // starts 4.8 px down, baseline 29.69 px below the box top, is row 30.
        assert_eq!(snap_hinted_baseline(29.69141, sub_px(4.8), 0), 30.0);
    }

    /// The two slides that decide how the shape's top and the text top meet, both
    /// top-anchored with a 4.8 px inset (28.8 master units, 29 on the grid).
    ///
    /// `poi_aptia` slide 4's body: top 193.6822 px, its quad drawn at 194, so the
    /// exact top is 0.316 px above the quad. 193.68 + 4.83 = 198.52 px: row 5 below
    /// the quad, 199 absolute, which is where PowerPoint's export has the baseline.
    ///
    /// `poi_60810` slides 15 and 17's body: top 88.6327 px, quad at 89. 88.63 + 4.83
    /// = 93.47 px: row 4 below the quad, 93 absolute, which is where the export has
    /// it. Rounding the TOP to a master unit as well would put both on exactly .5
    /// and send both up -- one of them is wrong.
    #[test]
    fn the_shapes_exact_top_and_the_rounded_text_top_decide_the_row() {
        let sub = |px: f32| sub_px(px);
        let frac_of = |exact_px: f32, drawn_px: i64| {
            let quad_px = [(0, drawn_px); 4];
            let quad_subpx = [(0, sub(exact_px)); 4];
            shape_top_frac_sub(&quad_px, &quad_subpx)
        };
        let aptia = frac_of(193.6822, 194);
        assert_eq!(aptia, -81, "0.316 px above its quad");
        // Baseline 24.89 px below a text top 4.8 px down: row 5 + 25.
        assert_eq!(snap_hinted_baseline(29.69141, sub(4.8), aptia), 30.0);
        let sixty_eight_ten = frac_of(88.6327, 89);
        assert_eq!(sixty_eight_ten, -94);
        assert_eq!(
            snap_hinted_baseline(29.69141, sub(4.8), sixty_eight_ten),
            29.0
        );
        // A top that is a whole pixel has no fraction to add.
        assert_eq!(frac_of(194.0, 194), 0);
        assert_eq!(snap_hinted_baseline(29.69141, sub(4.8), 0), 30.0);
    }

    #[test]
    fn a_hinted_baseline_is_always_a_whole_row_within_two_pixels_of_the_exact_one() {
        for i in 0..4000 {
            #[allow(clippy::cast_precision_loss)]
            let exact = i as f32 / 37.0;
            for top in [0.0, 3.6, 4.8, 7.2] {
                for frac in [-128, 0, 128] {
                    let row = snap_hinted_baseline(exact, sub_px(top), frac);
                    assert_eq!(row, row.floor(), "exact {exact}, top {top}");
                    assert!(
                        (row - exact).abs() <= 2.0,
                        "exact {exact}, top {top}, frac {frac}: row {row}"
                    );
                }
            }
        }
    }

    /// The first four boxes of the 26 pt Times New Roman "HEIL" line in the hint-threshold deck
    /// (`gen_hint_threshold_decks.py`), measured in PowerPoint's own export: a text box 31.496 px
    /// down (drawn at 31), its text top 4.8, 4.925, 5.05 and 5.175 px below it, the baseline
    /// 33.48 px below the text top (rounded, 33). The stems end on 69.50, 69.50, 69.75, 69.75;
    /// the same four boxes in the row of boxes 167.979 px down (drawn at 168) end on 206.50,
    /// 206.50, 206.75, 206.75.
    #[test]
    fn an_unhinted_baseline_is_the_exact_top_and_the_rounded_ascent_taken_up_to_a_quarter() {
        let frac_of = |exact_px: f32, drawn_px: i64| {
            let quad_px = [(0, drawn_px); 4];
            let quad_subpx = [(0, sub_px(exact_px)); 4];
            shape_top_frac_sub(&quad_px, &quad_subpx)
        };
        let insets = [4.8_f32, 4.925, 5.05, 5.175];
        let top_row = frac_of(31.496, 31);
        for (inset, want) in insets.into_iter().zip([69.5, 69.5, 69.75, 69.75]) {
            let y = unhinted_baseline(inset + 33.48, sub_px(inset), top_row);
            assert_eq!(31.0 + y, want, "inset {inset}");
        }
        let second_row = frac_of(167.979, 168);
        for (inset, want) in [5.3_f32, 5.425, 5.55, 5.675]
            .into_iter()
            .zip([206.5, 206.5, 206.75, 206.75])
        {
            let y = unhinted_baseline(inset + 33.48, sub_px(inset), second_row);
            assert_eq!(168.0 + y, want, "inset {inset}");
        }
    }

    #[test]
    fn an_unhinted_baseline_on_a_quarter_stays_and_just_past_it_goes_to_the_next() {
        // No block top, a whole shape top: round(exact) rows, already on a quarter.
        assert_eq!(unhinted_baseline(10.25, 0, 0), 10.0);
        // The shape's top 0.25 px below its drawn pixel: exactly the quarter.
        assert_eq!(unhinted_baseline(10.25, 0, 64), 10.25);
        // One sub-pixel (1/256 px) more is past it: up to the next quarter.
        assert_eq!(unhinted_baseline(10.25, 0, 65), 10.5);
        // A shape top above its drawn pixel pulls the baseline up the same way.
        assert_eq!(unhinted_baseline(10.25, 0, -64), 9.75);
        assert_eq!(unhinted_baseline(10.25, 0, -65), 9.75);
        assert_eq!(unhinted_baseline(10.25, 0, -63), 10.0);
    }

    /// The block top and the baseline below it are rounded apart, as for a hinted line, but the
    /// block top itself is NOT put on the master-unit grid and nothing is rounded to a row.
    #[test]
    fn an_unhinted_baseline_keeps_the_text_top_exact_and_rounds_only_the_distance_below_it() {
        // Text top 4.4 px, baseline 24.4 px below it: 4.4 + 24 = 28.4 -> 28.5.
        assert_eq!(unhinted_baseline(28.8, sub_px(4.4), 0), 28.5);
        // 4.6 + 25 = 29.6 -> 29.75.
        assert_eq!(unhinted_baseline(29.2, sub_px(4.6), 0), 29.75);
    }

    #[test]
    fn an_unhinted_baseline_is_always_on_a_quarter_within_a_pixel_and_a_half_of_the_exact_one() {
        for i in 0..4000 {
            #[allow(clippy::cast_precision_loss)]
            let exact = i as f32 / 37.0;
            for top in [0.0, 3.6, 4.8, 7.2] {
                for frac in [-128, -37, 0, 64, 128] {
                    let y = unhinted_baseline(exact, sub_px(top), frac);
                    assert_eq!(y * 4.0, (y * 4.0).round(), "exact {exact}, top {top}");
                    assert!(
                        (y - exact).abs() <= 1.5,
                        "exact {exact}, top {top}, frac {frac}: baseline {y}"
                    );
                }
            }
        }
    }

    // -- PowerPoint's horizontal text grid ------------------------------------

    /// The left edges, in EMU, of the eight "HEIL" boxes of `gen_xphase_decks.py`: a column step of
    /// 2,200,000 EMU plus the box's own eighth of a pixel (`j * 9525 / 8`), a 4.8 px (45,720 EMU)
    /// left inset, 960 px to 9,144,000 EMU.
    const XPHASE_LEFTS_EMU: [i64; 8] = [
        300_000, 2_501_191, 4_702_381, 6_903_572, 304_762, 2_505_953, 4_707_144, 6_908_334,
    ];

    /// A shape's whole-pixel quad left and its exact left's fraction of that, as the painter takes them.
    fn xphase_left(emu: i64) -> (i64, i64) {
        let quad = emu_to_px_scaled(emu, SCALE_FX_ONE);
        (
            quad,
            emu_to_subpx_scaled(emu, SCALE_FX_ONE) - quad * SUBPX_UNITS_PER_PX,
        )
    }

    /// The 12 pt Arial boxes of the x-phase deck, read in PowerPoint's own export: the first stem of "HEIL"
    /// sits at a whole pixel plus the face's own left bearing, and the whole pixel is 36, 267, 499, 730, 37,
    /// 268, 499, 730 -- NOT `round(shape left) + round(inset)` (36, 268, 499, 730, 37, 268, 499, 730: box 1
    /// is a pixel out). Both terms enter: the exact left, and the inset on the master-unit grid
    /// (4.8 px = 28.8 units, 29).
    #[test]
    fn a_hinted_line_starts_on_the_whole_pixel_the_exact_left_and_the_rounded_inset_reach() {
        let inset = emu_to_subpx_scaled(45_720, SCALE_FX_ONE);
        for (emu, want) in XPHASE_LEFTS_EMU
            .into_iter()
            .zip([36, 267, 499, 730, 37, 268, 499, 730])
        {
            let (quad, frac) = xphase_left(emu);
            #[allow(clippy::cast_precision_loss)]
            let origin = quad as f32 + text_origin_x(inset, frac, true);
            assert_eq!(origin, want as f32, "left {emu} EMU");
        }
    }

    /// The same boxes at 24 pt (an em of 32 px, unhinted): the stem's left edge in the export is the exact
    /// position plus the face's bearing, quantised to an eighth of a pixel (the export's coverage across is
    /// in eighths) -- so the line starts on the nearest eighth of the exact position.
    #[test]
    fn an_unhinted_line_starts_on_the_nearest_eighth_of_its_exact_position() {
        let inset = emu_to_subpx_scaled(45_720, SCALE_FX_ONE);
        for (emu, want) in XPHASE_LEFTS_EMU.into_iter().zip([
            36.25, 267.375, 498.5, 729.625, 36.75, 267.875, 499.0, 730.125,
        ]) {
            let (quad, frac) = xphase_left(emu);
            #[allow(clippy::cast_precision_loss)]
            let origin = quad as f32 + text_origin_x(inset, frac, false);
            assert_eq!(origin, want, "left {emu} EMU");
        }
    }

    /// A glyph sits a WHOLE number of pixels from its line's origin: the cumulative advance in master units
    /// over six, rounded half up. Read from ten-stem runs ("llllllllll") in PowerPoint's export: Arial 18 pt
    /// (24 px to the em, an advance of 32 units) puts its stems 5, 6, 5, 5, 6, 5, 5, 6, 5 px apart; 24 pt
    /// (43 units) 7, 7, 8, 7, 7, 7, 7, 7, 8; 32 pt (57 units) 10, 9, 10, 9, 10, 9, 10, 9, 10 -- the hinted
    /// and the unhinted regime alike.
    #[test]
    fn glyph_origins_are_the_rounded_cumulative_advance_in_whole_pixels() {
        let walk = |units: i64| -> Vec<i64> {
            (0..10)
                .map(|k| glyph_offset_px(k * units, SCALE_FX_ONE))
                .collect()
        };
        assert_eq!(walk(32), [0, 5, 11, 16, 21, 27, 32, 37, 43, 48]);
        assert_eq!(walk(43), [0, 7, 14, 22, 29, 36, 43, 50, 57, 65]);
        assert_eq!(walk(57), [0, 10, 19, 29, 38, 48, 57, 67, 76, 86]);
        // Exactly half a pixel rounds up: 3 units of 1/6 px.
        assert_eq!(glyph_offset_px(3, SCALE_FX_ONE), 1);
        assert_eq!(glyph_offset_px(2, SCALE_FX_ONE), 0);
        assert_eq!(glyph_offset_px(0, SCALE_FX_ONE), 0);
    }

    /// At a render scale of 2 a master unit is a third of a DEVICE pixel, and the glyph still lands on a whole
    /// device pixel, as the export of a 2x deck would.
    #[test]
    fn glyph_origins_snap_to_whole_device_pixels_at_any_render_scale() {
        let two = 2 * SCALE_FX_ONE;
        assert_eq!(glyph_offset_px(1, two), 0, "a third of a pixel");
        assert_eq!(glyph_offset_px(2, two), 1, "two thirds");
        assert_eq!(glyph_offset_px(3, two), 1, "one pixel");
        assert_eq!(glyph_offset_px(5, two), 2, "one and two thirds");
        // And the unscaled rule is the scale-one case.
        for units in 0..200 {
            assert_eq!(
                glyph_offset_px(units, SCALE_FX_ONE),
                (units + 3).div_euclid(6)
            );
        }
    }

    #[test]
    fn only_an_upright_unflipped_quad_is_hinted() {
        let upright = [(10.0, 20.0), (110.0, 20.0), (110.0, 70.0), (10.0, 70.0)];
        assert!(quad_is_upright(&upright));
        // Rotated a quarter turn.
        let turned = [(110.0, 20.0), (110.0, 120.0), (60.0, 120.0), (60.0, 20.0)];
        assert!(!quad_is_upright(&turned));
        // Rotated a few degrees.
        let tilted = [(10.0, 20.0), (110.0, 24.0), (110.0, 74.0), (10.0, 70.0)];
        assert!(!quad_is_upright(&tilted));
        // Flipped vertically: the "top" corners are the bottom ones.
        let flipped = [(10.0, 70.0), (110.0, 70.0), (110.0, 20.0), (10.0, 20.0)];
        assert!(!quad_is_upright(&flipped));
        // Mirrored horizontally.
        let mirrored = [(110.0, 20.0), (10.0, 20.0), (10.0, 70.0), (110.0, 70.0)];
        assert!(!quad_is_upright(&mirrored));
    }
}
