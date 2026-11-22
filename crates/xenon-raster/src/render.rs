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
    emu_to_px_scaled, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE, SUBPX_UNITS_PER_PX,
};
use xenon_layout::scene::{ObjectId, ResolvedScene};

use crate::backend::{
    quad_polygon_device_points, ArrowKind, ArrowMarker, ArrowSize, BgFillRect, BgTileInfo,
    Duotone, GlyphRunPaint, ImageCrop, ImagePaint, LineEndArrows, LineEndMarkers, LinearGradient,
    PathGradient, QuadPath, RasterBackend, RectPath, Rgba8, RgbaBuf, ShadowPaint, SoftEdgePaint,
    StrokeStyle, TextDecoration, TinySkiaBackend,
};
use crate::raster::RasterError;
use crate::scene::{build_scene_with_kinds_and_scale, paint_order, PathKind, SceneNode};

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
/// posture, or anything else) paint
/// [`crate::placeholder::unrecognized_raster_placeholder`]'s generic
/// deterministic tile — RN-REQ-1b's "bounded placeholder w/ correct rect
/// + label" for the raster class's undecoded remainder, never a panic,
/// and never a *format-specific* placeholder fabricated for a format
/// this function does not actually recognize (the generic tile names no
/// format at all — see its own doc comment).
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
/// blank; anything still unrecognized returns `None`, and which
/// *placeholder* then paints is the caller's own per-class decision (the
/// generic raster tile for an ordinary `p:pic`, via
/// [`decode_paintable_image`]'s final arm; the OLE grid for an OLE
/// frame's own failed preview — see the `None`-contract paragraph below).
///
/// `crop`'s `l`/`t`/`r`/`b` insets apply to every one of the three real-
/// decode arms (`a:srcRect` only ever describes a real decoded image's
/// own bounds), never to the synthetic metafile hatch fallback (that
/// placeholder's own doc comment: it is never cropped); `crop.grayscale`
/// applies once, to freshly-decoded pixels only, the same real-decode-
/// arms-only scope.
///
/// `font_bytes` is the identical shared default-font parameter every
/// caller of this function already has in scope (`paint_scene`'s own
/// parameter of the same name, threaded from the same
/// `render_scene_*_with_..._and_images` entry point a real glyph run with
/// no per-run [`GlyphRunPaint::font_bytes`] override falls back to) — the
/// metafile hatch's own "EMF"/"WMF" label
/// ([`crate::placeholder::metafile_placeholder_with_label`]) shapes and
/// paints against these same bytes, never a font this crate selects or
/// bundles on its own (ARCH-REQ-1: `xenon-raster` depends on
/// `xenon-layout` only, never `xenon-core`, which is what actually owns
/// font *selection* — this function only ever consumes bytes a caller
/// handed it, exactly as every other font-consuming call site in this
/// crate already does).
///
/// `None` iff nothing recognized the bytes — the recognized-paths-only
/// half of the dispatch, split from [`decode_paintable_image`] when that
/// function gained its unconditional final arm, because the two callers
/// genuinely need different `None` behavior: an ordinary `p:pic` falls
/// through to [`crate::placeholder::unrecognized_raster_placeholder_with_label`]'s
/// generic raster tile (RN-REQ-1b — see `decode_paintable_image`'s own
/// doc comment), while `paint_scene`'s OLE branch falls through to
/// [`crate::placeholder::ole_object_placeholder`]'s grid — SPEC-17's
/// asset-class table gives OLE objects their own placeholder row, so an
/// OLE frame whose resolved *preview* bytes are unrecognizable must keep
/// its own class's tile, not borrow the raster class's (pinned by
/// `ole_placeholder_id_with_an_undecodable_images_entry_still_falls_back_to_the_grid`).
fn decode_recognized_image(
    raw_bytes: &[u8],
    crop: ImageCrop,
    font_bytes: &[u8],
) -> Option<ImagePaint> {
    crate::image::decode_png(raw_bytes)
        .or_else(|| crate::image::decode_jpeg(raw_bytes))
        .or_else(|| crate::image::decode_gif(raw_bytes))
        .or_else(|| crate::wmf::decode_wmf(raw_bytes))
        .map(|mut img| {
            img.crop = crop;
            if crop.grayscale {
                crate::image::apply_grayscale(&mut img.premultiplied_rgba);
            }
            img
        })
        .or_else(|| {
            crate::placeholder::sniff_metafile(raw_bytes).map(|kind| {
                crate::placeholder::metafile_placeholder_with_label(kind, font_bytes)
            })
        })
}

/// [`decode_recognized_image`] plus the final, unconditional arm SPEC-17's
/// own asset-class table row for raster images promises ("Raster images
/// (PNG/JPEG/GIF/BMP/TIFF): **not decoded**; bounded placeholder w/
/// correct rect + label (RN-REQ-1b)", spec17.tex; SPEC-05's `ImagePoster`
/// row pins the same contract for the scene node — "bounds correct; no
/// decoded pixels"): bytes nothing recognized (a BMP/TIFF/WebP
/// sub-format still outside every real decoder's scope, a truncated or
/// corrupt file of *any* format, plain garbage) paint
/// [`crate::placeholder::unrecognized_raster_placeholder_with_label`]'s
/// deterministic generic tile instead of nothing. Before this arm, that
/// promise held only for the recognized fallbacks (EMF/WMF signatures),
/// and an unrecognized-raster `p:pic` rendered byte-for-byte identical to
/// one with no image at all — the exact dishonesty MEDIA-REQ-3 exists to
/// rule out. Infallible by construction now (the return type says so):
/// an ordinary `p:pic` whose bytes resolved at all always paints
/// *something* bounded by its own shape quad.
///
/// `crop` still never applies to any synthetic tile (this one included) —
/// [`decode_recognized_image`]'s doc comment's own real-decode-arms-only
/// scope, unchanged.
fn decode_paintable_image(raw_bytes: &[u8], crop: ImageCrop, font_bytes: &[u8]) -> ImagePaint {
    decode_recognized_image(raw_bytes, crop, font_bytes).unwrap_or_else(|| {
        crate::placeholder::unrecognized_raster_placeholder_with_label(font_bytes)
    })
}

/// SPEC-17 MEDIA-REQ-3's own "class" fact about a shape's raw image bytes
/// -- which of [`decode_paintable_image`]'s three possible *kinds of
/// paint* this exact byte sequence would take, *without* actually running
/// the raster backend or holding a decoded pixel buffer.
/// [`decode_paintable_image`] only ever hands a caller the finished
/// [`ImagePaint`] itself (and, since its unconditional final arm landed,
/// *always* hands one back), collapsing "a real photo decoded", "an
/// EMF/WMF metafile placeholder painted instead", and "the generic
/// unrecognized-raster placeholder painted instead" into
/// indistinguishable pixel buffers -- exactly the distinction
/// MEDIA-REQ-3's own "poster honesty" report half needs
/// (`xenon_core::verify`'s own media-poster diagnostic collector, the
/// production caller of [`classify_image_bytes`]) and [`ImagePaint`]
/// itself cannot carry (it has no "how was this produced" tag of its
/// own). Reuses exactly [`crate::image::decode_png`]/`decode_jpeg`/
/// `decode_gif`/[`crate::placeholder::sniff_metafile`] -- the identical
/// calls [`decode_recognized_image`] itself makes, in the identical
/// order -- so the two functions cannot silently disagree about which
/// bytes fall into which bucket; pinned by this module's own
/// `classify_image_bytes_agrees_with_decode_paintable_image_on_every_arm`
/// test below rather than merely asserted here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageBytesClass {
    /// A real PNG/JPEG/GIF decode succeeded — [`decode_paintable_image`]
    /// paints the real decoded pixels, no placeholder involved.
    Decoded,
    /// Every real decoder failed, but the bytes were recognized as an
    /// EMF/WMF metafile container — [`decode_paintable_image`] paints
    /// [`crate::placeholder::metafile_placeholder`]'s deterministic hatch
    /// instead of the shape's own real content.
    Metafile(crate::placeholder::MetafileKind),
    /// Neither a real decode nor a recognized metafile signature — for an
    /// ordinary `p:pic`, [`decode_paintable_image`]'s own final arm
    /// paints [`crate::placeholder::unrecognized_raster_placeholder`]'s
    /// deterministic generic tile (RN-REQ-1b's bounded placeholder for
    /// the raster class's undecoded remainder — the pre-existing
    /// "nothing paints at all" behavior this class used to document was
    /// itself the MEDIA-REQ-3 violation that arm closed). An OLE frame
    /// whose resolved *preview* bytes land here keeps
    /// [`crate::placeholder::ole_object_placeholder`]'s own grid tile
    /// instead — its class's own placeholder, per `paint_scene`'s OLE
    /// branch (which is why that branch calls [`decode_recognized_image`]
    /// rather than this enum's namesake dispatch).
    Unrecognized,
}

#[must_use]
pub fn classify_image_bytes(raw_bytes: &[u8]) -> ImageBytesClass {
    // **Order and gating here are a measured performance fix, and both are
    // semantics-preserving.** This function answers a CLASSIFICATION
    // question, but the obvious implementation (try each decoder, see which
    // succeeds) pays a full pixel decode -- allocation and all -- for every
    // image, on every call. `xenon_core::verify` calls it once per picture
    // per slide, so a photo-heavy deck re-decoded every image on every
    // `Engine::verify`. Measured on a real 28-slide deck, the
    // `unsupported-feature` class (this function's only caller) cost 5.71s
    // of a 7.38s verify -- ~5x the whole per-slide spine.
    //
    // Two changes, neither of which can change an answer:
    //
    // 1. **`sniff_metafile` first.** It is a bounded magic-byte read, and a
    //    byte string cannot be both a valid EMF/WMF container and a valid
    //    PNG/JPEG/GIF -- their signatures are mutually exclusive -- so
    //    testing it first returns the identical verdict without ever
    //    attempting a raster decode for metafile input.
    // 2. **Magic-byte gating before each decoder.** A decoder cannot
    //    succeed on bytes lacking its own signature (`decode_gif` already
    //    rejects on exactly this check internally, and PNG/JPEG are
    //    likewise signature-led), so skipping an attempt whose magic does
    //    not match removes only work that was guaranteed to fail.
    //
    // What is deliberately NOT done: classifying purely by signature. A
    // truncated or corrupt PNG has a valid signature but does not decode,
    // and the render path would paint a placeholder for it -- so
    // `Decoded` must keep meaning "the decoder really succeeded", not
    // "the header looked right". That is why the matching decoder is still
    // run in full rather than trusted from its magic bytes alone.
    if let Some(kind) = crate::placeholder::sniff_metafile(raw_bytes) {
        return ImageBytesClass::Metafile(kind);
    }
    const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    const JPEG_MAGIC: &[u8] = &[0xFF, 0xD8, 0xFF];
    let decoded = if raw_bytes.starts_with(PNG_MAGIC) {
        crate::image::decode_png(raw_bytes).is_some()
    } else if raw_bytes.starts_with(JPEG_MAGIC) {
        crate::image::decode_jpeg(raw_bytes).is_some()
    } else if raw_bytes.starts_with(b"GIF87a") || raw_bytes.starts_with(b"GIF89a") {
        crate::image::decode_gif(raw_bytes).is_some()
    } else {
        false
    };
    if decoded {
        ImageBytesClass::Decoded
    } else {
        ImageBytesClass::Unrecognized
    }
}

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
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    line_end_markers: &[(ObjectId, LineEndMarkers)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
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
            let tiled = background_tile.is_some_and(|tile| {
                paint_tiled_background(&mut backend, w, h, &image, tile, scale_fx)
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
        let Some(corners) = quad_f32(quad_px) else {
            continue; // degenerate/out-of-range coordinates
        };
        let quad = QuadPath { corners };
        // The same box at its true fractional device position, used for
        // *stroke* geometry and only when the shape's own resolved
        // [`StrokeStyle::subpixel_position`] asks for it (see that
        // field's doc comment for the real-PowerPoint evidence, and
        // [`quad_subpx_f32`] for the conversion). Falls back to the
        // whole-pixel `quad` if any coordinate is out of f32's exact
        // range — the same defensive posture `quad_f32` itself takes,
        // never a silently imprecise stroke.
        let subpixel_quad = quad_subpx_f32(quad_subpx).map_or(quad, |c| QuadPath { corners: c });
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
        // [`decode_recognized_image`] dispatch an ordinary `p:pic`
        // decodes through (a real WMF-format legacy preview,
        // `Test_Examples/pptx/poi_45541_Footer.pptx` slide8's own
        // `ppt/media/image2.wmf`, must reach the same metafile-hatch
        // fallback a plain `p:pic` with identical bytes would, not some
        // OLE-specific alternative). An id in `ole_placeholders` with no
        // `images` entry at all, or one whose bytes nothing recognizes,
        // still falls through to `ole_object_placeholder`'s grid tile
        // exactly as before this addition — deliberately the
        // recognized-paths-only helper here, NOT `decode_paintable_image`
        // (whose final arm would paint the *generic raster* tile for
        // unrecognized bytes): SPEC-17's asset-class table gives OLE
        // objects their own placeholder row, and an OLE frame whose
        // resolved preview is unrecognizable is still an OLE frame — its
        // honest mark is its own class's grid, not the raster class's
        // checkerboard (pinned by `ole_placeholder_id_with_an_undecodable
        // _images_entry_still_falls_back_to_the_grid`).
        if ole_placeholders.contains(&src.id) {
            let preview = images
                .iter()
                .find(|(id, _, _)| *id == src.id)
                .and_then(|(_, raw_bytes, crop)| decode_recognized_image(raw_bytes, *crop, font_bytes));
            match &preview {
                Some(image) => backend.fill_quad_image(&quad, image),
                None => backend.fill_quad_image(&quad, &crate::placeholder::ole_object_placeholder()),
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
        #[allow(clippy::cast_precision_loss)]
        let width_px = emu_to_px_scaled(width_emu, scale_fx) as f32;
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
            .map(|(_, raw_bytes, crop)| decode_paintable_image(raw_bytes, *crop, font_bytes));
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
                paint_outer_shadow(&mut backend, &quad, *kind, shadow, scale_fx);
            }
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
        // A straight line (`PathKind::Line`) is its box's DIAGONAL. Its
        // box is collapsed onto that diagonal here -- `[TL, BR, BR, TL]`,
        // the same there-and-back shape a flat (`cx="0"`/`cy="0"`) box
        // already has -- and then painted by the `Rect` arm unchanged, so
        // the stroke, its end shortening and both arrowhead paths are the
        // ones every horizontal and vertical connector already uses.
        // `corners[0]`/`corners[2]` stay the two line ends, which is all
        // that arm reads them as. Nothing is filled: the collapsed box has
        // no area, and the preset declares no fill path at all.
        let is_line = matches!(kind, PathKind::Line);
        let (quad, stroke_quad_path) = if is_line {
            (
                QuadPath {
                    corners: [quad.corners[0], quad.corners[2], quad.corners[2], quad.corners[0]],
                },
                QuadPath {
                    corners: [
                        stroke_quad_path.corners[0],
                        stroke_quad_path.corners[2],
                        stroke_quad_path.corners[2],
                        stroke_quad_path.corners[0],
                    ],
                },
            )
        } else {
            (quad, stroke_quad_path)
        };
        let (image, gradient, path_gradient, fill, soft_edge_fill) = if is_line {
            (None, None, None, None, None)
        } else {
            (image, gradient, path_gradient, fill, soft_edge_fill)
        };
        match kind {
            PathKind::Rect | PathKind::Line => {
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
                    backend.fill_quad_image(&quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_gradient(&quad, gradient);
                } else if let Some(path_gradient) = path_gradient {
                    backend.fill_quad_path_gradient(&quad, path_gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad(&quad, fill);
                }
                if let Some(stroke) = stroke {
                    // Connector arrowheads (`a:ln/a:headEnd`/`a:tailEnd`)
                    // -- only reachable here, `PathKind::Rect`, since that
                    // is the only kind a connector ever resolves to (no
                    // dedicated `PathKind` exists for a line/connector
                    // preset). `quad.corners[0]` (`TL`) and `quad.
                    // corners[2]` (`BR`) are exactly the `straightConnector1`
                    // preset's own local `(0,0)`/`(w,h)` line endpoints
                    // mapped through this shape's full resolved transform
                    // (RN-REQ-16: correct under rotation, not just the
                    // axis-aligned case), same "already-baked-in ancestor
                    // transform" posture every other `quad`-based paint
                    // step in this match already relies on -- painted in
                    // the shape's own `stroke` color (never a fabricated
                    // default), same "absent = no paint" posture the
                    // color/gradient/image lookups above already have.
                    //
                    // `line_end_markers` (this round's new, richer
                    // capability -- [`LineEndMarkers`]'s own doc comment)
                    // takes over *both* the arrowhead painting below *and*
                    // the line's own stroked endpoint (shortened by each
                    // present end's own marker inset, [`inset_connector_
                    // quad`]'s own doc comment) whenever this shape has a
                    // real entry there, entirely in place of the legacy
                    // [`LineEndArrows`] boolean-triangle path just below --
                    // the two parameters are never populated for the same
                    // shape by any real caller today (every pre-existing
                    // entry point still only ever threads `line_ends`,
                    // defaulting `line_end_markers` to `&[]`), so "richer
                    // wins outright, no per-end merge" is simpler and no
                    // less correct than trying to blend the two.
                    //
                    // The stroke itself always starts from `stroke_quad_
                    // path`, not `quad`: a stroke paints at its true
                    // fractional device position (the subpixel-stroke
                    // slice — see `quad_subpx_f32`). `inset_connector_
                    // quad` (when richer markers apply) shortens that same
                    // subpixel-accurate path, not the whole-pixel `quad`
                    // the fill above deliberately keeps -- the two differ
                    // by at most half a device pixel either way. Arrow-
                    // marker fills themselves still anchor off `quad`'s
                    // own whole-pixel corners (`head_tip`/`tail_tip`
                    // below), same as every other `quad`-based fill step.
                    let head_tip = quad.corners[0];
                    let tail_tip = quad.corners[2];
                    let richer_markers = line_end_markers
                        .iter()
                        .find(|(id, _)| *id == src.id)
                        .map(|(_, m)| *m);
                    let stroke_quad = match richer_markers {
                        Some(markers) => inset_connector_quad(
                            &stroke_quad_path,
                            width_px,
                            markers.head,
                            markers.tail,
                        ),
                        None => stroke_quad_path,
                    };
                    backend.stroke_quad(&stroke_quad, stroke, width_px, style);
                    if let Some(markers) = richer_markers {
                        if let Some(marker) = markers.head {
                            paint_arrow_marker(&mut backend, head_tip, tail_tip, width_px, marker, stroke);
                        }
                        if let Some(marker) = markers.tail {
                            paint_arrow_marker(&mut backend, tail_tip, head_tip, width_px, marker, stroke);
                        }
                    } else if let Some(&(_, ends)) = line_ends.iter().find(|(id, _)| *id == src.id) {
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
                    backend.fill_quad_ellipse_image(&quad, image);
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
            | PathKind::Triangle
            | PathKind::FlowChartInputOutput
            | PathKind::FlowChartManualOperation
            | PathKind::FlowChartPreparation
            | PathKind::FlowChartManualInput
            | PathKind::Dodecagon
            | PathKind::FlowChartOffpageConnector
            | PathKind::FlowChartPunchedCard
            | PathKind::FlowChartMerge
            | PathKind::FlowChartCollate => {
                // The straight-edge polygon inscribed in `quad`'s true
                // parallelogram (RN-REQ-16 extended to these presets the
                // same way it already covers `Ellipse`) — `polygon_points`
                // is `None` only for `Rect`/`Ellipse`/`RoundRect`, none of
                // which ever reach this arm (each has its own arm above/
                // below), so this is always `Some` here; an empty slice
                // degrades to painting nothing rather than panicking.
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
            PathKind::RightArrow | PathKind::LeftArrow => {
                // A real per-shape `w`/`h` formula, not a fixed point
                // list (`PathKind::arrow_points`'s own doc comment has
                // the full fetched-formula derivation) — `local_ext` is
                // the shape's own *true* pre-rotation/-flip authored
                // width/height, the ECMA-376 guide formulas for this
                // preset are defined in terms of; the AABB derived from
                // `quad`'s own corners would be wrong here for a rotated
                // arrow (rotation is folded into `quad`, not `local_ext`).
                // `arrow_points` is `None` only for a degenerate non-
                // positive extent (or a kind other than these two, which
                // never reaches this arm) — falls back to a zero-area
                // point list, painting nothing, same "degrade, don't
                // panic" posture the polygon arm's own empty-slice
                // fallback above already has.
                let (w, h) = src.local_ext;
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
            | PathKind::CurvedConnector5 { .. } => {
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
                } else if let Some(fill) = fill {
                    backend.fill_quad_polygon(&quad, &points, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_polygon(&quad, &points, stroke, width_px, style);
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
                    backend.fill_quad_ellipse_image(&quad, image);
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
                if let Some((pts, n)) = kind.custom_polygon_local_points() {
                    let points = &pts[..n];
                    if let Some(image) = &image {
                        backend.fill_quad_polygon_image(&quad, points, image);
                    } else if let Some(gradient) = gradient {
                        backend.fill_quad_polygon_gradient(&quad, points, gradient);
                    } else if let Some(fill) = fill {
                        backend.fill_quad_polygon(&quad, points, fill);
                    }
                    if let Some(stroke) = stroke {
                        backend.stroke_quad_polygon(&quad, points, stroke, width_px, style);
                    }
                }
            }
        }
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
        for (_, run) in glyph_runs.iter().filter(|(id, _)| *id == src.id) {
            let same_line = current_line == Some(run.line_index);
            let start_pen_x = if same_line { pen_x } else { None };
            let shared_baseline_y = if same_line { baseline_y } else { None };
            let (ending_pen_x, used_baseline_y) = paint_glyph_run(
                &mut backend,
                quad_px,
                run,
                font_bytes,
                scale_fx,
                start_pen_x,
                shared_baseline_y,
            );
            pen_x = Some(ending_pen_x);
            baseline_y = Some(used_baseline_y);
            current_line = Some(run.line_index);
        }
    }
    backend.end()
}

/// [`paint_outer_shadow`]'s ring count: enough bands that the stepped
/// approximation stays within ~0.013 alpha of a true gaussian falloff at
/// the blur radii real Office themes author (see that function's own doc
/// comment for the measured account), few enough that a slide of shadowed
/// shapes costs a handful of extra quad fills each, not a per-pixel blur
/// pass.
const SHADOW_RING_COUNT: usize = 8;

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
/// **σ = blur_px / 2.5 is a measured relation, not a guess**: PowerPoint's
/// own 960x720 export of `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx`
/// (theme `a:outerShdw blurRad="40000" dist="23000" dir="5400000"`, 35%
/// black) shows an edge falloff fitting `A(s) = 0.35·Φ(−s/σ)` with
/// σ ≈ 1.6–1.68px at blurRad = 4.199px — within 0.02 alpha at all nine
/// sampled edge offsets; this ring reconstruction reproduces that
/// measured profile to within 0.013 alpha (~3 gray levels on white).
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
fn paint_outer_shadow(
    backend: &mut TinySkiaBackend,
    quad: &QuadPath,
    kind: PathKind,
    shadow: &ShadowPaint,
    scale_fx: i64,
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
    let fill_ring = |backend: &mut TinySkiaBackend, ring_quad: &QuadPath, paint: Rgba8| {
        // Rect rings for every polygon kind (v1 scope, see the doc
        // comment); only a true ellipse gets elliptical rings —
        // including `smileyFace`, whose *silhouette* is exactly the
        // inscribed ellipse `PathKind::Ellipse` paints (its eyes and
        // mouth sit strictly inside that outline and cast no separate
        // shadow of their own), so it belongs on this side of the split
        // rather than falling to the rectangular default.
        if kind == PathKind::Ellipse || matches!(kind, PathKind::SmileyFace { .. }) {
            backend.fill_quad_ellipse(ring_quad, paint);
        } else {
            backend.fill_quad(ring_quad, paint);
        }
    };
    if blur_px <= 0.0 {
        // No blur: the shadow is the exact offset silhouette at peak
        // alpha — one hard-edged fill, no ring stack.
        fill_ring(backend, &ring(0.0), shadow.color);
        return;
    }
    let sigma = blur_px / 2.5;
    let peak = f32::from(shadow.color.a) / 255.0;
    let mut prev_cum = 0.0f32;
    for (k, &cum_weight) in SHADOW_RING_CUMULATIVE.iter().enumerate() {
        let inflate = 2.0 * sigma * (1.0 - 2.0 * (k as f32) / 7.0);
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
            &ring(inflate),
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
/// Clamped defensively so the result is never a negative- or zero-width/
/// height rect regardless of what the caller passes (REL-REQ-5): each raw
/// percentage is first clamped to `[0, 100_000]` (rejecting a negative
/// value outright, unlike [`ImageCrop`]'s own deliberately-signed decal
/// insets — `a:fillRect`'s own real-world authored values are never
/// negative, and ECMA's `ST_Percentage` domain for this element is
/// `[0, 100_000]`), then `x1`/`y1` is floored at `x0`/`y0` so an
/// individually-in-range-but-jointly-degenerate pair (`l + r >= 100_000`)
/// collapses that axis to a single point (a zero-width paint, not an
/// inverted or panicking one) rather than swapping the quad's own corners.
/// `xenon_core::theme::bg_blip_fill_fill_rect` already normalizes this
/// exact degenerate case back to `0`/`0` before it ever reaches here (see
/// that function's own doc comment) — this is an independent, cheaper
/// second guard for any other caller that builds a [`BgFillRect`] by hand.
fn bg_fill_rect_quad(w: u32, h: u32, fill_rect: &BgFillRect) -> QuadPath {
    #[allow(clippy::cast_precision_loss)]
    let (w_f32, h_f32) = (w as f32, h as f32);
    #[allow(clippy::cast_precision_loss)]
    let pct = |v: i32| v.clamp(0, 100_000) as f32 / 100_000.0;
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
) -> bool {
    let tile_w_px = tile_dim_px(image.width, tile.sx_pct1000, scale_fx);
    let tile_h_px = tile_dim_px(image.height, tile.sy_pct1000, scale_fx);
    if tile_w_px <= 0 || tile_h_px <= 0 {
        return false;
    }

    let tx_px = emu_to_px_scaled(tile.tx_emu, scale_fx);
    let ty_px = emu_to_px_scaled(tile.ty_emu, scale_fx);
    // The first tile at or before the canvas origin: reducing the phase
    // into `[0, tile size)` first (`rem_euclid`, sign-symmetric — a
    // negative tx/ty lands at the same visual phase a positive one would)
    // then stepping back one full tile guarantees `start_x`/`start_y` are
    // always <= 0, so the grid below always fully covers `x=0`/`y=0`.
    let start_x = tx_px.rem_euclid(tile_w_px) - tile_w_px;
    let start_y = ty_px.rem_euclid(tile_h_px) - tile_h_px;

    // Manual ceiling division (`i64::div_ceil` is still unstable for
    // *signed* integers on this workspace's pinned toolchain, unlike the
    // already-stable unsigned version) -- safe here since both the
    // numerator (`w`/`h` already pixel-cap-checked positive, `start_x`/
    // `start_y` always `<= 0`) and the divisor (`tile_w_px`/`tile_h_px`,
    // already checked `> 0` just above) are positive.
    let cols = (i64::from(w) - start_x + tile_w_px - 1) / tile_w_px;
    let rows = (i64::from(h) - start_y + tile_h_px - 1) / tile_h_px;
    if cols <= 0
        || rows <= 0
        || i128::from(cols) * i128::from(rows) > i128::from(MAX_BACKGROUND_TILES)
    {
        return false;
    }

    #[allow(clippy::cast_precision_loss)]
    let (tile_w_f32, tile_h_f32) = (tile_w_px as f32, tile_h_px as f32);
    for row in 0..rows {
        for col in 0..cols {
            #[allow(clippy::cast_precision_loss)]
            let (x0, y0) = (
                (start_x + col * tile_w_px) as f32,
                (start_y + row * tile_h_px) as f32,
            );
            let quad = QuadPath {
                corners: [
                    (x0, y0),
                    (x0 + tile_w_f32, y0),
                    (x0 + tile_w_f32, y0 + tile_h_f32),
                    (x0, y0 + tile_h_f32),
                ],
            };
            backend.fill_quad_image(&quad, image);
        }
    }
    true
}

/// One tile axis's own device-pixel size: `image_px` (the decoded
/// image's own native width or height) at 100% is exactly `image_px`
/// device pixels at render scale 1.0 (`EMU_PER_PX_AT_SCALE_1` is, by
/// construction, "1 image pixel == 1 device pixel at scale 1.0"), scaled
/// by `pct1000` (a non-positive value — absent was already defaulted by
/// `xenon_core::theme::bg_blip_fill_tile`, so `<= 0` here only ever means
/// a genuinely authored zero/negative `sx`/`sy`, ECMA-nonsensical —
/// falls back to `100_000` = 100% rather than producing a zero/negative
/// tile), then converted to this render's own `scale_fx` via
/// [`emu_to_px_scaled`], the same EMU pipeline every other quantity in
/// this module already goes through.
///
/// All intermediate arithmetic is `i128` specifically so a large,
/// adversarial `pct1000` (parsed as a bare `i32`, so up to ~2.1 billion,
/// i.e. ~21474%) cannot overflow the multiply the way it could in `i64`
/// (`image_px` is bounded by [`crate::image::MAX_DECODED_PIXELS`], but
/// `image_px * EMU_PER_PX_AT_SCALE_1 * pct1000` at that ceiling still
/// exceeds `i64::MAX`) — the final `i64::try_from` only ever saturates on
/// such a degenerate input, at which point the resulting tile is already
/// far larger than any reachable canvas edge (`MAX_RENDER_EDGE_PX`), so
/// clamping changes no real, in-range result.
fn tile_dim_px(image_px: u32, pct1000: i32, scale_fx: i64) -> i64 {
    let pct1000 = if pct1000 > 0 {
        i128::from(pct1000)
    } else {
        100_000
    };
    let native_emu = i128::from(image_px) * i128::from(EMU_PER_PX_AT_SCALE_1);
    let scaled_emu = native_emu * pct1000 / 100_000;
    let scaled_emu = i64::try_from(scaled_emu).unwrap_or(i64::MAX);
    emu_to_px_scaled(scaled_emu, scale_fx)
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
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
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
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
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
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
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
        &[],
        &[],
        &[],
        &[],
        &[],
        None,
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
    line_ends: &[(ObjectId, LineEndArrows)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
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
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        line_ends,
        &[],
        &[],
        &[],
        &[],
        None,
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
    line_ends: &[(ObjectId, LineEndArrows)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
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
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        line_ends,
        &[],
        &[],
        &[],
        &[],
        None,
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
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows(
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
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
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
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        line_ends,
        shadows,
        soft_edges,
        &[],
        path_gradients,
        background_gradient,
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
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    path_gradients: &[(ObjectId, PathGradient)],
    background_gradient: Option<&LinearGradient>,
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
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
        images,
        ole_placeholders,
        background_image,
        background_tile,
        background_fill_rect,
        background_duotone,
        line_ends,
        shadows,
        soft_edges,
        &[],
        path_gradients,
        background_gradient,
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// This round's own new richest pair: adds `line_end_markers` on top of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_and_shadows`]
/// -- [`LineEndMarkers`]'s own doc comment has the full account of why
/// this is a *new sibling* rather than one more parameter grown onto
/// that function in place (the pre-existing convention every earlier
/// "extend in place" doc comment in this module states for itself):
/// that function's own two real callers live in `xenon_core::render.rs`,
/// a file this round's own task scope holds fixed, so its signature
/// cannot move. No caller anywhere in this workspace reaches this
/// function yet outside this module's own tests -- wiring real
/// `a:headEnd`/`a:tailEnd@type`/`@w`/`@len` XML into a real
/// `line_end_markers` list (the `xenon_core::theme.rs` parser work
/// [`LineEndMarkers`]'s own doc comment discloses) is the follow-up
/// that would make it reachable from a real render. `line_end_markers =
/// &[]` is behavior-identical to the sibling above, so this doesn't
/// change any existing caller's output either. **One capability gap,
/// stated rather than silently dropped**: unlike the sibling above,
/// this pair does NOT thread `path_gradients` (`a:gradFill/a:path`
/// support landed in a separate, later change to that sibling, after
/// this pair already existed) -- it calls [`paint_scene`] with
/// `path_gradients = &[]` unconditionally, so a shape needing both a
/// path gradient fill AND a rich line-end marker cannot get both from
/// this entry point today.
///
/// **`line_end_markers`**: shapes whose `ObjectId` appears here paint
/// [`paint_arrow_marker`]'s own richer marker geometry (any of
/// [`ArrowKind::Triangle`]/[`ArrowKind::Diamond`]/[`ArrowKind::Oval`], at
/// any independent width/length [`ArrowSize`]) at whichever end(s)
/// [`LineEndMarkers`] carries a `Some`, in place of (not alongside) the
/// legacy [`LineEndArrows`]-driven triangle for that same shape -- see
/// [`paint_scene`]'s own `PathKind::Rect` arm doc comment for the exact
/// "richer wins outright" precedence rule. Each present end's own line
/// stroke is additionally shortened by that end's own marker inset
/// ([`inset_connector_quad`]'s own doc comment) before either the line
/// or the marker paints, so a tapering marker (`Diamond`/`Oval`) never
/// shows the plain stroke poking out past its own narrow base.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_shadows_soft_edges_and_line_end_markers(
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
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    line_end_markers: &[(ObjectId, LineEndMarkers)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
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
        images,
        ole_placeholders,
        background_image,
        background_tile,
        None,
        None,
        line_ends,
        shadows,
        soft_edges,
        line_end_markers,
        &[],
        None,
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// The direct JPEG sibling of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_shadows_soft_edges_and_line_end_markers`]
/// — identical parameters and paint pipeline, diverging only at the final
/// [`encode_jpeg`] call, same relationship every other PNG/JPEG pair in
/// this module already has.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_shadows_soft_edges_and_line_end_markers(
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
    line_ends: &[(ObjectId, LineEndArrows)],
    shadows: &[(ObjectId, ShadowPaint)],
    soft_edges: &[(ObjectId, SoftEdgePaint)],
    line_end_markers: &[(ObjectId, LineEndMarkers)],
) -> Result<Vec<u8>, RasterError> {
    let buf = paint_scene(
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
        images,
        ole_placeholders,
        background_image,
        background_tile,
        None,
        None,
        line_ends,
        shadows,
        soft_edges,
        line_end_markers,
        &[],
        None,
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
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
/// `a:rPr@u`/`@strike`): painted as plain rects, positioned/sized from the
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
    shadow: &ShadowPaint,
    scale_fx: i64,
) {
    if shadow.color.a == 0 {
        return;
    }
    let dx = emu_to_px_subpixel(shadow.dx_emu, scale_fx);
    let dy = emu_to_px_subpixel(shadow.dy_emu, scale_fx);
    let blur_px = emu_to_px_subpixel(shadow.blur_emu, scale_fx);
    let Some(local_path) = crate::glyph::glyph_path_at(
        font_bytes,
        glyph_id,
        ppem,
        origin_x + dx,
        origin_y + dy,
        italic,
    ) else {
        return;
    };
    let Some(device_path) = crate::backend::transform_glyph_path_into_quad(quad, &local_path)
    else {
        return;
    };
    if blur_px <= 0.0 {
        backend.fill_glyph_path(&device_path, shadow.color, None);
        return;
    }
    let sigma = blur_px / 2.5;
    let peak = f32::from(shadow.color.a) / 255.0;
    let mut prev_cum = 0.0f32;
    for (k, &cum_weight) in SHADOW_RING_CUMULATIVE.iter().enumerate() {
        let inflate = 2.0 * sigma * (1.0 - 2.0 * (k as f32) / 7.0);
        let cum = peak * cum_weight;
        let alpha = (cum - prev_cum) / (1.0 - prev_cum);
        prev_cum = cum;
        let a_byte = (alpha * 255.0).round() as u8;
        if a_byte == 0 {
            continue;
        }
        let ring_color = Rgba8 {
            r: shadow.color.r,
            g: shadow.color.g,
            b: shadow.color.b,
            a: a_byte,
        };
        // See this function's own doc comment: a non-positive inflate has
        // no stroke-based erosion counterpart, so it clamps to an
        // unstroked fill of the same true silhouette rather than
        // attempting to shrink it.
        let stroke_width = (inflate > 0.0).then_some(2.0 * inflate);
        backend.fill_glyph_path(&device_path, ring_color, stroke_width);
    }
}

// `pub(crate)`, not private: [`crate::placeholder::metafile_placeholder_with_label`]
// calls this directly to paint its own short "EMF"/"WMF" glyph run onto a
// standalone tile-sized [`TinySkiaBackend`] — the identical glyph-outline
// paint mechanics an ordinary scene's own text already goes through, not a
// second, drifting glyph-painting implementation for the placeholder's own
// label.
pub(crate) fn paint_glyph_run(
    backend: &mut TinySkiaBackend,
    quad_px: &[(i64, i64); 4],
    run: &GlyphRunPaint,
    font_bytes: &[u8],
    scale_fx: i64,
    start_pen_x: Option<f32>,
    shared_baseline_y: Option<f32>,
) -> (f32, f32) {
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
    let has_font_override = run.font_bytes.is_some();
    let resolved_font_bytes = run.font_bytes.unwrap_or(font_bytes);
    let bold_stroke_width_px =
        (!has_font_override && run.bold).then_some(ppem * FAUX_BOLD_WIDTH_RATIO);
    let apply_faux_italic = !has_font_override && run.italic;
    let baseline_y = shared_baseline_y.unwrap_or_else(|| {
        #[allow(clippy::cast_precision_loss)]
        let line_number = run.line_index.saturating_add(1) as f32;
        // The shape's own vertical text offset (top inset + vertical-anchor
        // centering, `GlyphRunPaint::line_top_offset_emu`) is folded into
        // each *fresh* baseline here; a continuing same-line run inherits it
        // via `shared_baseline_y` and so never re-adds it.
        #[allow(clippy::cast_precision_loss)]
        let top_offset_px = emu_to_px_scaled(run.line_top_offset_emu, scale_fx) as f32;
        line_number * ppem + top_offset_px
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
    let run_start_x = start_pen_x.unwrap_or(line_start_x);
    // `a:rPr/a:highlight`: the box behind this run. On the line's own
    // baseline (a superscript is highlighted with its line, not lifted),
    // and under the glyphs, which are painted next.
    if let Some(highlight) = run.highlight {
        let width_px: f32 = run
            .glyphs
            .iter()
            .map(|glyph| {
                #[allow(clippy::cast_precision_loss)]
                let advance_px = emu_to_px_scaled(glyph.x_advance, scale_fx) as f32;
                advance_px
            })
            .sum();
        if width_px > 0.0 {
            if let Some(device_quad) = crate::backend::quad_from_local_rect(
                &quad,
                &RectPath {
                    x: run_start_x,
                    y: baseline_y - HIGHLIGHT_ASCENT_EM * ppem,
                    w: width_px,
                    h: HIGHLIGHT_HEIGHT_EM * ppem,
                },
            ) {
                backend.fill_quad(&device_quad, highlight);
            }
        }
    }
    let mut pen_x = run_start_x;
    for glyph in &run.glyphs {
        #[allow(clippy::cast_precision_loss)]
        let x_offset_px = emu_to_px_scaled(glyph.x_offset, scale_fx) as f32;
        #[allow(clippy::cast_precision_loss)]
        let y_offset_px = emu_to_px_scaled(glyph.y_offset, scale_fx) as f32;
        if let Ok(glyph_id) = u16::try_from(glyph.glyph_id) {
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
                    pen_x + x_offset_px,
                    glyph_baseline_y - y_offset_px,
                    apply_faux_italic,
                    shadow,
                    scale_fx,
                );
            }
            if let Some(local_path) = crate::glyph::glyph_path_at(
                resolved_font_bytes,
                glyph_id,
                ppem,
                pen_x + x_offset_px,
                glyph_baseline_y - y_offset_px,
                apply_faux_italic,
            ) {
                if let Some(device_path) =
                    crate::backend::transform_glyph_path_into_quad(&quad, &local_path)
                {
                    backend.fill_glyph_path(&device_path, run.color, bold_stroke_width_px);
                }
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let x_advance_px = emu_to_px_scaled(glyph.x_advance, scale_fx) as f32;
        pen_x += x_advance_px;
    }
    if run.underline != TextDecoration::None || run.strike != TextDecoration::None {
        if let Some(metrics) = crate::glyph::decoration_metrics(resolved_font_bytes, ppem) {
            paint_text_decoration(
                backend,
                &quad,
                run.underline,
                run_start_x,
                pen_x,
                glyph_baseline_y,
                metrics.underline_offset,
                metrics.underline_thickness,
                run.color,
            );
            paint_text_decoration(
                backend,
                &quad,
                run.strike,
                run_start_x,
                pen_x,
                glyph_baseline_y,
                metrics.strikeout_offset,
                metrics.strikeout_thickness,
                run.color,
            );
        }
    }
    (pen_x, baseline_y)
}

/// Minimum decoration stroke thickness, device px — guards against a
/// degenerate/synthetic font whose `post`/`OS/2` tables report `0.0` (or a
/// sub-pixel value that would anti-alias away to nothing). Every real
/// bundled font this engine ships (Carlito) reports a real positive
/// thickness at any ordinary text size, so this floor is a defensive
/// REL-REQ-5 guard, not a value this engine's own real rendering path is
/// ever expected to actually hit.
const MIN_DECORATION_THICKNESS_PX: f32 = 1.0;

/// How far above its baseline a run's highlight box starts, and how tall
/// the box is, in ems. A first slice and not a measurement: about one
/// line of a text face (PowerPoint boxes the line's own ascent and
/// descent, which differ by face). The box is a little less than this
/// renderer's line pitch, so the boxes of two highlighted lines meet
/// without one painting over the descenders of the line above.
const HIGHLIGHT_ASCENT_EM: f32 = 0.93;
const HIGHLIGHT_HEIGHT_EM: f32 = 1.17;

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

/// [`ArrowSize`]'s own resolved scale factor, applied on top of
/// [`ARROWHEAD_LENGTH_STROKE_MULTIPLE`]/[`ARROWHEAD_WIDTH_STROKE_MULTIPLE`]
/// (each of which is exactly [`ArrowSize::Medium`]'s multiplier, `1.0`,
/// unchanged from before this size grid existed -- so a caller who only
/// ever resolves `Medium` on both axes, [`ArrowSize`]'s own `#[default]`,
/// reproduces the pre-existing single-fixed-size rendering byte for
/// byte). No ECMA-376 formula pins a numeric ratio for `sm`/`med`/`lg`
/// (ECMA names three buckets, not three sizes) -- these three multipliers
/// are this engine's own chosen policy constants, the same "no spec
/// formula, one engine-policy number, pinned by tests" posture
/// [`ARROWHEAD_LENGTH_STROKE_MULTIPLE`]'s own doc comment already states
/// for its single value, extended to a small bucket instead of one
/// number.
fn arrow_size_multiple(size: ArrowSize) -> f32 {
    match size {
        ArrowSize::Small => 0.6,
        ArrowSize::Medium => 1.0,
        ArrowSize::Large => 1.6,
    }
}

/// An [`ArrowMarker`]'s own resolved length in device px: the line's
/// resolved `width_px` times the fixed [`ARROWHEAD_LENGTH_STROKE_
/// MULTIPLE`] times `marker.length`'s own [`arrow_size_multiple`] --
/// [`ArrowKind::Triangle`] at [`ArrowSize::Medium`] on both axes
/// reproduces [`arrowhead_triangle_points`]'s own `arrow_len` exactly,
/// the same "extends the existing fixed size rather than replacing it"
/// posture this whole grid keeps throughout.
fn arrow_marker_len_px(marker: ArrowMarker, width_px: f32) -> f32 {
    width_px * ARROWHEAD_LENGTH_STROKE_MULTIPLE * arrow_size_multiple(marker.length)
}

/// [`arrow_marker_len_px`]'s own width sibling, using [`ARROWHEAD_WIDTH_
/// STROKE_MULTIPLE`] and `marker.width`'s own bucket instead.
fn arrow_marker_width_px(marker: ArrowMarker, width_px: f32) -> f32 {
    width_px * ARROWHEAD_WIDTH_STROKE_MULTIPLE * arrow_size_multiple(marker.width)
}

/// [`inset_connector_quad`]'s own per-marker inset distance: `0.0` for
/// [`ArrowKind::Triangle`] (its base is already the marker's own widest
/// point, so shortening the line underneath is not merely unneeded --
/// verified by [`line_end_markers_triangle_medium_matches_the_legacy_
/// line_ends_triangle`], it is actively wrong at the sub-pixel level:
/// the legacy [`LineEndArrows`] path paints the *un*-shortened line
/// first and the triangle on top, so an anti-aliased edge pixel where
/// the two shapes' own partial coverage overlaps is a two-layer blend;
/// shortening the line there removes that first layer and changes the
/// blended result even though the triangle's own opaque interior covers
/// the pixel identically either way -- a real, measured difference, not
/// a hypothetical one), [`arrow_marker_len_px`] for every other kind
/// (`Diamond`/`Oval`, both of which taper to an actual point at the
/// base, so the line-poke-through this exists to prevent is real there).
fn arrow_marker_inset_px(marker: ArrowMarker, width_px: f32) -> f32 {
    match marker.kind {
        ArrowKind::Triangle => 0.0,
        ArrowKind::Diamond | ArrowKind::Oval => arrow_marker_len_px(marker, width_px),
    }
}

/// Move `p` toward `toward` by `dist` device px, clamped so the result
/// never overshoots past `toward` itself (a marker inset larger than the
/// line's own remaining length just collapses the stroked line to a
/// single point at `toward` rather than reversing past it) -- a
/// defensive clamp, the same "degrade gracefully, never produce a
/// nonsensical geometry" posture [`arrowhead_triangle_points`]'s own
/// `len <= 0.0` guard already has. `p` unchanged (`dist` effectively 0)
/// when `p == toward` (nothing to move along).
fn move_point_toward(p: (f32, f32), toward: (f32, f32), dist: f32) -> (f32, f32) {
    let (dx, dy) = (toward.0 - p.0, toward.1 - p.1);
    let len = dx.hypot(dy);
    if len <= 0.0 || dist <= 0.0 {
        return p;
    }
    let clamped = dist.min(len);
    let (ux, uy) = (dx / len, dy / len);
    (p.0 + ux * clamped, p.1 + uy * clamped)
}

/// Whether two device-px points are the same point up to float noise --
/// backs [`inset_connector_quad`]'s own "which corners of this
/// connector's degenerate quad coincide with its true endpoint" scan.
/// `0.01` px is far tighter than anything AA-visible; this is purely an
/// exact-vs-float-roundoff check on values that started out identical
/// (the same corner, copied), not a "close enough to look the same"
/// visual tolerance.
fn points_close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

/// Shortens a connector's own stroked `quad` at whichever end(s) carry a
/// real marker, by that marker's own resolved [`arrow_marker_inset_px`]
/// (`spec05.tex`'s dash & arrowhead reference: "the line is shortened by
/// the marker's inset so strokes don't poke through open arrows" --
/// generalized here to any marker whose own silhouette tapers back to
/// less than the line's own stroke width at its base, [`ArrowKind::
/// Diamond`]/[`ArrowKind::Oval`], both of which taper to a *point* at
/// the base). [`ArrowKind::Triangle`]'s own inset is `0.0` -- a no-op,
/// via [`move_point_toward`]'s own `dist <= 0.0` early return -- so this
/// function leaves `quad` untouched for a `Triangle`-only marker list,
/// preserving byte-for-byte parity with the legacy [`arrowhead_triangle_
/// points`] path rather than merely "looking the same" (`arrow_marker_
/// inset_px`'s own doc comment has the measured reason this distinction
/// is load-bearing, not cosmetic).
///
/// **Scope**: exact for the same "degenerate quad" connector shape
/// [`arrowhead_triangle_points`]'s own doc comment already assumes (a
/// `straightConnector1`-style line authored with a genuinely zero local
/// width or height, so `quad`'s own four corners collapse into two
/// coincident pairs, one pair per true endpoint) -- this covers every
/// connector orientation (horizontal, vertical, or either rotated by
/// [`RN-REQ-16`]'s transform) because it does not hardcode *which* corner
/// indices coincide; it scans all four corners and moves every one
/// within [`points_close`]'s own float-noise tolerance of the affected
/// endpoint. A genuinely non-degenerate quad (real width *and* height,
/// no coincident corner pairs) only ever has `quad.corners[0]`/`[2]`
/// themselves match, so only those move -- a disclosed, pre-existing-
/// shape limit shared with every other connector-arrowhead computation
/// in this module, not a regression this function introduces.
fn inset_connector_quad(
    quad: &QuadPath,
    width_px: f32,
    head: Option<ArrowMarker>,
    tail: Option<ArrowMarker>,
) -> QuadPath {
    let mut corners = quad.corners;
    let head_tip = quad.corners[0];
    let tail_tip = quad.corners[2];
    if let Some(marker) = head {
        let inset = arrow_marker_inset_px(marker, width_px);
        let shortened = move_point_toward(head_tip, tail_tip, inset);
        for c in &mut corners {
            if points_close(*c, head_tip) {
                *c = shortened;
            }
        }
    }
    if let Some(marker) = tail {
        let inset = arrow_marker_inset_px(marker, width_px);
        let shortened = move_point_toward(tail_tip, head_tip, inset);
        for c in &mut corners {
            if points_close(*c, tail_tip) {
                *c = shortened;
            }
        }
    }
    QuadPath { corners }
}

/// One resolved [`ArrowMarker`]'s own paintable geometry: most shapes are
/// a straight-edge polygon in already-resolved device px
/// ([`RasterBackend::fill_polygon`]'s own input shape), but
/// [`ArrowKind::Oval`] needs the ellipse primitive instead
/// ([`RasterBackend::fill_quad_ellipse`]), so this carries whichever one
/// [`arrow_marker_geometry`] actually produced rather than forcing every
/// kind through one shared representation.
enum ArrowMarkerGeometry {
    /// Device-px vertices, in order, for [`RasterBackend::fill_polygon`].
    Polygon(Vec<(f32, f32)>),
    /// The bounding parallelogram for [`RasterBackend::fill_quad_ellipse`]
    /// -- the ellipse inscribed in it is the marker's own silhouette.
    Ellipse(QuadPath),
}

/// [`arrowhead_triangle_points`]'s own generalization across the full
/// `ArrowKind x ArrowSize` grid this round adds: `tip` sits exactly at
/// the line's own resolved endpoint (identical posture, unchanged),
/// oriented along the true device-space direction from `other_end` to
/// `tip`, sized via [`arrow_marker_len_px`]/[`arrow_marker_width_px`]
/// instead of the two bare constants [`arrowhead_triangle_points`]
/// itself still uses directly. `None` under the identical degenerate
/// cases (`tip == other_end`, `width_px <= 0.0`) [`arrowhead_triangle_
/// points`]'s own doc comment already states.
fn arrow_marker_geometry(
    tip: (f32, f32),
    other_end: (f32, f32),
    width_px: f32,
    marker: ArrowMarker,
) -> Option<ArrowMarkerGeometry> {
    if width_px <= 0.0 {
        return None;
    }
    let (dx, dy) = (tip.0 - other_end.0, tip.1 - other_end.1);
    let len = dx.hypot(dy);
    if len <= 0.0 {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (perp_x, perp_y) = (-uy, ux);
    let marker_len = arrow_marker_len_px(marker, width_px);
    let half_w = arrow_marker_width_px(marker, width_px) * 0.5;
    let base = (tip.0 - ux * marker_len, tip.1 - uy * marker_len);
    match marker.kind {
        ArrowKind::Triangle => Some(ArrowMarkerGeometry::Polygon(vec![
            tip,
            (base.0 + perp_x * half_w, base.1 + perp_y * half_w),
            (base.0 - perp_x * half_w, base.1 - perp_y * half_w),
        ])),
        ArrowKind::Diamond => {
            // A 4-point rhombus: tip -> right-mid -> base -> left-mid --
            // widest at the midpoint between tip and base, tapering back
            // to a single point at `base` (exactly why `inset_connector_
            // quad`'s own shortening matters for this kind: the line's
            // full-width stroke would otherwise poke out past this
            // narrow back point on both sides).
            let mid = (tip.0 - ux * marker_len * 0.5, tip.1 - uy * marker_len * 0.5);
            Some(ArrowMarkerGeometry::Polygon(vec![
                tip,
                (mid.0 + perp_x * half_w, mid.1 + perp_y * half_w),
                base,
                (mid.0 - perp_x * half_w, mid.1 - perp_y * half_w),
            ]))
        }
        ArrowKind::Oval => {
            // The bounding rectangle (major axis = `marker_len` along the
            // line's own direction, minor axis = the marker's own
            // resolved width) -- `RasterBackend::fill_quad_ellipse` fills
            // the ellipse inscribed in it, so `tip`/`base` themselves sit
            // exactly on the ellipse's own two major-axis vertices, same
            // "tip coincides with the true endpoint" property every other
            // kind here already has.
            let half_len = marker_len * 0.5;
            let center = (tip.0 - ux * half_len, tip.1 - uy * half_len);
            let tl = (
                center.0 - ux * half_len - perp_x * half_w,
                center.1 - uy * half_len - perp_y * half_w,
            );
            let tr = (
                center.0 - ux * half_len + perp_x * half_w,
                center.1 - uy * half_len + perp_y * half_w,
            );
            let bl = (
                center.0 + ux * half_len - perp_x * half_w,
                center.1 + uy * half_len - perp_y * half_w,
            );
            let br = (
                center.0 + ux * half_len + perp_x * half_w,
                center.1 + uy * half_len + perp_y * half_w,
            );
            Some(ArrowMarkerGeometry::Ellipse(QuadPath {
                corners: [tl, tr, br, bl],
            }))
        }
    }
}

/// Paint one resolved [`ArrowMarker`] at `tip` (oriented from `other_end`)
/// in `paint` -- [`arrow_marker_geometry`]'s own two possible shapes
/// dispatched to their matching [`RasterBackend`] primitive. A `None`
/// geometry (the same degenerate cases [`arrow_marker_geometry`]'s own
/// doc comment states) paints nothing, never a fallback shape.
fn paint_arrow_marker(
    backend: &mut TinySkiaBackend,
    tip: (f32, f32),
    other_end: (f32, f32),
    width_px: f32,
    marker: ArrowMarker,
    paint: Rgba8,
) {
    let Some(geometry) = arrow_marker_geometry(tip, other_end, width_px, marker) else {
        return;
    };
    match geometry {
        ArrowMarkerGeometry::Polygon(points) => backend.fill_polygon(&points, paint),
        ArrowMarkerGeometry::Ellipse(quad) => backend.fill_quad_ellipse(&quad, paint),
    }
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

    #[test]
    fn renders_a_valid_png_with_correct_dimensions() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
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
                &[], &[], &[], None, None, None, None, line_ends,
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
            &[], &[], &[], None, None, None, None, &line_ends,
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

    /// Shared harness for the [`LineEndMarkers`] tests below: same 200px
    /// horizontal connector shape [`line_ends_paints_a_triangle_arrowhead_
    /// only_at_the_marked_endpoint`] already uses (head at device (100,100),
    /// tail at (300,100)), rendered through this round's own new richest
    /// entry point with a caller-supplied `width_px` (via the stroke
    /// width in EMU) and `markers` list.
    fn render_marker_connector(
        head_px: (i64, i64),
        tail_px: (i64, i64),
        stroke_width_px: i64,
        markers: &[(ObjectId, LineEndMarkers)],
    ) -> crate::backend::ImagePaint {
        use crate::image::decode_png;
        let emu = xenon_layout::math::EMU_PER_PX_AT_SCALE_1;
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape(
                "cxn#1",
                (head_px.0 * emu, head_px.1 * emu),
                ((tail_px.0 - head_px.0) * emu, (tail_px.1 - head_px.1) * emu),
            )],
            notes: vec![],
        };
        let strokes = [(ObjectId::from_key("cxn#1"), Rgba8::BLACK)];
        let widths = [(ObjectId::from_key("cxn#1"), stroke_width_px * emu)];
        let bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_line_ends_shadows_soft_edges_and_line_end_markers(
            &resolved, &[], &[], &strokes, &widths, &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[],
            &[], &[], &[], None, None, &[], &[], &[], markers,
        )
        .expect("render succeeds");
        decode_png(&bytes).expect("valid PNG")
    }

    fn px_at(img: &crate::backend::ImagePaint, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        [
            img.premultiplied_rgba[i],
            img.premultiplied_rgba[i + 1],
            img.premultiplied_rgba[i + 2],
            img.premultiplied_rgba[i + 3],
        ]
    }

    const MARKER_BLACK: [u8; 4] = [0, 0, 0, 255];
    const MARKER_WHITE: [u8; 4] = [255, 255, 255, 255];

    /// [`ArrowKind::Triangle`] at [`ArrowSize::Medium`] on both axes through
    /// the new [`LineEndMarkers`] path must reproduce the pre-existing
    /// [`LineEndArrows`] single-fixed-size triangle byte for byte --
    /// [`arrow_size_multiple`]'s own doc comment states this as the reason
    /// `Medium` has no extra multiplier (`1.0`); this test is the actual
    /// proof, reusing [`line_ends_paints_a_triangle_arrowhead_only_at_the_
    /// marked_endpoint`]'s own sample point (288, 96), well inside the
    /// legacy triangle's own footprint.
    #[test]
    fn line_end_markers_triangle_medium_matches_the_legacy_line_ends_triangle() {
        use crate::backend::{ArrowKind, ArrowMarker, ArrowSize, LineEndMarkers};

        let legacy_line_ends = [(
            ObjectId::from_key("cxn#1"),
            LineEndArrows {
                head: false,
                tail: true,
            },
        )];
        let emu = xenon_layout::math::EMU_PER_PX_AT_SCALE_1;
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("cxn#1", (100 * emu, 100 * emu), (200 * emu, 0))],
            notes: vec![],
        };
        let strokes = [(ObjectId::from_key("cxn#1"), Rgba8::BLACK)];
        let widths = [(ObjectId::from_key("cxn#1"), 4 * emu)];
        let legacy_bytes = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image(
            &resolved, &[], &[], &strokes, &widths, &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[],
            &[], &[], &[], None, None, None, None, &legacy_line_ends,
        )
        .expect("legacy render succeeds");
        let legacy = crate::image::decode_png(&legacy_bytes).expect("valid PNG");

        let markers = [(
            ObjectId::from_key("cxn#1"),
            LineEndMarkers {
                head: None,
                tail: Some(ArrowMarker {
                    kind: ArrowKind::Triangle,
                    width: ArrowSize::Medium,
                    length: ArrowSize::Medium,
                }),
            },
        )];
        let richer = render_marker_connector((100, 100), (300, 100), 4, &markers);

        assert_eq!(
            legacy.premultiplied_rgba, richer.premultiplied_rgba,
            "ArrowKind::Triangle at Medium/Medium through the new richer path \
             must render byte-identical to the pre-existing LineEndArrows \
             triangle path"
        );
    }

    /// [`ArrowKind::Diamond`]'s own `length` axis ([`ArrowSize`]) scales the
    /// painted marker independently of its `width` axis: at a fixed
    /// [`ArrowSize::Medium`] width, `(280, 105)` -- 5px off the
    /// connector's own centerline, clear of the plain line stroke's own
    /// ±2px band so only the diamond's own fill (not the line itself)
    /// can paint it -- sits well inside a [`ArrowSize::Large`]-length
    /// diamond's own silhouette (independently hand-verified >1.5 device
    /// px from its nearest edge) but strictly outside a [`ArrowSize::
    /// Small`]-length diamond's own silhouette at the same point (that
    /// diamond's base sits at x=288, over 9px clear) -- proving the
    /// rendered extent actually grows with the declared `length` size,
    /// not just "some paint changed somewhere".
    #[test]
    fn line_end_markers_diamond_scales_by_length_size_independently_of_width() {
        use crate::backend::{ArrowKind, ArrowMarker, ArrowSize, LineEndMarkers};

        let marker_with_length = |length: ArrowSize| {
            [(
                ObjectId::from_key("cxn#1"),
                LineEndMarkers {
                    head: None,
                    tail: Some(ArrowMarker {
                        kind: ArrowKind::Diamond,
                        width: ArrowSize::Medium,
                        length,
                    }),
                },
            )]
        };
        let large_len = render_marker_connector(
            (100, 100),
            (300, 100),
            4,
            &marker_with_length(ArrowSize::Large),
        );
        let small_len = render_marker_connector(
            (100, 100),
            (300, 100),
            4,
            &marker_with_length(ArrowSize::Small),
        );

        assert_eq!(
            px_at(&large_len, 280, 105),
            MARKER_BLACK,
            "a Large-length diamond must reach this far back from the tip, \
             off the plain line's own stroke band"
        );
        assert_eq!(
            px_at(&small_len, 280, 105),
            MARKER_WHITE,
            "a Small-length diamond's own base sits at x=288 -- it must NOT \
             reach as far back as x=280, and this point is off the plain \
             line's own stroke band too"
        );
    }

    /// [`ArrowKind::Diamond`]'s own `width` axis scales independently of
    /// `length`: at a fixed [`ArrowSize::Medium`] length, `(290, 108)` (8px
    /// off the connector's own centerline, at the diamond's own widest
    /// cross-section) sits inside a [`ArrowSize::Large`]-width diamond's
    /// silhouette but outside a [`ArrowSize::Small`]-width diamond's own
    /// silhouette at the identical point -- the `w`/`len` independence
    /// `spec05.tex`'s own size grid framing states explicitly.
    #[test]
    fn line_end_markers_diamond_scales_by_width_size_independently_of_length() {
        use crate::backend::{ArrowKind, ArrowMarker, ArrowSize, LineEndMarkers};

        let marker_with_width = |width: ArrowSize| {
            [(
                ObjectId::from_key("cxn#1"),
                LineEndMarkers {
                    head: None,
                    tail: Some(ArrowMarker {
                        kind: ArrowKind::Diamond,
                        width,
                        length: ArrowSize::Medium,
                    }),
                },
            )]
        };
        let wide = render_marker_connector(
            (100, 100),
            (300, 100),
            4,
            &marker_with_width(ArrowSize::Large),
        );
        let narrow = render_marker_connector(
            (100, 100),
            (300, 100),
            4,
            &marker_with_width(ArrowSize::Small),
        );

        assert_eq!(
            px_at(&wide, 290, 108),
            MARKER_BLACK,
            "a Large-width diamond must reach 8px off the centerline at its \
             own widest cross-section"
        );
        assert_eq!(
            px_at(&narrow, 290, 108),
            MARKER_WHITE,
            "a Small-width diamond's own half-width there (5.4px) must NOT \
             reach 8px off the centerline"
        );
    }

    /// [`ArrowKind::Oval`] paints a genuinely different silhouette than
    /// [`ArrowKind::Diamond`] at the identical nominal size, not just a
    /// re-skinned triangle/diamond: both markers are inscribed in the
    /// *same* bounding parallelogram (`Large`/`Large`, tip at the
    /// connector's tail), but an ellipse inscribed in a rectangle always
    /// bulges outside the rhombus inscribed in the same rectangle except
    /// at the four shared vertices -- `(295, 108)` is one such point,
    /// independently hand-verified (both margins >1.5 device px from
    /// their respective nearest edge) to sit inside the ellipse's own
    /// curve but outside the rhombus's own straight edge.
    #[test]
    fn line_end_markers_oval_paints_a_distinct_silhouette_from_a_diamond_at_the_same_size() {
        use crate::backend::{ArrowKind, ArrowMarker, ArrowSize, LineEndMarkers};

        let marker_with_kind = |kind: ArrowKind| {
            [(
                ObjectId::from_key("cxn#1"),
                LineEndMarkers {
                    head: None,
                    tail: Some(ArrowMarker {
                        kind,
                        width: ArrowSize::Large,
                        length: ArrowSize::Large,
                    }),
                },
            )]
        };
        let oval = render_marker_connector(
            (100, 100),
            (300, 100),
            4,
            &marker_with_kind(ArrowKind::Oval),
        );
        let diamond = render_marker_connector(
            (100, 100),
            (300, 100),
            4,
            &marker_with_kind(ArrowKind::Diamond),
        );

        assert_eq!(
            px_at(&oval, 295, 108),
            MARKER_BLACK,
            "the ellipse inscribed in the marker's own bounding box must \
             reach this point, outside the inscribed rhombus"
        );
        assert_eq!(
            px_at(&diamond, 295, 108),
            MARKER_WHITE,
            "the rhombus (Diamond) must NOT reach this same point -- proves \
             Oval is a genuinely different silhouette, not just a bigger/\
             smaller Diamond"
        );
    }

    /// [`inset_connector_quad`]'s own line-shortening: a [`ArrowKind::
    /// Diamond`] marker tapers to a single point at its own base, so an
    /// *unshortened* line stroke underneath would poke out past the
    /// diamond's own narrow silhouette near that base, on both sides —
    /// `spec05.tex`'s own dash & arrowhead reference names exactly this
    /// failure mode. A 16px-wide stroke with a `Large`/`Large` diamond
    /// (base 128px behind the tip, at device x=172 on this test's own
    /// 250px-long connector) leaves `(176, 94)` — 4px past the base, 6px
    /// off centerline, independently hand-verified >1.7 device px clear
    /// of both the diamond's own edge and the original line's own edge —
    /// unpainted only because the line's own stroke is shortened to stop
    /// at the diamond's base; without that shortening the plain 16px-wide
    /// stroke would still cover this point on its way from head to tail.
    #[test]
    fn line_end_markers_insets_the_line_so_it_does_not_poke_through_a_diamonds_tapering_base() {
        use crate::backend::{ArrowKind, ArrowMarker, ArrowSize, LineEndMarkers};

        let markers = [(
            ObjectId::from_key("cxn#1"),
            LineEndMarkers {
                head: None,
                tail: Some(ArrowMarker {
                    kind: ArrowKind::Diamond,
                    width: ArrowSize::Large,
                    length: ArrowSize::Large,
                }),
            },
        )];
        let img = render_marker_connector((50, 100), (300, 100), 16, &markers);

        assert_eq!(
            px_at(&img, 176, 94),
            MARKER_WHITE,
            "the line's own stroke must be shortened to stop at the \
             diamond's own base (device x=172) -- this point, 4px past it \
             and clear of the diamond's own tapering edge, must stay \
             unpainted"
        );
        // Sanity: the *un-shortened* line's own stroke band (this exact
        // point, had the connector simply run straight through with no
        // marker at all) really would have painted here -- proves the
        // point above is a real assertion about the inset, not a spot
        // that was always unpainted regardless.
        let plain = render_marker_connector((50, 100), (300, 100), 16, &[]);
        assert_eq!(
            px_at(&plain, 176, 94),
            MARKER_BLACK,
            "sanity: a plain, unmarked 16px stroke over the same span does \
             paint this point -- confirms the marked render's own white \
             pixel above comes from the inset, not from this point being \
             outside any stroke's reach in the first place"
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
            shadow: None,
            highlight: None,
            source: None,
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
            // Six glyphs, not one: a single glyph's own modest advance
            // (~1 em) can coincidentally still overlap the rotated AABB's
            // own margin even under the old axis-aligned bug (`quad_px[0]`
            // itself sits exactly on the AABB's own corner) -- enough
            // glyphs that the *old* bug's own axis-aligned run of advances
            // travels well clear of the narrow rotated AABB is what
            // actually discriminates the two behaviors (confirmed via this
            // test's own sabotage-then-revert check, not assumed).
            glyphs: vec![glyph; 6],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph_at(small_sz_centipt)],
            shadow: None,
            highlight: None,
            source: None,
        };
        let large_run = GlyphRunPaint {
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
            glyphs: vec![glyph_at(large_sz_centipt)],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
        };
        let run_with = |shadow: Option<ShadowPaint>| GlyphRunPaint {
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
            shadow,
            highlight: None,
            source: None,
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
        };
        let run = GlyphRunPaint {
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
            glyphs: vec![glyph],
            shadow: Some(shadow),
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph_for(font_bytes.unwrap_or(font_test_data::AHEM))],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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

    /// [`GlyphRunPaint::highlight`] paints its colour behind the run and
    /// nowhere else, and the glyphs still sit on top of it: the same run
    /// with and without a highlight differs by pixels of exactly the
    /// highlight's colour, while its own black ink is all still there.
    #[test]
    fn glyph_run_highlight_paints_a_box_behind_the_glyphs_and_none_without_it() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px
            slide_h_emu: 1_905_000, // 200px
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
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
        let yellow = Rgba8 {
            r: 255,
            g: 255,
            b: 0,
            a: 255,
        };
        let run_with = |highlight: Option<Rgba8>| GlyphRunPaint {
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
            shadow: None,
            highlight,
            source: None,
        };
        // (pixels of exactly the highlight colour, pixels of pure black)
        let count = |png_bytes: &[u8]| -> (usize, usize) {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            let yellow = buf.chunks_exact(4).filter(|p| p[0] == 255 && p[1] == 255 && p[2] == 0).count();
            let black = buf.chunks_exact(4).filter(|p| p[0] == 0 && p[1] == 0 && p[2] == 0).count();
            (yellow, black)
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
        let (plain_yellow, plain_black) = count(&render_with(None));
        let (lit_yellow, lit_black) = count(&render_with(Some(yellow)));
        assert!(plain_black > 0, "sanity: the plain run must paint real ink");
        assert_eq!(plain_yellow, 0, "no highlight, no box");
        assert!(lit_yellow > 0, "the highlight must show round the glyph it is behind");
        assert_eq!(lit_black, plain_black, "the glyph is painted on the box, not under it");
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
            glyphs: vec![glyph],
            shadow: None,
            highlight: None,
            source: None,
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
                None, None,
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
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None,
                &[],
                &[(id, shadow)],
                &[],
                &[],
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
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    None,
                    None,
                    None, None,
                    &[],
                    shadows,
                    &[],
                    &[],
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
                    SCALE_FX_ONE,
                    Rgba8::WHITE,
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                    None,
                    None,
                    None, None,
                    &[],
                    &[],
                    soft_edges,
                    &[],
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
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None,
                &[],
                &[],
                &[(id, SoftEdgePaint { rad_emu })],
                &[],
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
                SCALE_FX_ONE,
                Rgba8::WHITE,
                &[],
                &[],
                &[],
                &[],
                &[],
                None,
                None,
                None, None,
                &[],
                &[],
                soft_edges,
                &[],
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
        let resolved = ResolvedScene {
            slide_w_emu: 76_200, // 8px
            slide_h_emu: 76_200, // 8px
            shapes: vec![],
            notes: vec![],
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
                Some(&red_corner_2x2_png()),
                tile,
                None, None,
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

    /// **Deliberately inverted** from its previous self (`bytes_matching_
    /// no_recognized_format_still_paint_nothing`), which pinned exactly
    /// the behavior SPEC-17's raster-class row calls a violation: an
    /// unrecognized `images` entry used to render byte-identical to no
    /// entry at all, and that "silently indistinguishable from absent"
    /// outcome is what RN-REQ-1b's "bounded placeholder w/ correct rect +
    /// label" promise (spec17.tex's own asset-class table row for
    /// "Raster images", spec05.tex's `ImagePoster` node) rules out. Now:
    /// bytes that are *not* PNG, JPEG, GIF, WMF-decodable, or a
    /// recognized EMF/WMF signature (a BMP/TIFF/WebP sub-format, a
    /// truncated/corrupt file, plain garbage) must paint
    /// `crate::placeholder::unrecognized_raster_placeholder`'s generic
    /// tile — bounded by the shape's own quad, structured (not a flat
    /// accidental-looking fill), and *distinct from the metafile hatch*
    /// (the old test's own "must never be treated as a recognized-but-
    /// undecodable metafile" concern, still honored: the two placeholder
    /// classes stay tellably different, they just both paint now).
    #[test]
    fn bytes_matching_no_recognized_format_paint_the_generic_bounded_placeholder() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
        };
        // A plausible-looking but unrecognized blob: a BMP-style "BM"
        // prefix (still out of MEDIA-REQ-1's decode scope) plus filler --
        // sanity-checked below to genuinely not match any recognized
        // format at all, so this test cannot pass by accident.
        let bmp_like: Vec<u8> = b"BM".iter().chain([0u8; 32].iter()).copied().collect();
        assert!(crate::image::decode_png(&bmp_like).is_none());
        assert!(crate::image::decode_jpeg(&bmp_like).is_none());
        assert!(crate::image::decode_gif(&bmp_like).is_none());
        assert!(crate::wmf::decode_wmf(&bmp_like).is_none());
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
        assert_ne!(
            with, without,
            "an unrecognized images entry must now paint the bounded generic \
             placeholder -- never render byte-identical to having no image \
             authored at all (the pre-RN-REQ-1b poster-honesty gap)"
        );
        // Structured, not flat: at least two distinct interior colors
        // along a scanline, the same MEDIA-REQ-3 bit-stable-structured-
        // placeholder assertion the EMF/WMF render tests already make.
        let decode = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let (w, h) = (reader.info().width, reader.info().height);
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            (w, h, buf)
        };
        let (w, h, with_buf) = decode(&with);
        let with_colors = distinct_interior_colors(w, h, &with_buf, 4);
        assert!(
            with_colors.len() >= 2,
            "the generic placeholder must be a genuinely structured tile \
             (at least two distinct colors along one interior scanline), \
             not a flat fill: {with_colors:?}"
        );
        // Distinct class, distinct tile: the same scene given real EMF
        // bytes (the metafile placeholder path) must NOT render the same
        // frame -- unrecognized-raster and metafile placeholders must
        // stay tellably different in real output, not just in unit-level
        // tile buffers.
        let with_emf =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, build_minimal_emf(), ImageCrop::NONE)],
            )
            .expect("renders with an EMF-backed images entry");
        assert_ne!(
            with, with_emf,
            "the generic raster tile and the metafile hatch must render \
             visibly different frames for the same shape"
        );
    }

    /// [`classify_image_bytes`]'s own consistency proof: for every one of
    /// the byte samples this file's own render-level tests already use
    /// (real PNG-shaped bytes via [`crate::image::decode_png`] behavior,
    /// the real minimal EMF, the real WMF prefix, and the unrecognized
    /// BMP-like blob above), the classification must agree with what
    /// [`decode_paintable_image`] actually does with the identical bytes
    /// -- every class paints *something* now, so agreement means the
    /// classification names the right *kind* of paint: the `Metafile` and
    /// `Unrecognized` arms specifically must match
    /// [`decode_paintable_image`]'s own output pixel-for-pixel against
    /// their own respective placeholder tiles (proving each really is
    /// that placeholder path, not merely "some paint"). This is the
    /// drift guard [`classify_image_bytes`]'s own doc comment promises
    /// rather than merely asserts.
    ///
    /// **Deliberately updated when `decode_paintable_image` gained its
    /// unconditional generic-placeholder arm** (SPEC-17's raster-class
    /// row, RN-REQ-1b): the `Unrecognized` arm's old assertion here was
    /// `decode_paintable_image(..).is_none()` -- "nothing paints" -- and
    /// that behavior is exactly what that arm's landing removed on
    /// purpose. The arm now asserts the generic
    /// [`crate::placeholder::unrecognized_raster_placeholder`] tile
    /// paints, and (because three deterministic tiles now exist) that it
    /// is NOT either sibling placeholder's pixels.
    #[test]
    fn classify_image_bytes_agrees_with_decode_paintable_image_on_every_arm() {
        // A real, valid PNG (round-tripped through this crate's own
        // encoder further up this same test module) -- must classify
        // `Decoded`, and `decode_paintable_image` must return real
        // decoded pixels (not any placeholder tile).
        let real_png = {
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("header");
            writer.write_image_data(&[10u8; 2 * 2 * 4]).expect("data");
            drop(writer);
            out
        };
        assert_eq!(classify_image_bytes(&real_png), ImageBytesClass::Decoded);
        // Empty font bytes deliberately: this test proves classification
        // agreement, not label rendering, so `&[]` lets shaping fail and
        // both placeholder fallbacks degrade to their plain, label-less
        // tiles this test compares against below (see
        // `paint_label_over_tile`'s own doc comment for that graceful
        // degradation path).
        let no_font_bytes: &[u8] = &[];
        let decoded = decode_paintable_image(&real_png, ImageCrop::NONE, no_font_bytes);
        assert_ne!(
            decoded.premultiplied_rgba,
            crate::placeholder::metafile_placeholder().premultiplied_rgba,
            "a real decode must not accidentally equal the metafile tile"
        );
        assert_ne!(
            decoded.premultiplied_rgba,
            crate::placeholder::unrecognized_raster_placeholder().premultiplied_rgba,
            "a real decode must not accidentally equal the generic raster tile"
        );

        // A real, structurally self-consistent EMF -- must classify
        // `Metafile(Emf)`, and `decode_paintable_image` must return
        // exactly `metafile_placeholder()`'s own pixels.
        let emf_bytes = build_minimal_emf();
        assert_eq!(
            classify_image_bytes(&emf_bytes),
            ImageBytesClass::Metafile(crate::placeholder::MetafileKind::Emf)
        );
        assert_eq!(
            decode_paintable_image(&emf_bytes, ImageCrop::NONE, no_font_bytes).premultiplied_rgba,
            crate::placeholder::metafile_placeholder().premultiplied_rgba
        );

        // A real bare-WMF header prefix -- must classify `Metafile(Wmf)`,
        // same placeholder-pixel proof as the EMF arm above.
        let wmf_bytes = REAL_BARE_WMF_PREFIX.to_vec();
        assert_eq!(
            classify_image_bytes(&wmf_bytes),
            ImageBytesClass::Metafile(crate::placeholder::MetafileKind::Wmf)
        );
        assert_eq!(
            decode_paintable_image(&wmf_bytes, ImageCrop::NONE, no_font_bytes).premultiplied_rgba,
            crate::placeholder::metafile_placeholder().premultiplied_rgba
        );

        // The unrecognized BMP-like blob -- must classify `Unrecognized`,
        // and `decode_paintable_image` must return exactly the generic
        // `unrecognized_raster_placeholder()` tile: never nothing (the
        // pre-RN-REQ-1b behavior this test used to pin), and never either
        // *recognized* class's own tile.
        let bmp_like: Vec<u8> = b"BM".iter().chain([0u8; 32].iter()).copied().collect();
        assert_eq!(
            classify_image_bytes(&bmp_like),
            ImageBytesClass::Unrecognized
        );
        let generic = decode_paintable_image(&bmp_like, ImageCrop::NONE, no_font_bytes);
        assert_eq!(
            generic.premultiplied_rgba,
            crate::placeholder::unrecognized_raster_placeholder().premultiplied_rgba
        );
        assert_ne!(
            generic.premultiplied_rgba,
            crate::placeholder::metafile_placeholder().premultiplied_rgba,
            "the generic tile must stay visually distinct from the metafile hatch"
        );
        assert_ne!(
            generic.premultiplied_rgba,
            crate::placeholder::ole_object_placeholder().premultiplied_rgba,
            "the generic tile must stay visually distinct from the OLE grid"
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

    /// The mechanism-preserving case a real WMF-format legacy OLE preview
    /// exercises (`Test_Examples/pptx/poi_45541_Footer.pptx` slide8's own
    /// `ppt/media/image2.wmf`, reached through its own `vmlDrawing2.vml`):
    /// an `ole_placeholders` id whose own `images` entry is real WMF
    /// bytes (not PNG/JPEG/GIF) must reach [`crate::placeholder::
    /// metafile_placeholder`]'s hatch — the identical fallback an
    /// ordinary, non-OLE `p:pic` with the same bytes already reaches —
    /// never [`crate::placeholder::ole_object_placeholder`]'s own grid.
    /// [`decode_recognized_image`]'s own doc comment states this
    /// precedence as its whole reason for existing; this pins it as an
    /// observable property of the real public entry point, byte-for-byte,
    /// not just that one internal function's own contract.
    #[test]
    fn ole_placeholder_id_with_a_wmf_backed_images_entry_paints_the_metafile_hatch_not_the_ole_grid(
    ) {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
        };
        let wmf_bytes = REAL_BARE_WMF_PREFIX.to_vec();

        let ole_with_wmf = render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_and_ole_placeholders(
            &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
            &[(id, wmf_bytes.clone(), ImageCrop::NONE)], &[id],
        )
        .expect("renders an OLE-placeholder id with a WMF-backed images entry");
        let plain_shape_with_wmf =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_and_images(
                &resolved, &[], &[], &[], &[], &[], SCALE_FX_ONE, Rgba8::WHITE, &[], &[], &[],
                &[(id, wmf_bytes, ImageCrop::NONE)],
            )
            .expect("renders an ordinary (non-OLE) shape with the identical WMF-backed images entry");

        assert_eq!(
            ole_with_wmf, plain_shape_with_wmf,
            "an OLE-placeholder id with a WMF-backed images entry must \
             render byte-identical output to an ordinary shape given the \
             identical entry -- both must reach the same metafile-hatch \
             fallback, never some OLE-specific alternative"
        );
    }

    /// The regression guard: an `ole_placeholders` id whose own `images`
    /// entry is present but undecodable by every recognized format (not
    /// PNG/JPEG/GIF, and not a recognized EMF/WMF signature either) must
    /// still fall back to [`crate::placeholder::ole_object_placeholder`]'s
    /// grid tile, byte-identical to having no `images` entry for that id
    /// at all — proving [`decode_recognized_image`]'s own `None` case
    /// (not just its `Some` case) is wired correctly into the OLE
    /// branch's own fallback, never silently left blank. Survived the
    /// generic unrecognized-raster tile's landing **on purpose**: the OLE
    /// branch deliberately calls the recognized-paths-only helper rather
    /// than [`decode_paintable_image`], precisely so an OLE frame's own
    /// unrecognizable preview keeps its own class's grid tile instead of
    /// borrowing the raster class's checkerboard (see that branch's own
    /// comment for the SPEC-17 asset-class-table grounding) — had the
    /// final generic arm been added to the shared dispatch both callers
    /// use, this test is exactly the one that would have caught it.
    #[test]
    fn ole_placeholder_id_with_an_undecodable_images_entry_still_falls_back_to_the_grid() {
        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 381_000,
            slide_h_emu: 381_000,
            shapes: vec![shape("a#1", (0, 0), (381_000, 381_000))],
            notes: vec![],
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
}
