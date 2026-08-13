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

use xenon_layout::math::{emu_to_px_scaled, EMU_PER_PX_AT_SCALE_1, SCALE_FX_ONE};
use xenon_layout::scene::{ObjectId, ResolvedScene, ResolvedShape};

use crate::backend::{
    BgTileInfo, GlyphRunPaint, ImageCrop, ImagePaint, LinearGradient, QuadPath, RasterBackend,
    RectPath, Rgba8, RgbaBuf, ShadowPaint, StrokeStyle, TextDecoration, TinySkiaBackend,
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
/// from "not decoded" to "decoded" for **PNG**, then **JPEG**,
/// `docs/decisions/media-intake-001-png-raster-decode.md` and
/// `docs/decisions/media-intake-002-jpeg-raster-decode.md`) painted
/// **before** that shape's own fill/stroke/text (RN-REQ-17: a picture's
/// own image content sits where a shape's `fill` would, with its own
/// stroke — a border — painted on top, same relative order fill-then-
/// stroke already established; in practice a `p:pic` never has a `fills`/
/// `gradients` entry of its own, so this ordering choice rarely has
/// anything to actually layer against). `images` entries are each shape's
/// own **raw, still-encoded** bytes; this function tries
/// `crate::image::decode_png` first and, only if that returns `None`,
/// falls back to `crate::image::decode_jpeg` on the same raw bytes
/// (decoded here, at paint time, per shape — the same "resolve bytes
/// upstream, decode/paint at this layer" split `glyph_runs`/
/// `font_bytes` already establish for glyph outlines) — no format
/// sniffing/magic-byte detection for the PNG/JPEG attempts themselves,
/// just "try PNG, then try JPEG," the exact dispatch shape
/// `media-intake-002-jpeg-raster-decode.md`'s own "Not yet wired"
/// section named as that round's concrete choice.
///
/// **SPEC-17 MEDIA-REQ-3 (added this round)**: if *both* PNG and JPEG
/// decode fail, the same raw bytes are checked against
/// [`crate::placeholder::sniff_metafile`] — a small, fixed, bounded
/// header read (never a decode attempt) recognizing the EMF/WMF
/// container signatures. When recognized, [`crate::placeholder::
/// metafile_placeholder`]'s deterministic hatch paints instead of
/// nothing, closing the "poster honesty" gap MEDIA-REQ-3 names: before
/// this addition, an EMF/WMF-backed `p:pic` was byte-for-byte
/// indistinguishable, in the rendered output, from a `p:pic` with no
/// resolvable image at all — both painted a fully blank interior. Any
/// other still-genuinely-unrecognized bytes (a truncated file, a GIF/
/// BMP/TIFF/WebP raster sub-format not yet promoted past MEDIA-REQ-1's
/// "not decoded" posture, or anything else) fall through exactly as
/// before: nothing painted, never a panic, never a fabricated
/// placeholder for a format this function does not actually recognize.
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
    shadows: &[(ObjectId, ShadowPaint)],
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
    // too many tiles), in which case this still runs the pre-existing
    // full-canvas stretch below — `fill_quad_image`'s own full-canvas-quad
    // affine map is exactly ECMA-376's "stretch to fill" background
    // semantics (`a:stretch/a:fillRect`).
    if let Some(bg_bytes) = background_image {
        if let Some(image) = crate::image::decode_png(bg_bytes)
            .or_else(|| crate::image::decode_jpeg(bg_bytes))
        {
            let tiled = background_tile
                .is_some_and(|tile| paint_tiled_background(&mut backend, w, h, &image, tile, scale_fx));
            if !tiled {
                #[allow(clippy::cast_precision_loss)]
                let (w_f32, h_f32) = (w as f32, h as f32);
                let full_canvas = QuadPath {
                    corners: [(0.0, 0.0), (w_f32, 0.0), (w_f32, h_f32), (0.0, h_f32)],
                };
                backend.fill_quad_image(&full_canvas, &image);
            }
        }
    }
    for node in paint_order(&scene) {
        let SceneNode::Path {
            quad_px, src, kind, ..
        } = node
        else {
            continue; // no other node kind is ever built in this slice
        };
        // `device_quad_f32`, not the bare `quad_f32`: identical integer
        // corners for every ordinary shape, sub-pixel placement only for a
        // shape at most one device pixel thin on an axis (a table grid
        // rule) — see that function's own measured account.
        let Some(corners) = device_quad_f32(quad_px, src, scale_fx) else {
            continue; // degenerate/out-of-range coordinates
        };
        let quad = QuadPath { corners };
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
        if ole_placeholders.contains(&src.id) {
            backend.fill_quad_image(&quad, &crate::placeholder::ole_object_placeholder());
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
        // Painted before fill/stroke (a picture's own image content sits
        // where a shape's `fill` would; its own stroke, if any, is still
        // a border painted on top by the `match kind` block below) —
        // decoded here, per shape, from the shape's own raw bytes (see
        // this function's own sibling entry point's doc comment for why
        // decode happens at this layer, not upstream). Tries PNG first,
        // then, only on PNG failure, JPEG on the same raw bytes — no
        // format sniffing/magic-byte detection for either of those two,
        // just the two decoders in sequence (`media-intake-002-jpeg-
        // raster-decode.md`'s own named dispatch choice). Only if *both*
        // fail does a third, distinct check run: SPEC-17 MEDIA-REQ-3's
        // metafile placeholder (see this function's own sibling entry
        // point's doc comment for the full account) — a recognized EMF/
        // WMF signature paints the fixed deterministic hatch instead of
        // leaving the shape blank; anything still unrecognized falls
        // through to `None`, painting nothing, exactly as before this
        // addition. `image` then gates `fill`/`gradient` below out
        // entirely wherever it is `Some`: today a shape's `images`/
        // `fills`/`gradients` entries never actually coexist in practice
        // (`xenon-core::theme`'s own fill/gradient collectors explicitly
        // skip `ShapeNode::Picture`, and gate a direct `a:blipFill` shape
        // out of fill/gradient resolution too), but that is an invariant
        // enforced in a *different crate*, not by this function's own
        // logic — this explicit skip makes "an image (real or
        // placeholder), if resolved, always wins over a fill/gradient
        // for the same shape" a real property of this code, not merely
        // an accident of what today's only caller happens to ever
        // supply. Decoded once, painted per-`PathKind` arm below (not
        // eagerly here) so `PathKind::Ellipse` can route to
        // [`RasterBackend::fill_quad_ellipse_image`] instead of the
        // always-rectangular [`RasterBackend::fill_quad_image`] every
        // other kind still uses (`fill_quad_image`'s own doc comment
        // names this as the one PathKind that gets a real clip).
        let image = images
            .iter()
            .find(|(id, _, _)| *id == src.id)
            .and_then(|(_, raw_bytes, crop)| {
                // `a:srcRect` only ever describes a real decoded image's
                // own bounds -- applied to the two real-decode arms, never
                // to the synthetic metafile hatch fallback (see that
                // placeholder's own doc comment: it is never cropped).
                crate::image::decode_png(raw_bytes)
                    .or_else(|| crate::image::decode_jpeg(raw_bytes))
                    .map(|mut img| {
                        img.crop = *crop;
                        img
                    })
                    .or_else(|| {
                        crate::placeholder::sniff_metafile(raw_bytes)
                            .map(|_kind| crate::placeholder::metafile_placeholder())
                    })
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
        //
        // `PathKind::Line` is excluded outright rather than by the
        // fill/image test: it is the one kind that bounds no region at
        // all (see `PathKind::Line`'s own doc comment), so it is the
        // same "an unfilled outline-only shape must not show a shadow
        // through its own transparent interior" case this gate already
        // describes, in its most absolute form -- there is no interior.
        // Relying on `fill.is_some()` alone would leave a connector that
        // happened to resolve some inherited fill casting a rectangular
        // shadow behind a bare line.
        if let Some((_, shadow)) = shadows.iter().find(|(id, _)| *id == src.id) {
            if *kind != PathKind::Line
                && (image.is_some() || gradient.is_some() || fill.is_some())
            {
                paint_outer_shadow(&mut backend, &quad, *kind, shadow, scale_fx);
            }
        }
        match kind {
            PathKind::Rect => {
                // The true (possibly rotated/flipped) quad, not the AABB
                // (RN-REQ-16): a shape with no rotation anywhere in its
                // ancestor chain has quad_px == rect_px's four corners,
                // so this renders identically to the old rect path in
                // that (common) case and correctly slanted otherwise.
                if let Some(image) = &image {
                    backend.fill_quad_image(&quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_gradient(&quad, gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad(&quad, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad(&quad, stroke, width_px, style);
                }
            }
            PathKind::Ellipse => {
                // The ellipse inscribed in quad's true parallelogram
                // (RN-REQ-16 extended to this preset) — an unrotated
                // shape's quad equals its AABB corners, so this renders
                // identically to the old bounding-box-only ellipse path
                // in that (common) case and correctly slanted otherwise.
                if let Some(image) = &image {
                    backend.fill_quad_ellipse_image(&quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_ellipse_gradient(&quad, gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_ellipse(&quad, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_ellipse(&quad, stroke, width_px, style);
                }
            }
            PathKind::RoundRect { adj } => {
                // Curved-edge geometry, so this preset gets its own
                // backend entry points rather than the shared polygon
                // ones — see `PathKind::RoundRect`'s own doc comment for
                // why a vertex list cannot express it. Same
                // image-is-unclipped scope limit as the polygon arm below
                // (only `Ellipse` clips an image to its own outline so
                // far); `adj` is clamped inside the backend, not here.
                if let Some(image) = &image {
                    backend.fill_quad_image(&quad, image);
                } else if let Some(gradient) = gradient {
                    backend.fill_quad_round_rect_gradient(&quad, *adj, gradient);
                } else if let Some(fill) = fill {
                    backend.fill_quad_round_rect(&quad, *adj, fill);
                }
                if let Some(stroke) = stroke {
                    backend.stroke_quad_round_rect(&quad, *adj, stroke, width_px, style);
                }
            }
            PathKind::Line => {
                // The one preset with no interior: a single open segment
                // (`PathKind::Line`'s own doc comment). Every interior
                // paint is skipped *structurally* -- there is no
                // `fill_quad_line` to call even if a fill, gradient or
                // image resolved for this shape, which for a `p:cxnSp`
                // they generally do not. Only the stroke is painted, and
                // `a:ln`'s own resolved colour/width/style reach it
                // unchanged, exactly as for every other kind.
                if let Some(stroke) = stroke {
                    backend.stroke_quad_line(&quad, stroke, width_px, style);
                }
            }
            PathKind::Hexagon { .. }
            | PathKind::Star5
            | PathKind::Diamond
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
            | PathKind::FlowChartCollate
            | PathKind::Pentagon => {
                // The straight-edge polygon inscribed in `quad`'s true
                // parallelogram (RN-REQ-16 extended to these presets the
                // same way it already covers `Ellipse`).
                //
                // Resolved through `polygon_points_in_quad` rather than
                // `polygon_points` so `Hexagon`, whose vertices depend on
                // the shape's own aspect ratio, gets its real outline
                // instead of one correct at a single aspect ratio (see
                // `PathKind::Hexagon`). `w`/`h` are the quad's own device-
                // space edge lengths — rotation preserves lengths, so
                // these are the shape's true un-rotated side lengths —
                // the identical recovery `quad_round_rect_path` already
                // performs internally for `roundRect`'s radius. Every
                // other kind in this arm ignores them and returns its
                // fixed `&'static` list unchanged.
                //
                // `None` is unreachable for these kinds at a non-
                // degenerate quad (the `None`-returning kinds all have
                // their own arms above), and degrades to painting nothing
                // rather than panicking if a degenerate quad makes it so.
                let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
                let (qw, qh) = (
                    (trx - tlx).hypot(try_ - tly),
                    (blx - tlx).hypot(bly - tly),
                );
                let mut scratch = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
                let points = kind
                    .polygon_points_in_quad(qw, qh, &mut scratch)
                    .unwrap_or(&[]);
                if let Some(image) = &image {
                    // Full rectangular quad, not clipped to the polygon —
                    // `fill_quad_image`'s own doc comment names this scope
                    // limit; only `Ellipse` gets a real clip so far.
                    backend.fill_quad_image(&quad, image);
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
///
/// **Second caller, same reasoning at a much larger scale**:
/// [`paint_glyph_run`]'s own text metrics (`ppem`, each glyph's advance
/// and offset, the line's start/top offsets) all convert through here
/// too — see that function's own doc comment for the measured
/// PowerPoint-reference evidence. The distinction this function draws is
/// not "shadows are special" but "a quantity whose *true* value is
/// routinely fractional must not be rounded to a whole device pixel
/// before it is composed with other quantities". `emu_to_px_scaled`
/// remains correct — and remains what this module still uses — for the
/// quantities that genuinely are whole pixels: the output canvas's own
/// width/height ([`px_dimension`]) and the integer device-pixel scene
/// graph's own corner coordinates.
///
/// **Determinism (DET-REQ-3)**: one `f64` multiply, one `f64` divide and
/// one `as f32` narrowing. All three are IEEE-754 operations whose
/// results are exactly specified by the standard and reproduced bit-for-
/// bit by every target this engine builds for; Rust performs no
/// reassociation and links no platform math library for them. This
/// function is as deterministic as the integer path beside it.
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
/// **Disclosed v1 scope**: axis-aligned quads only (a rotated shape
/// paints no shadow at all rather than a wrong one — the inflate below is
/// an axis-aligned AABB operation); every polygon [`PathKind`] paints
/// rectangular rings (its AABB's shadow), only `Ellipse` gets true
/// elliptical rings; corner falloff is L∞ (square-cornered) rather than a
/// true 2D gaussian's rounded isolines — invisible at real themes' ~4px
/// blur radii. `blurRad = 0` degrades to the exact hard-edged offset
/// silhouette at full peak alpha (one quad, no rings).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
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
    let xs = [
        quad.corners[0].0,
        quad.corners[1].0,
        quad.corners[2].0,
        quad.corners[3].0,
    ];
    let ys = [
        quad.corners[0].1,
        quad.corners[1].1,
        quad.corners[2].1,
        quad.corners[3].1,
    ];
    let (min_x, max_x) = (
        xs.iter().copied().fold(f32::INFINITY, f32::min),
        xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    let (min_y, max_y) = (
        ys.iter().copied().fold(f32::INFINITY, f32::min),
        ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    );
    // Axis-aligned check (every corner sits on the AABB's own corners,
    // any winding/flip): the disclosed v1 scope — a rotated quad skips
    // the shadow entirely rather than painting its AABB's shadow, which
    // would hang visibly off the true silhouette.
    let on_aabb = |&(x, y): &(f32, f32)| (x == min_x || x == max_x) && (y == min_y || y == max_y);
    if !quad.corners.iter().all(on_aabb) || !(min_x < max_x && min_y < max_y) {
        return;
    }
    let dx = emu_to_px_subpixel(shadow.dx_emu, scale_fx);
    let dy = emu_to_px_subpixel(shadow.dy_emu, scale_fx);
    let blur_px = emu_to_px_subpixel(shadow.blur_emu, scale_fx);
    let ring = |inflate: f32| QuadPath {
        corners: [
            (min_x + dx - inflate, min_y + dy - inflate),
            (max_x + dx + inflate, min_y + dy - inflate),
            (max_x + dx + inflate, max_y + dy + inflate),
            (min_x + dx - inflate, max_y + dy + inflate),
        ],
    };
    let fill_ring = |backend: &mut TinySkiaBackend, ring_quad: &QuadPath, paint: Rgba8| {
        // Rect rings for every polygon kind (v1 scope, see the doc
        // comment); only a true ellipse gets elliptical rings.
        if kind == PathKind::Ellipse {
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
        if max_x - min_x + 2.0 * inflate <= 0.0 || max_y - min_y + 2.0 * inflate <= 0.0 {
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
    if cols <= 0 || rows <= 0 || i128::from(cols) * i128::from(rows) > i128::from(MAX_BACKGROUND_TILES)
    {
        return false;
    }

    #[allow(clippy::cast_precision_loss)]
    let (tile_w_f32, tile_h_f32) = (tile_w_px as f32, tile_h_px as f32);
    for row in 0..rows {
        for col in 0..cols {
            #[allow(clippy::cast_precision_loss)]
            let (x0, y0) = ((start_x + col * tile_w_px) as f32, (start_y + row * tile_h_px) as f32);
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
        &[],
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image`]'s
/// sibling with one further capability layered on top: **`shadows`**
/// (`a:outerShdw` — direct `p:spPr/a:effectLst`, or the theme's
/// `a:effectStyleLst` entry a shape's `p:style/a:effectRef` points at,
/// resolved by `xenon_core::theme::resolve_slide_shadows`): a shape whose
/// `ObjectId` has an entry paints a soft outer drop shadow behind itself
/// ([`paint_outer_shadow`]'s onion-skin ring approximation of the
/// gaussian falloff — see that function's own doc comment for the
/// measured-against-PowerPoint accuracy account and the disclosed v1
/// scope: axis-aligned quads only, rect rings for every polygon kind,
/// true ellipse rings for `PathKind::Ellipse`). `shadows = &[]` is
/// behavior-identical to
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_and_background_image`],
/// which is kept unchanged alongside this pair for its own existing
/// callers — same coexistence every previous richest-entry-point
/// extension in this module followed.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_and_shadows(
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
    shadows: &[(ObjectId, ShadowPaint)],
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
        shadows,
    )?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

/// The direct JPEG sibling of
/// [`render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_and_shadows`]
/// — identical parameters and paint pipeline, diverging only at the final
/// [`encode_jpeg`] call, same relationship every other PNG/JPEG pair in
/// this module already has.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_jpeg_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_and_shadows(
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
    shadows: &[(ObjectId, ShadowPaint)],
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
        shadows,
    )?;
    encode_jpeg(buf.width, buf.height, &buf.pixels)
}

/// Sub-pixel units per device pixel for [`fresh_baseline_subpx`] — a
/// power of two so the `as f32 / BASELINE_SUBPX` at the one consuming
/// call site is an *exact* IEEE-754 division (an exponent decrement, no
/// mantissa rounding), keeping the painted baseline bit-identical across
/// runs and platforms (RN-REQ-2's byte-identical-output requirement).
/// 64 (1/64 px ≈ 0.016 px) is far finer than the ~0.1px accuracy the
/// first-baseline model itself was measured to, so the grid contributes
/// no error of its own; nothing here relies on that exact value.
const BASELINE_SUBPX: i64 = 64;

/// A line's own *fresh* baseline, in 1/[`BASELINE_SUBPX`] device pixels —
/// the one place this crate converts the baseline's EMU quantity into a
/// device position.
///
/// **One EMU quantity, one rounding.** A baseline is `(line_index + 1) *
/// sz_emu + line_top_offset_emu`. That exact expression is what
/// `xenon_core::render::build_glyph_runs` builds
/// [`GlyphRunPaint::line_top_offset_emu`] *against* (its own
/// vertical-origin pass folds `a:bodyPr@tIns`, the font's own
/// first-baseline `OS/2.usWinAscent` correction, `a:spcBef`/`a:spcAft`
/// paragraph gaps and `a:lnSpc`'s own per-line delta into that single EMU
/// number), and it is the same expression that function's own bullet pass
/// solves *backwards* to land an `a:buChar` glyph on the identical
/// baseline as the text it marks. So it crosses the EMU-to-device
/// boundary through exactly one `xenon_layout::math::round_emu` call —
/// ARCH-REQ-18's one-rounding-site rule applied to the quantity as a
/// whole, not to each half separately.
///
/// **Two measured errors this replaced.** Both were found by diffing this
/// engine's own renders against real PowerPoint PNG exports of this
/// repo's fidelity corpus, so both numbers below are observations, not
/// derivations. The previous expression was `line_number * ppem +
/// emu_to_px_scaled(line_top_offset_emu, scale_fx)`:
///
/// 1. *Two independent roundings, added.* Rounding is not additive — two
///    halves that each round the same way sum their biases, and once that
///    sum passes half a pixel the total lands a full row off. On
///    `gslides_001_minimal_outline_3sl.pptx` slide 1 (a plain 32pt text
///    box, default `a:bodyPr@tIns`, Carlito's 1950/2048 `usWinAscent`):
///    `sz_emu = 406_400` rounds 42.667 -> 43 (+0.333) and
///    `line_top_offset_emu = 26_274` rounds 2.758 -> 3 (+0.242), so the
///    halves summed to 46 where the whole rounds to 45 — every glyph on
///    that line painted a full pixel low.
///
/// 2. *Snapping to a whole device row at all.* PowerPoint does not. Its
///    own exported baselines, recovered by sub-pixel registration against
///    this engine's renders, sit at fractional device positions that
///    track the unrounded `box_y + tIns + winAscent * size` model to
///    within 0.02–0.13 px across every text box in the four fixtures this
///    was measured on (`gslides_001_minimal_outline_3sl`,
///    `gslides_006_long_outline_50sl`, `gslides_007_multi_layout_6sl`,
///    `gslides_002_text_heavy_4sl`). The model was therefore already
///    right; rounding its result to an integer row was throwing away up
///    to half a pixel of it. `gslides_007_multi_layout_6sl.pptx` slide 2
///    is the clearest case: model 122.503, PowerPoint 122.38, and an
///    integer snap is forced to answer 123 — half a pixel of pure
///    quantisation error on a value that was correct to a tenth.
///
/// Returning sub-pixel units rather than a rounded row is what lets the
/// caller keep that accuracy; the value is consumed as `as f32 /
/// BASELINE_SUBPX`, an exact division (see that constant's own doc
/// comment). Pinned by [`tests::
/// fresh_baseline_rounds_the_whole_emu_quantity_once_not_each_half_separately`]
/// and [`tests::fresh_baseline_resolves_below_a_whole_device_pixel`].
///
/// `line_index + 1` saturates rather than wrapping, and the EMU multiply/
/// add saturate too, for the same REL-REQ-5 reason [`paint_glyph_run`]'s
/// own doc comment gives for the original `saturating_add`: a `u32::MAX`
/// line index is not producible by any caller this engine ships, but a
/// bare `+`/`*` would panic in debug and wrap in release. The conversion
/// itself widens to `i128` first, so even a saturated EMU input converts
/// without overflow.
fn fresh_baseline_subpx(
    line_index: u32,
    sz_emu: i64,
    line_top_offset_emu: i64,
    scale_fx: i64,
) -> i64 {
    let line_number = i64::from(line_index).saturating_add(1);
    let baseline_emu = line_number
        .saturating_mul(sz_emu)
        .saturating_add(line_top_offset_emu);
    // Structurally [`emu_to_px_scaled`]'s own `round_emu(emu * scale_fx,
    // 9525 * SCALE_FX_ONE)` with `BASELINE_SUBPX` folded into the
    // numerator: the same single rounding site, the same call, just
    // landing on a finer grid. Written here rather than added to
    // `xenon_layout::math` as a general `emu_to_subpx_scaled` because
    // only this one quantity is *measured* to need sub-pixel resolution
    // today -- a new cross-crate public API would be a wider claim than
    // the evidence above supports.
    xenon_layout::math::round_emu(
        i128::from(baseline_emu) * i128::from(scale_fx) * i128::from(BASELINE_SUBPX),
        i128::from(EMU_PER_PX_AT_SCALE_1) * i128::from(SCALE_FX_ONE),
    )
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
fn paint_glyph_run(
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
    // Every text quantity below converts through [`emu_to_px_subpixel`],
    // **not** the integer-rounding `emu_to_px_scaled` this module uses for
    // whole-canvas dimensions -- see [`emu_to_px_subpixel`]'s own doc
    // comment for the general rule and this one for the text-specific
    // measurement that forced it. `emu_to_px_scaled` returns an *integer*
    // pixel (its own signature), and a text run has two quantities that a
    // whole-pixel answer visibly corrupts:
    //
    //   * `ppem` (this run's own em, the scale every glyph outline is
    //     drawn at). ECMA authors sizes in points and `1 pt = 12700 EMU`
    //     against `9525 EMU/px`, so a point size is `4/3` px -- exact only
    //     for multiples of 3 pt. Real authored sizes in this project's own
    //     fidelity corpus land on 32 pt = 42.667 px (rounded up to 43,
    //     +0.78% too large), 28 pt = 37.333 px (down to 37, -0.89% too
    //     small), 20 pt = 26.667 px (up to 27, +1.25%), 22 pt = 29.333 px
    //     (down to 29, -1.14%) and 16 pt = 21.333 px (down to 21, -1.56%).
    //     A percent of em is not a rounding artifact at the edge of a
    //     glyph -- it rescales every advance in the run, so the error
    //     *accumulates along the line*.
    //   * each glyph's own advance. Rounding every advance to a whole
    //     pixel and summing the rounded values commits one rounding error
    //     per glyph; the pen then random-walks away from where the run's
    //     own exact advances put it.
    //
    // Both were measured, not assumed, against real PowerPoint reference
    // rasters of this project's own fidelity corpus: a text line's *left*
    // edge matched PowerPoint's exactly (dL = 0 on every line sampled)
    // while its *right* edge drifted by up to 3 px over a 280-450 px line,
    // sign flipping line to line -- the signature of a per-glyph/per-em
    // scale quantization, not of a wrong advance or a wrong origin. The
    // conversion below leaves the origin untouched and removes both
    // quantizations.
    //
    // Determinism (DET-REQ-3) is unaffected: `emu_to_px_subpixel` is one
    // f64 multiply, one f64 divide and one `as f32` narrowing, all
    // IEEE-754 operations with exactly-specified results on every target,
    // and the accumulation below is plain f32 addition in a fixed order.
    // No transcendental function, no reassociation, no platform math
    // library is involved anywhere on this path.
    //
    // **The one deliberate exception: the line's own starting pen x.**
    // Everything above argues against whole-pixel snapping, and it holds
    // for every quantity that is *accumulated* (`ppem`, each advance, each
    // offset, the baseline) — snapping those commits an error per glyph
    // that random-walks along the line. A line's *origin* is different in
    // kind: it is committed exactly once, so snapping it costs at most
    // half a pixel and never compounds. Real PowerPoint snaps it, and that
    // is measurable at the coverage level rather than inferred: in
    // `text_heavy_slide1`, the `L` of "Ledger" (18 pt, 24 ppem) has a left
    // side bearing of 1.617 px, and this engine's unsnapped pen (shape x
    // 48.0 + `lIns` 9.6 = 57.6) puts that stem's left edge at 59.217 —
    // measured at 59.25 in the render. PowerPoint's own raster puts the
    // same stem on exactly columns 60.0..62.0, which its pen can only
    // reach from 58.0. Reference stems generally land on integer
    // boundaries (fractional parts 0.03/0.88/0.96/0.08 across the sampled
    // set) where this engine's land anywhere (0.75/1.00/0.25).
    //
    // Rounded in **integer EMU** via `emu_to_px_scaled` rather than by
    // calling `f32::round` on the sub-pixel value: same answer, but it
    // keeps DET-REQ-3's "no platform math library on a geometry-affecting
    // path" property literally true (`round_emu` is integer arithmetic all
    // the way down) instead of relying on `llvm.round.f32` lowering
    // identically everywhere.
    //
    // **Scope, honestly.** This snaps the pen in the shape's own local,
    // un-rotated pen-space frame. For an axis-aligned shape — every shape
    // in this project's fidelity corpus, and the overwhelming majority of
    // real ones — the frame maps to device space by a pure translation
    // whose own `quad_px` corner is already a whole pixel
    // (`crate::scene`'s corners are `i64`), so a whole-pixel local pen is
    // a whole-pixel *device* pen, exactly what was measured. For a rotated
    // shape the map is a rotation, so the snapped local origin lands on a
    // fractional device pixel; that is not worse than the unsnapped
    // behaviour it replaces, but it is not the grid fit either, and this
    // comment says so rather than implying a guarantee that does not hold.
    //
    // Measured on the fidelity corpus, this change alone: 51,000 ->
    // 49,123 differing px, `MEAN DIFF%` 0.2767 -> 0.2665, mean delta
    // 0.2405 -> 0.2241 (`tests::
    // line_start_pen_snaps_to_a_whole_device_pixel_while_advances_stay_subpixel`
    // pins the behaviour itself).
    let line_start_x = i64_to_f32(emu_to_px_scaled(run.line_start_offset_emu, scale_fx))
        .unwrap_or_else(|| emu_to_px_subpixel(run.line_start_offset_emu, scale_fx));
    let sz_emu = i64::from(run.sz_centipt) * 127;
    let ppem = emu_to_px_subpixel(sz_emu, scale_fx);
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
    // The shape's own vertical text offset (top inset + vertical-anchor
    // centering, `GlyphRunPaint::line_top_offset_emu`) is folded into
    // each *fresh* baseline here; a continuing same-line run inherits it
    // via `shared_baseline_y` and so never re-adds it. The whole
    // `(line_index + 1) * sz_emu + line_top_offset_emu` EMU quantity
    // crosses into device space through exactly one rounding, inside
    // `fresh_baseline_subpx`, and lands on a sub-pixel grid rather than a
    // whole device row -- see that function's own doc comment for the two
    // measured errors (a full-pixel double-rounding bias, and up to half a
    // pixel of pure row-snapping) that arrangement replaced.
    //
    // `#[allow(cast_precision_loss)]` on the `as f32`: a real baseline is
    // a few thousand sub-pixel units, far inside f32's exact-integer
    // range, and the `/ BASELINE_SUBPX` that follows is exact (that
    // constant's own doc comment) -- so this conversion is lossless in
    // practice and deterministic in all cases.
    let baseline_y = shared_baseline_y.unwrap_or_else(|| {
        #[allow(clippy::cast_precision_loss)]
        // A fresh line's baseline is ONE EMU quantity --
        // `(line_index + 1) * sz_emu + line_top_offset_emu` -- and is taken
        // through exactly ONE `round_emu` onto a 1/64-px grid by
        // `fresh_baseline_subpx`, rather than rounding its two halves
        // separately and adding them (which could land a full device pixel
        // low: 42.667 -> 43 plus 2.758 -> 3 sums to 46 where the whole
        // 45.425 rounds to 45). Keeping the whole expression in integer EMU
        // also means the fractional-`ppem` problem never arises here at
        // all -- `ppem` is never materialized as a separate rounded addend
        // on this path. `BASELINE_SUBPX` is a power of two, so the `as f32`
        // division below is exact and determinism is preserved.
        let subpx =
            fresh_baseline_subpx(run.line_index, sz_emu, run.line_top_offset_emu, scale_fx) as f32;
        #[allow(clippy::cast_precision_loss)]
        let denom = BASELINE_SUBPX as f32;
        subpx / denom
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
    let mut pen_x = run_start_x;
    for glyph in &run.glyphs {
        let x_offset_px = emu_to_px_subpixel(glyph.x_offset, scale_fx);
        let y_offset_px = emu_to_px_subpixel(glyph.y_offset, scale_fx);
        if let Ok(glyph_id) = u16::try_from(glyph.glyph_id) {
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
        // Sub-pixel, and therefore *accumulating* sub-pixel: the pen keeps
        // this run's own fractional remainder instead of discarding it once
        // per glyph, so a long run's total position error stays bounded by
        // one conversion's own half-ULP rather than growing with the glyph
        // count. This is what actually removes the measured end-of-line
        // drift described at `ppem` above.
        let x_advance_px = emu_to_px_subpixel(glyph.x_advance, scale_fx);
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

/// [`device_quad_f32`]'s "sub-pixel thin" threshold: an axis whose device
/// extent (in device px, at whatever `scale_fx` the node was built with)
/// is at most this keeps its true sub-pixel edges instead of the snapped
/// integer ones.
///
/// Exactly one device pixel — the extent a hairline table grid rule
/// resolves to (9525 EMU, [`EMU_PER_PX_AT_SCALE_1`]) — and not a hair
/// more. At 1.0 px an axis spans at most two pixel columns, so where its
/// two edges fall *within* those two columns is the whole of its
/// appearance; from 2 px up the interior columns are solid either way and
/// only the two boundary columns are ever in question, which is the
/// ordinary edge case [`device_quad_f32`] deliberately leaves snapped
/// because PowerPoint snaps it too.
const SUB_PIXEL_THIN_MAX_PX: f32 = 1.0;

/// Root cause + fix, in one place, for a shape thin enough that whole-pixel
/// snapping *moves* it rather than merely trimming its edges.
///
/// **The default is unchanged, and that is a measured choice, not
/// timidity.** Real PowerPoint snaps an ordinary axis-aligned shape's
/// device edges to whole pixels exactly the way this crate already does.
/// Measured against PowerPoint's own 1280x720 PNG export of this project's
/// fidelity corpus (`gslides_005_nested_groups_4sl.pptx` slide 1's plain
/// `rect`, whose true device edges are `x = 533.9423 .. 628.4304`,
/// `y = 125.9843 .. 220.4724`): PowerPoint paints columns 534..=627 and
/// rows 126..=219 at **full** opacity with column 628 and row 220 left
/// pure white, i.e. the integer-rounded box `[534, 628] x [126, 220]`,
/// with no anti-aliased edge anywhere. Sub-pixel placement would instead
/// have painted column 628 at 43% and row 220 at 47% coverage — a
/// regression, not a fix. `gslides_009_colorful_theme_8sl.pptx` slide 1's
/// `roundRect` (`x = 52.4934 .. 304.4619`, `y = 73.4908 .. 325.4593`)
/// independently confirms the same rule on all four of its own edges. So
/// this function returns [`quad_f32`]'s integer corners untouched for
/// every ordinary shape.
///
/// **The exception this function exists for**: a *table grid rule*.
/// `xenon_core::table` lowers each `a:tbl` border into an ordinary
/// one-device-pixel-thin filled rect, and PowerPoint does **not** snap
/// those — it paints them with real coverage anti-aliasing. Same corpus,
/// `gslides_004_table_heavy_3sl.pptx` slide 1: the vertical rules resolve
/// to `x = 71.5001 .. 72.5001` (and `479.5001 .. 480.5001`,
/// `887.5001 .. 888.5001`), and PowerPoint paints **both** columns 71 and
/// 72 at `(127, 127, 127)` — a 50/50 split of one black pixel's worth of
/// ink across the pixel boundary the rule straddles. Rounding both edges
/// through `emu_to_px` instead yields `[72, 73]`: one solid black column,
/// shifted half a pixel off, and the neighbouring column left white —
/// wrong on two columns per rule, per row (~2,700 differing pixels on
/// that one slide).
///
/// The discriminator is *thinness*, and it is a real one rather than a
/// table-shaped special case: rounding both edges of a `1.0 px` extent to
/// the same grid displaces the whole shape by up to half its own width —
/// a 50% relative error — whereas the identical half-pixel edge motion on
/// the 94.5 px rect above is a 0.5% relative error that PowerPoint itself
/// prefers to a soft edge. Only an axis whose extent is strictly positive
/// and at most [`SUB_PIXEL_THIN_MAX_PX`] is un-snapped; the other axis of
/// the same shape (a rule is thin on one axis and long on the other) keeps
/// its integer corners.
///
/// **Three deliberate scope limits**, each pinned by its own test:
/// - A **zero**-extent axis is excluded (`extent > 0`, not `>= 0`). A
///   `p:cxnSp` line connector collapses to zero height/width, and its
///   paint is entirely its *stroke*, which
///   [`crate::backend`]'s own `snap_hairline_quad` already places to match
///   PowerPoint — measured on `gslides_010_connector_lines_4sl.pptx`
///   slide 1, whose connector's true centerline `y = 141.7323` rounds to
///   142 and which PowerPoint paints as one fully-opaque row 142, exactly
///   what the existing snap produces. Un-snapping it would move that row
///   to a 77/23 split across rows 141/142 and regress it.
/// - A **rotated/skewed** quad is excluded (the axis-alignment gate). Its
///   corners are not separable per axis, so substituting one axis's
///   sub-pixel extremes would shear the quad rather than place it.
/// - The substitution is **per corner, by identity with the axis extreme**
///   (`x == min_x`), never by proximity, so it cannot reorder or collapse
///   a quad whose corners are already exactly the two extremes.
///
/// **Determinism (DET-REQ-3)**: integer `min`/`max` and equality on `i64`,
/// then [`emu_to_px_subpixel`] — whose own doc comment records why its
/// three IEEE-754 operations are bit-reproducible on every target this
/// engine builds for. No ordering-dependent accumulation, no platform math
/// library, so a node either takes the sub-pixel branch on every platform
/// or on none.
fn device_quad_f32(
    quad_px: &[(i64, i64); 4],
    src: &ResolvedShape,
    scale_fx: i64,
) -> Option<[(f32, f32); 4]> {
    let mut out = quad_f32(quad_px)?;
    // The exact unrounded originals of `quad_px`, index for index --
    // `crate::scene::perimeter_quad_emu` is the single definition of that
    // ordering, called by the scene builder to produce `quad_px` in the
    // first place.
    let quad_emu = crate::scene::perimeter_quad_emu(src);
    let (min_x, max_x) = extremes(quad_emu.map(|(x, _)| x));
    let (min_y, max_y) = extremes(quad_emu.map(|(_, y)| y));
    // Same axis-alignment definition `crate::backend`'s own
    // `snap_hairline_quad` uses, but exact here: these are the untouched
    // integer EMU originals, so there is no float round-trip noise to
    // absorb and no epsilon to justify.
    let axis_aligned = quad_emu
        .iter()
        .all(|&(x, y)| (x == min_x || x == max_x) && (y == min_y || y == max_y));
    if !axis_aligned {
        // A rotated/skewed quad has no axis-aligned straight edge for
        // PowerPoint to snap, and neither engine snaps it — so rounding
        // its four corners to whole pixels independently, as `quad_f32`
        // just did, does not merely *trim* the shape the way it trims an
        // upright one. It **deforms** it: each corner moves up to half a
        // pixel in its own direction, which shears the quad and changes
        // its side lengths.
        //
        // Measured on `gslides_003_shape_gallery_5sl.pptx` slide 1's
        // 45°-rotated `diamond`. That preset's vertices are the midpoints
        // of the quad's own edges, so at 45° they land on an exactly
        // axis-aligned square — a shape whose painted edges can be read
        // off the export to three decimals. Its true device square is
        // 118.779 px on a side, centred at `(724.409, 356.955)`. Rounding
        // the quad's corners instead produced a *parallelogram* 118.50 px
        // wide and 119.00 px tall, sheared half a pixel top to bottom:
        // a 0.28 px size error and a 0.5 px skew, from nothing but the
        // corner rounding. All four shapes on that slide are rotated, so
        // all four were being deformed before anti-aliasing entered into
        // it at all.
        //
        // Sub-pixel corners fix the deformation, and they are **not**
        // sufficient on their own: placing this quad exactly still leaves
        // it [`crate::backend::PP_AA_BIAS`] away from where PowerPoint
        // paints it. Measured separately on the fidelity corpus, this
        // substitution *without* the bias is a wash (`shape_gallery` s2
        // −216 px, s1 +88 px, −164 px net) — better geometry, no better
        // match. With the bias the two together are worth −2,088 px on
        // the same two comparisons, because each closes most of what the
        // other leaves behind.
        let (bias_x, bias_y) = crate::backend::PP_AA_BIAS;
        for (corner, &(x, y)) in out.iter_mut().zip(quad_emu.iter()) {
            corner.0 = emu_to_px_subpixel(x, scale_fx) + bias_x;
            corner.1 = emu_to_px_subpixel(y, scale_fx) + bias_y;
        }
        return Some(out);
    }
    let thin = |min: i64, max: i64| {
        max > min && emu_to_px_subpixel(max - min, scale_fx) <= SUB_PIXEL_THIN_MAX_PX
    };
    // Both substitutions stay inside `i64_to_f32`'s own exactness bound
    // without re-checking it: `quad_f32` already rejected any corner whose
    // *rounded* pixel coordinate is out of range, and the unrounded value
    // differs from it by less than one pixel.
    if thin(min_x, max_x) {
        let (lo, hi) = (
            emu_to_px_subpixel(min_x, scale_fx),
            emu_to_px_subpixel(max_x, scale_fx),
        );
        for (corner, &(x, _)) in out.iter_mut().zip(quad_emu.iter()) {
            corner.0 = if x == min_x { lo } else { hi };
        }
    }
    if thin(min_y, max_y) {
        let (lo, hi) = (
            emu_to_px_subpixel(min_y, scale_fx),
            emu_to_px_subpixel(max_y, scale_fx),
        );
        for (corner, &(_, y)) in out.iter_mut().zip(quad_emu.iter()) {
            corner.1 = if y == min_y { lo } else { hi };
        }
    }
    Some(out)
}

/// `(min, max)` of one axis's four EMU coordinates — a plain fold rather
/// than `Iterator::min`/`max` twice, so the array is walked once and the
/// two results provably come from the same pass.
fn extremes(vals: [i64; 4]) -> (i64, i64) {
    let mut lo = vals[0];
    let mut hi = vals[0];
    for v in vals {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    (lo, hi)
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

    /// The line-origin snap and the sub-pixel advance accumulation are
    /// *both* required, and they pull in opposite directions — so this
    /// pins them together, on one run, rather than letting a later change
    /// satisfy one by breaking the other.
    ///
    /// `line_start_offset_emu` here is `5_715` EMU = exactly `0.6` px at
    /// scale 1.0 (`9525 EMU/px`), which must snap to `1.0`. Each of the
    /// six Ahem glyphs then advances exactly `127_000` EMU = `13.3333…`
    /// px, which must **not** snap: the exact cumulative advance is
    /// `762_000` EMU = exactly `80.0` px, so the pen must finish at
    /// `1.0 + 80.0 = 81.0`. A build that snapped advances too would report
    /// `1 + 6*13 = 79`; a build that snapped neither would report `80.6`.
    /// All three answers are distinguishable, which is the point.
    #[test]
    fn line_start_pen_snaps_to_a_whole_device_pixel_while_advances_stay_subpixel() {
        let (upem, _) = crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 1000i32; // 10pt
        let advance_emu =
            xenon_layout::shape::advance_to_emu(i64::from(upem), i64::from(sz_centipt), upem);
        assert_eq!(advance_emu, 127_000, "Ahem's own one-em advance at 10pt");
        const N: usize = 6;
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
            // 0.6 px: a real fraction, and one that rounds *up*, so a
            // truncating implementation would be caught too.
            line_start_offset_emu: 5_715,
            line_top_offset_emu: 0,
            glyphs: vec![
                xenon_layout::shape::ShapedGlyphEmu {
                    glyph_id: 0,
                    x_advance: advance_emu,
                    y_advance: 0,
                    x_offset: 0,
                    y_offset: 0,
                };
                N
            ],
        };
        let quad_px: [(i64, i64); 4] = [(0, 0), (200, 0), (200, 200), (0, 200)];
        let mut backend = TinySkiaBackend::default();
        backend.begin(200, 200, Rgba8::WHITE).expect("begins");
        let (pen_x, _baseline_y) = paint_glyph_run(
            &mut backend,
            &quad_px,
            &run,
            font_test_data::AHEM,
            SCALE_FX_ONE,
            None,
            None,
        );
        assert!(
            (pen_x - 81.0).abs() < 0.001,
            "the line origin must snap 0.6 px -> 1.0 px (real PowerPoint grid-fits the pen \
             origin) while the six advances stay exact (80.0 px), giving 81.0: got {pen_x}"
        );
    }

    /// The snap must be a *snap*, not a translation: two line origins that
    /// round to the same whole pixel have to paint identically, and two
    /// that round to different pixels have to differ by exactly one pixel.
    /// A build that merely added a constant would fail both halves.
    #[test]
    fn line_origins_inside_one_pixel_paint_identically_and_across_a_boundary_differ_by_one() {
        fn pen_after_empty_run(line_start_offset_emu: i64) -> f32 {
            let run = GlyphRunPaint {
                line_index: 0,
                sz_centipt: 1000,
                color: Rgba8::BLACK,
                bold: false,
                italic: false,
                font_bytes: None,
                underline: TextDecoration::None,
                strike: TextDecoration::None,
                baseline_shift_pct1000: 0,
                line_start_offset_emu,
                line_top_offset_emu: 0,
                glyphs: vec![],
            };
            let quad_px: [(i64, i64); 4] = [(0, 0), (200, 0), (200, 200), (0, 200)];
            let mut backend = TinySkiaBackend::default();
            backend.begin(200, 200, Rgba8::WHITE).expect("begins");
            paint_glyph_run(
                &mut backend,
                &quad_px,
                &run,
                font_test_data::AHEM,
                SCALE_FX_ONE,
                None,
                None,
            )
            .0
        }
        // 3.1 px and 3.4 px both live inside pixel 3.
        let a = pen_after_empty_run(29_527); // 3.0999… px
        let b = pen_after_empty_run(32_385); // 3.4 px
        assert!(
            (a - b).abs() < 0.001,
            "two origins inside one pixel must land on the same pen: {a} vs {b}"
        );
        // 3.6 px crosses into pixel 4.
        let c = pen_after_empty_run(34_290); // 3.6 px
        assert!(
            (c - a - 1.0).abs() < 0.001,
            "crossing a pixel boundary must move the pen by exactly one pixel: {a} -> {c}"
        );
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

    /// Round 5's whole-pipeline discriminating test for the two kinds
    /// that change what gets *painted*, not just where.
    ///
    /// `PathKind::Line` must paint **no fill at all** even when a real
    /// resolved fill colour is supplied for that shape — it bounds no
    /// region (see `crate::scene::PathKind::Line`). It must still paint
    /// its own diagonal, so this checks both: an off-diagonal pixel stays
    /// background, and an on-diagonal pixel is painted. A `Rect` fallback
    /// (the pre-round-5 behaviour) fails the first; a kind that painted
    /// nothing at all fails the second.
    #[test]
    fn line_kind_paints_its_diagonal_and_never_fills_its_box() {
        use crate::scene::PathKind;

        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 190_500, // 20px
            slide_h_emu: 190_500, // 20px
            shapes: vec![shape("a#1", (0, 0), (190_500, 190_500))],
            notes: vec![],
        };
        // A fill AND a stroke, both black -- the fill is the trap.
        let fills = [(id, Rgba8::BLACK)];
        let strokes = [(id, Rgba8::BLACK)];
        let line_png = render_scene_png_with_fills_kinds_and_strokes(
            &resolved,
            &fills,
            &[(id, PathKind::Line)],
            &strokes,
        )
        .expect("renders");
        let rect_png = render_scene_png_with_fills_kinds_and_strokes(
            &resolved,
            &fills,
            &[(id, PathKind::Rect)],
            &strokes,
        )
        .expect("renders");

        let px = |png_bytes: &[u8], x: u32, y: u32| -> [u8; 4] {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let width = reader.info().width;
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            let i = ((y * width + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        // The top-right region is inside the box but far from the
        // main diagonal: filled by a rect, untouched by a line.
        assert_eq!(
            px(&rect_png, 16, 3),
            [0, 0, 0, 255],
            "sanity: the Rect fallback really does fill this pixel"
        );
        assert_eq!(
            px(&line_png, 16, 3),
            [255, 255, 255, 255],
            "a line has no interior -- a resolved fill colour must not paint one"
        );
        // ...and the diagonal itself must actually be drawn.
        assert_ne!(
            px(&line_png, 10, 10),
            [255, 255, 255, 255],
            "the line's own diagonal must be painted, not skipped entirely"
        );
    }

    /// `PathKind::Hexagon`'s outline must depend on the shape's own aspect
    /// ratio — the property no fixed vertex list can have, checked here
    /// end-to-end through the real render pipeline rather than only on the
    /// vertex table. Two shapes of equal *width* but different *height*
    /// must have their top edge inset by different amounts, because the
    /// inset tracks `ss = min(w, h)`.
    #[test]
    fn hexagon_kind_inset_differs_between_two_aspect_ratios_at_the_same_width() {
        use crate::scene::{PathKind, HEXAGON_DEFAULT_ADJ};

        let kind = PathKind::Hexagon {
            adj: HEXAGON_DEFAULT_ADJ,
        };
        // Same 80px width; 80px tall vs 20px tall. ss = 80 vs 20, so the
        // inset is 20px vs 5px.
        let inked_top_row_span = |h_emu: i64| -> (u32, u32) {
            let id = ObjectId::from_key("a#1");
            let resolved = ResolvedScene {
                slide_w_emu: 762_000, // 80px
                slide_h_emu: h_emu,
                shapes: vec![shape("a#1", (0, 0), (762_000, h_emu))],
                notes: vec![],
            };
            let png = render_scene_png_with_fills_and_kinds(
                &resolved,
                &[(id, Rgba8::BLACK)],
                &[(id, kind)],
            )
            .expect("renders");
            let decoder = png::Decoder::new(std::io::Cursor::new(png.as_slice()));
            let mut reader = decoder.read_info().expect("valid PNG");
            let width = reader.info().width;
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            // First row carrying ink, and that row's ink span.
            for y in 0..reader.info().height {
                let xs: Vec<u32> = (0..width)
                    .filter(|x| buf[((y * width + x) * 4) as usize] < 128)
                    .collect();
                if xs.len() > 2 {
                    return (xs[0], xs[xs.len() - 1]);
                }
            }
            (0, 0)
        };
        let (tall_l, tall_r) = inked_top_row_span(762_000); // 80x80
        let (flat_l, flat_r) = inked_top_row_span(190_500); // 80x20
        assert!(
            tall_l > flat_l + 8,
            "an 80x80 hexagon's top edge must start much further in \
             ({tall_l}) than an 80x20 one's ({flat_l}) -- the inset tracks \
             min(w,h), so a fixed vertex list would make these equal"
        );
        // Both must still be symmetric within their own box.
        assert!(
            (i64::from(tall_l) - (79 - i64::from(tall_r))).abs() <= 1
                && (i64::from(flat_l) - (79 - i64::from(flat_r))).abs() <= 1,
            "each hexagon's top edge must be centred: tall {tall_l}..{tall_r}, \
             flat {flat_l}..{flat_r}"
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

    /// Real authored point sizes are **not** whole device pixels, and
    /// [`emu_to_px_subpixel`] is what keeps the fraction that
    /// [`emu_to_px_scaled`] would discard.
    ///
    /// ECMA authors `a:rPr@sz` in hundredths of a point and pins
    /// `1 pt = 12700 EMU` against RN-INV-2's `9525 EMU/px`, so one point
    /// is exactly `4/3` device px at scale 1.0 — a whole number of pixels
    /// only for sizes that are multiples of 3 pt. The five sizes pinned
    /// here are not invented for the test: they are exactly the sizes
    /// this project's own fidelity corpus authors, and the third column is
    /// the em error [`paint_glyph_run`] used to carry before converting
    /// through [`emu_to_px_subpixel`]. Because `ppem` scales *every*
    /// advance in a run, an error here is not a half-pixel at one glyph's
    /// edge — it stretches or shrinks the whole line, which is why the
    /// measured defect showed up as a right-edge drift with a matching
    /// left edge rather than as a uniform blur.
    #[test]
    fn emu_to_px_subpixel_keeps_the_fractional_em_that_integer_rounding_would_discard() {
        // (sz_centipt, exact px, what integer rounding produced instead)
        let cases = [
            (3200i64, 42.666_668_f32, 43i64), // 32pt, +0.78% too large
            (2800, 37.333_332, 37),           // 28pt, -0.89% too small
            (2200, 29.333_334, 29),           // 22pt, -1.14% too small
            (2000, 26.666_666, 27),           // 20pt, +1.25% too large
            (1600, 21.333_334, 21),           // 16pt, -1.56% too small
        ];
        for (sz_centipt, exact_px, old_integer_px) in cases {
            let sz_emu = sz_centipt * 127;
            let got = emu_to_px_subpixel(sz_emu, SCALE_FX_ONE);
            assert!(
                (got - exact_px).abs() < 0.001,
                "sz={sz_centipt} centipt must resolve to {exact_px} px, got {got}"
            );
            assert_eq!(
                emu_to_px_scaled(sz_emu, SCALE_FX_ONE),
                old_integer_px,
                "sanity: this size really is one the integer path rounded away \
                 (if this ever stops holding, the case above stopped discriminating)"
            );
            assert!(
                (got - old_integer_px as f32).abs() > 0.3,
                "sanity: the two answers must differ by enough to matter"
            );
        }
        // The complementary half of the rule: a multiple of 3 pt is exact
        // in *both* conversions, so this change is a no-op there rather
        // than a new source of disagreement.
        for sz_centipt in [1200i64, 1800, 3600] {
            let sz_emu = sz_centipt * 127;
            #[allow(clippy::cast_precision_loss)]
            let integer_px = emu_to_px_scaled(sz_emu, SCALE_FX_ONE) as f32;
            assert!(
                (emu_to_px_subpixel(sz_emu, SCALE_FX_ONE) - integer_px).abs() < 0.001,
                "a multiple of 3pt must convert identically either way"
            );
        }
    }

    /// The pen accumulates **sub-pixel** advances, so a run's total
    /// position error stays bounded by one conversion instead of growing
    /// with the glyph count.
    ///
    /// This is the defect a real PowerPoint-reference fidelity
    /// measurement found and the reason [`paint_glyph_run`] converts
    /// advances through [`emu_to_px_subpixel`]: a line's *left* edge
    /// matched PowerPoint's raster exactly while its *right* edge drifted
    /// up to 3 px over a 280-450 px line, with the sign flipping between
    /// lines — the signature of a per-glyph quantization, not of a wrong
    /// advance value or a wrong origin.
    ///
    /// Ahem makes the arithmetic exact and hand-checkable rather than
    /// font-dependent: every Ahem glyph advances exactly one em, so at
    /// `sz_centipt = 1000` (10 pt) each advance is exactly
    /// `1000 * 127 = 127_000` EMU, i.e. `127_000 / 9525 = 13.3333… px`.
    /// Rounding that to a whole pixel per glyph gives `6 * 13 = 78` px
    /// after six glyphs; the true cumulative advance is
    /// `6 * 127_000 = 762_000` EMU = **exactly 80.0 px**, a case where the
    /// correct answer needs no rounding at all yet the old path was 2 px
    /// short. Two full pixels of drift from six glyphs is what made this
    /// worth measuring on real files.
    #[test]
    fn glyph_run_pen_accumulates_subpixel_advances_instead_of_whole_pixel_steps() {
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 1000i32; // 10pt
        let advance_emu =
            xenon_layout::shape::advance_to_emu(i64::from(upem), i64::from(sz_centipt), upem);
        // Pinned, not merely recomputed: Ahem's one-em advance makes
        // `advance_units == upem` cancel exactly, so this is
        // `sz_centipt * 127` with no rounding whatsoever.
        assert_eq!(advance_emu, 127_000, "Ahem's own one-em advance at 10pt");
        assert_eq!(
            emu_to_px_scaled(advance_emu, SCALE_FX_ONE),
            13,
            "sanity: one glyph alone used to round 13.3333… px down to 13"
        );
        let glyph = xenon_layout::shape::ShapedGlyphEmu {
            glyph_id: 0,
            x_advance: advance_emu,
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
        };
        const N: usize = 6;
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
            glyphs: vec![glyph; N],
        };
        // An axis-aligned quad at the origin, so the local pen-space frame
        // this function computes in maps to device space by the identity
        // (see `paint_glyph_run`'s own doc comment) and the returned pen is
        // directly comparable to the arithmetic above.
        let quad_px: [(i64, i64); 4] = [(0, 0), (200, 0), (200, 200), (0, 200)];
        let mut backend = TinySkiaBackend::default();
        backend.begin(200, 200, Rgba8::WHITE).expect("begins");
        let (pen_x, _baseline_y) = paint_glyph_run(
            &mut backend,
            &quad_px,
            &run,
            font_test_data::AHEM,
            SCALE_FX_ONE,
            None,
            None,
        );
        assert!(
            (pen_x - 80.0).abs() < 0.001,
            "the pen must land on the run's own exact cumulative advance \
             (80.0 px), not on the sum of {N} independently-rounded per-glyph \
             pixel advances ({} px): got {pen_x}",
            13 * N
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

    /// A line's own baseline is **one** EMU quantity — `(line_index + 1) *
    /// sz_emu + line_top_offset_emu`, the exact formula
    /// `xenon_core::render::build_glyph_runs` already builds
    /// [`GlyphRunPaint::line_top_offset_emu`] against and that its own
    /// bullet pass already solves backwards — so it must cross the
    /// EMU-to-device boundary through **one** `xenon_layout::math::
    /// round_emu` call, not two independently-rounded halves added
    /// together in device space (ARCH-REQ-18's one-rounding-site rule;
    /// [`super::fresh_baseline_subpx`]'s own doc comment has the full
    /// derivation and the measurements).
    ///
    /// **The real, measured 1px error this pins**, taken straight off a
    /// fixture in this repo's own fidelity corpus
    /// (`Test_Examples/google_slides/gslides_001_minimal_outline_3sl.pptx`
    /// slide 1: a plain 32pt text box at `a:off@y=685800`, default
    /// `a:bodyPr@tIns`, Carlito's own `OS/2.usWinAscent` of 1950/2048):
    /// `sz_emu = 406_400` (42.667px) and `line_top_offset_emu = 26_274`
    /// (2.758px). Rounded *separately* to whole device rows those become
    /// `43 + 3 = 46`; the whole quantity is 45.425. The separately-rounded
    /// arrangement therefore painted every glyph on that line a full
    /// device pixel below where PowerPoint's own PNG export puts it,
    /// because both halves happened to round the same direction and their
    /// two upward biases (+0.333 and +0.242) summed past a whole pixel.
    ///
    /// Asserted on the arithmetic rather than on painted ink rows: the
    /// three candidate models differ by well under a pixel here, so an
    /// ink-row assertion would be pinning Ahem's own glyph geometry and
    /// the rasterizer's coverage threshold as much as this crate's
    /// rounding. [`fresh_baseline_resolves_below_a_whole_device_pixel`]
    /// covers the "and it actually reaches the paint" half.
    #[test]
    fn fresh_baseline_rounds_the_whole_emu_quantity_once_not_each_half_separately() {
        // 32pt -> 406_400 EMU -> 42.667px: a size whose own EMU-to-px
        // conversion is deliberately *not* exact, which is what makes the
        // double-rounding bias observable at all.
        let got = super::fresh_baseline_subpx(0, 406_400, 26_274, SCALE_FX_ONE);
        // round_emu(432_674 * 64, 9525) = 2907 sixty-fourths = 45.422px,
        // within 0.004px of the exact 45.4251.
        assert_eq!(
            got, 2907,
            "the whole 432_674 EMU baseline must round once, to 2907/64 = 45.422px; \
             2944 (= 46px) is the two-separate-roundings bug (43 + 3) and 2880 (= 45px) \
             is the correctly-rounded-but-then-snapped-to-a-whole-row model"
        );
        // The same run's own zero-offset baseline, for the record: the
        // engine's line advance is the em, and 406_400 EMU is 42.667px.
        assert_eq!(super::fresh_baseline_subpx(0, 406_400, 0, SCALE_FX_ONE), 2731);
        // `line_index` scales the em, not the top offset: line 2's own
        // baseline is three ems plus one top offset, still one rounding.
        assert_eq!(
            super::fresh_baseline_subpx(2, 406_400, 26_274, SCALE_FX_ONE),
            xenon_layout::math::round_emu((3 * 406_400 + 26_274) * 64, 9525)
        );
    }

    /// The baseline must land on a **sub-pixel** grid, not a whole device
    /// row — and that resolution must actually reach the painted glyphs,
    /// not merely exist inside
    /// [`super::fresh_baseline_subpx`]'s arithmetic.
    ///
    /// **Why sub-pixel at all** (the measurement, in full in that
    /// function's own doc comment): real PowerPoint does not snap text
    /// baselines to whole device rows. Its own exported baselines,
    /// recovered by sub-pixel registration against this engine's renders
    /// of the same fixtures, sit at fractional positions matching the
    /// unrounded `box_y + tIns + winAscent * size` model to within
    /// 0.02–0.13 px. Snapping the engine's own (already accurate) model
    /// output to an integer row was throwing away up to half a pixel of
    /// that accuracy.
    ///
    /// Two top offsets are chosen to fall inside the **same** whole device
    /// row but a quarter of a pixel apart: `0` -> 42.672px and `2_381` ->
    /// 42.922px, both of which round to row 43. Any whole-row baseline
    /// model must therefore render these two byte-identically; a
    /// sub-pixel one cannot. Byte inequality of the two PNGs is the whole
    /// assertion — deliberately not a specific pixel value, so this does
    /// not re-pin the rasterizer's own anti-aliasing behavior.
    #[test]
    fn fresh_baseline_resolves_below_a_whole_device_pixel() {
        // Both land in row 43; they differ by 16 sixty-fourths = 0.25px.
        assert_eq!(super::fresh_baseline_subpx(0, 406_400, 0, SCALE_FX_ONE), 2731);
        assert_eq!(
            super::fresh_baseline_subpx(0, 406_400, 2_381, SCALE_FX_ONE),
            2747
        );
        assert_eq!(
            xenon_layout::math::emu_to_px_scaled(406_400, SCALE_FX_ONE),
            xenon_layout::math::emu_to_px_scaled(406_400 + 2_381, SCALE_FX_ONE),
            "the premise of this test: a whole-row model cannot tell these two apart"
        );

        let id = ObjectId::from_key("a#1");
        let resolved = ResolvedScene {
            slide_w_emu: 1_905_000, // 200px at scale 1.0
            slide_h_emu: 1_905_000,
            shapes: vec![shape("a#1", (0, 0), (1_905_000, 1_905_000))],
            notes: vec![],
        };
        let (upem, _glyph_count) =
            crate::glyph::font_summary(font_test_data::AHEM).expect("Ahem parses");
        let sz_centipt = 3200i32;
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
        let render_with_offset = |line_top_offset_emu: i64| {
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
                line_top_offset_emu,
                glyphs: vec![glyph],
            };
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
            .expect("renders with a single glyph run")
        };
        let flat = render_with_offset(0);
        let quarter = render_with_offset(2_381);
        assert_ne!(
            flat, quarter,
            "a quarter-pixel difference in a line's own baseline must reach the painted \
             glyphs; identical PNGs mean the baseline was snapped back to a whole device row"
        );
        // Determinism (RN-REQ-2) still holds on the finer grid.
        assert_eq!(
            quarter,
            render_with_offset(2_381),
            "a sub-pixel baseline must still render byte-identically across runs"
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
    /// through the new richest `..._background_image_and_shadows` entry
    /// point): a filled 20x20px shape at (10,10) on a 40x40 white canvas,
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
            slide_w_emu: 381_000, // 40px
            slide_h_emu: 381_000, // 40px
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
            )
            .expect("renders without shadows");
        let with_shadow_png =
            render_scene_png_with_fills_kinds_strokes_widths_styles_scale_background_gradients_glyph_runs_images_ole_placeholders_background_image_and_shadows(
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
                &[(id, shadow)],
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
    /// with `FilterQuality::Bilinear` at the backend).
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
            // the bilinear filter and premultiplication both have real,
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

    /// The regression guard this addition must not break: bytes that are
    /// *not* PNG, JPEG, EMF, or WMF (a still-genuinely-unhandled format,
    /// or plain garbage) must keep painting nothing at all — this
    /// function must never grow into a general "unknown bytes get a
    /// placeholder" catch-all, only the two container formats SPEC-17
    /// names. Proven by the strongest available equality, not a coarse
    /// color sample: a shape whose `images` entry fails every recognized
    /// path (PNG, JPEG, and now the metafile sniff) must render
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
        };
        // A plausible-looking but unrecognized blob: a BMP-style "BM"
        // prefix (still out of MEDIA-REQ-1's decode scope) plus filler --
        // sanity-checked below to genuinely not match any recognized
        // format at all, so this test cannot pass by accident.
        let bmp_like: Vec<u8> = b"BM".iter().chain([0u8; 32].iter()).copied().collect();
        assert!(crate::image::decode_png(&bmp_like).is_none());
        assert!(crate::image::decode_jpeg(&bmp_like).is_none());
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

    /// [`device_quad_f32`]'s test helper: the integer device-px quad
    /// `crate::scene::build_scene_with_kinds_and_scale` itself builds from
    /// one [`ResolvedShape`], via that module's own shared perimeter
    /// ordering — reached directly rather than through `build_scene` so
    /// these tests exercise the geometry function with no scene-graph
    /// plumbing in between.
    fn quad_px_of(s: &ResolvedShape) -> [(i64, i64); 4] {
        crate::scene::perimeter_quad_emu(s).map(|(cx, cy)| {
            (
                emu_to_px_scaled(cx, SCALE_FX_ONE),
                emu_to_px_scaled(cy, SCALE_FX_ONE),
            )
        })
    }

    /// Root-cause regression pin for [`device_quad_f32`], half 1 of 2: the
    /// **default must not change**. Real PowerPoint snaps an ordinary
    /// axis-aligned shape's device edges to whole pixels, so every corner
    /// of an ordinary shape's quad must still be exactly the integer one
    /// `emu_to_px_scaled` produced, bit for bit, however far from a pixel
    /// boundary its true EMU position sits.
    ///
    /// The two shapes below are not invented: they are the real device
    /// geometry of `gslides_005_nested_groups_4sl.pptx` slide 1's plain
    /// `rect` and `gslides_009_colorful_theme_8sl.pptx` slide 1's
    /// `roundRect` — the two fidelity-corpus shapes whose PowerPoint
    /// export [`device_quad_f32`]'s own doc comment cites as the measured
    /// evidence that the snap is what PowerPoint itself does.
    #[test]
    fn device_quad_f32_leaves_an_ordinary_shapes_corners_where_integer_rounding_put_them() {
        // (off, ext, snapped device box) -- the true fractional edges each
        // case is really testing are in its own comment.
        let cases: [((i64, i64), (i64, i64), (i64, i64, i64, i64)); 2] = [
            // nested_groups slide 1 rect: x 533.9423..628.4304, y 125.9843..220.4724
            ((5_085_800, 1_200_000), (900_000, 900_000), (534, 628, 126, 220)),
            // colorful_theme slide 1 roundRect: x 52.4934..304.4619, y 73.4908..325.4593
            ((500_000, 700_000), (2_400_000, 2_400_000), (52, 304, 73, 325)),
        ];
        for (off, ext, (x0, x1, y0, y1)) in cases {
            let s = shape("a#1", off, ext);
            let quad_px = quad_px_of(&s);
            assert_eq!(
                (quad_px[0], quad_px[2]),
                ((x0, y0), (x1, y1)),
                "sanity: {off:?}/{ext:?} really is the corpus shape whose \
                 integer box is [{x0}, {x1}] x [{y0}, {y1}]"
            );
            assert_eq!(
                device_quad_f32(&quad_px, &s, SCALE_FX_ONE),
                quad_f32(&quad_px),
                "an ordinary shape's quad must come back byte-identical to \
                 the plain integer conversion: {off:?}/{ext:?}"
            );
        }
    }

    /// Root-cause regression pin for [`device_quad_f32`], half 2 of 2: a
    /// **one-device-pixel-thin** axis keeps its true sub-pixel edges, and
    /// the *other* axis of the same shape stays snapped.
    ///
    /// The geometry is the real vertical grid rule `xenon_core::table`
    /// lowers for `gslides_004_table_heavy_3sl.pptx` slide 1:
    /// `x = 71.5001 .. 72.5001` (exactly one device pixel wide, straddling
    /// the pixel boundary at 72) and `y = 93.9882 .. 248.9690`. Rounding
    /// the x edges gives `[72, 73]` — one solid column, half a pixel off
    /// the two half-covered columns PowerPoint's own export paints.
    #[test]
    fn device_quad_f32_keeps_the_subpixel_edges_of_a_one_pixel_thin_axis() {
        let s = shape("rule#1", (681_038, 895_238), (9_525, 1_476_192));
        let quad_px = quad_px_of(&s);
        assert_eq!(
            (quad_px[0].0, quad_px[1].0),
            (72, 73),
            "sanity: integer rounding really does move this rule to [72, 73]"
        );
        let got = device_quad_f32(&quad_px, &s, SCALE_FX_ONE).expect("in range");
        for (i, corner) in got.iter().enumerate() {
            let want_x = if i == 0 || i == 3 { 71.5 } else { 72.5 };
            assert!(
                (corner.0 - want_x).abs() < 0.01,
                "corner {i}'s x must be the true sub-pixel edge {want_x}, got {}",
                corner.0
            );
        }
        #[allow(clippy::cast_precision_loss)]
        let (want_top, want_bottom) = (quad_px[0].1 as f32, quad_px[2].1 as f32);
        assert_eq!(
            (got[0].1, got[1].1, got[2].1, got[3].1),
            (want_top, want_top, want_bottom, want_bottom),
            "the long axis of a thin shape must stay snapped — only the \
             thin axis is un-snapped"
        );
    }

    /// [`device_quad_f32`]'s first scope limit: a **zero**-extent axis is
    /// not "thin", it is a `p:cxnSp` line connector, whose paint is
    /// entirely its stroke and whose placement `crate::backend`'s own
    /// `snap_hairline_quad` already matches against PowerPoint. Geometry
    /// from `gslides_010_connector_lines_4sl.pptx` slide 1: true
    /// centerline `y = 141.7323`, which PowerPoint paints as one fully
    /// opaque row 142 — the rounded 142, not the fraction.
    #[test]
    fn device_quad_f32_leaves_a_zero_extent_connector_axis_snapped() {
        let s = shape("cxn#1", (1_700_000, 1_350_000), (3_800_000, 0));
        let quad_px = quad_px_of(&s);
        let got = device_quad_f32(&quad_px, &s, SCALE_FX_ONE).expect("in range");
        assert!(
            got.iter().all(|c| (c.1 - 142.0).abs() < f32::EPSILON),
            "a zero-height connector must keep the rounded centerline row \
             142 the hairline snap is built around, got {got:?}"
        );
    }

    /// [`device_quad_f32`]'s second scope limit: a rotated quad's corners
    /// are not separable per axis, so the *thin-axis* substitution never
    /// runs on one — however thin its own bounding box happens to be.
    ///
    /// What a rotated quad gets instead is the whole-quad treatment:
    /// exact sub-pixel corners plus [`crate::backend::PP_AA_BIAS`].
    /// Whole-pixel rounding of a rotated quad's four corners does not
    /// trim the shape, it shears it — see the branch's own comment for
    /// the measured 0.28 px size error and 0.5 px skew on `gslides_003`
    /// slide 1's rotated `diamond`. "Completely untouched" was never the
    /// right answer here; it was the answer before that deformation had
    /// been measured.
    #[test]
    fn device_quad_f32_gives_a_rotated_quad_subpixel_corners_plus_the_bias() {
        let (off, ext) = ((681_038i64, 895_238i64), (9_525i64, 1_476_192i64));
        let rotated = ResolvedShape {
            id: ObjectId::from_key("rot#1"),
            transform: shape_local_transform(off.0, off.1, ext.0, ext.1, 2_700_000, false, false),
            local_off: off,
            local_ext: ext,
            rot_60kdeg: 2_700_000,
            flip_h: false,
            flip_v: false,
        };
        let quad_px = quad_px_of(&rotated);
        let got = device_quad_f32(&quad_px, &rotated, SCALE_FX_ONE).expect("in range");
        let (bias_x, bias_y) = crate::backend::PP_AA_BIAS;
        let quad_emu = crate::scene::perimeter_quad_emu(&rotated);
        for (i, (corner, &(x, y))) in got.iter().zip(quad_emu.iter()).enumerate() {
            let want = (
                emu_to_px_subpixel(x, SCALE_FX_ONE) + bias_x,
                emu_to_px_subpixel(y, SCALE_FX_ONE) + bias_y,
            );
            assert!(
                (corner.0 - want.0).abs() < f32::EPSILON
                    && (corner.1 - want.1).abs() < f32::EPSILON,
                "corner {i} is {corner:?}, expected its exact sub-pixel \
                 position plus PP_AA_BIAS, {want:?}"
            );
        }
        assert_ne!(
            Some(got),
            quad_f32(&quad_px),
            "the rotated branch must no longer be a no-op over the plain \
             integer conversion"
        );
        // Still a parallelogram: a uniform translation of an exact affine
        // image cannot shear it, which is the entire point of the branch.
        let (d0x, d0y) = (got[1].0 - got[0].0, got[1].1 - got[0].1);
        let (d1x, d1y) = (got[2].0 - got[3].0, got[2].1 - got[3].1);
        assert!(
            (d0x - d1x).abs() < 1.0e-3 && (d0y - d1y).abs() < 1.0e-3,
            "opposite sides must stay parallel and equal in length: \
             ({d0x}, {d0y}) vs ({d1x}, {d1y})"
        );
    }

    /// End-to-end proof that the geometry change actually reaches pixels:
    /// the same one-device-pixel-wide grid rule, rendered, must paint
    /// **two** half-covered columns rather than one solid one — the
    /// `(127, 127, 127)` pair PowerPoint's own export shows at columns 71
    /// and 72 of `gslides_004_table_heavy_3sl.pptx` slide 1.
    #[test]
    fn a_one_pixel_thin_rule_paints_two_half_covered_columns_not_one_solid_one() {
        let id = ObjectId::from_key("rule#1");
        let (w_px, h_px) = (100i64, 10i64);
        let resolved = ResolvedScene {
            slide_w_emu: w_px * EMU_PER_PX_AT_SCALE_1,
            slide_h_emu: h_px * EMU_PER_PX_AT_SCALE_1,
            // x 71.5001..72.5001 px, full canvas height.
            shapes: vec![shape(
                "rule#1",
                (681_038, 0),
                (9_525, h_px * EMU_PER_PX_AT_SCALE_1),
            )],
            notes: vec![],
        };
        let png_bytes =
            render_scene_png_with_fills(&resolved, &[(id, Rgba8::BLACK)]).expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        reader.next_frame(&mut buf).expect("decode frame");
        let px = |col: i64| buf[((5 * w_px + col) * 4) as usize];
        assert!(
            (100..=155).contains(&px(71)) && (100..=155).contains(&px(72)),
            "columns 71 and 72 must each carry about half the rule's ink \
             (PowerPoint's own export paints 127/127), got {} and {}",
            px(71),
            px(72)
        );
        assert_eq!(
            (px(70), px(73)),
            (255, 255),
            "the rule must not bleed past the two columns it straddles"
        );
    }
}
