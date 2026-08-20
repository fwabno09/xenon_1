//! SPEC-17's "EMF/WMF/EMF+ (metafiles)" asset-class row (MEDIA-REQ-1's
//! table: "not interpreted; placeholder") plus MEDIA-REQ-3 ("Poster
//! honesty... the placeholder paint is deterministic (fixed hatch +
//! label) so frames stay bit-stable"): before this module, a `p:pic`
//! whose blip bytes were neither a decodable PNG nor JPEG (every legacy
//! Windows metafile embedded in a real deck, among other formats) simply
//! painted **nothing** — `xenon_raster::render`'s own `image_painted`
//! chain fell through to `None`, leaving the shape's interior exactly as
//! blank as a `p:pic` with no resolvable image at all. That is silently
//! indistinguishable from "no image was ever authored here" — the exact
//! opposite of MEDIA-REQ-3's own "poster honesty" requirement, which
//! wants every unrendered media instance to leave a recognizable,
//! deterministic mark. **Byte preservation was never the gap**: the
//! model/OPC layers already retain every part's raw bytes regardless of
//! render support (`xenon_core::image::resolve_slide_images`'s own doc
//! comment: "no image *format* is validated or dispatched on here at
//! all"; `xenon_opc::writer::reserialize_unedited`'s raw-copy path
//! round-trips any member byte-for-byte). This module closes the other
//! half: an explicit, deterministic **placeholder paint** for the one
//! asset class SPEC-17 names as its own dedicated table row (distinct
//! from the still-genuinely-out-of-scope BMP/TIFF/WebP raster
//! sub-formats, which stay exactly as blank as before this module — GIF
//! left this list when `crate::image::decode_gif` promoted it to a real
//! decoder, `docs/decisions/media-intake-004-gif-raster-decode.md`; see
//! [`sniff_metafile`]'s own doc comment for why only EMF/WMF are
//! recognized here). **WMF (only — not EMF) has since gained a real,
//! narrow-subset decode too**: `crate::wmf::decode_wmf`,
//! `docs/decisions/media-intake-005-wmf-vector-decode.md`, tried before
//! this module's own fallback at `xenon_raster::render`'s dispatch site.
//! This module's own `metafile_placeholder` hatch remains the correct,
//! unchanged behavior for every EMF (unconditionally) and for any WMF
//! `decode_wmf` itself declines (a record type or parameter outside its
//! own disclosed allowlist) — nothing in this file changed to make that
//! true, `decode_wmf` simply now runs first in the chain.
//!
//! **Scope, stated plainly, same posture as [`crate::image`]'s own doc
//! comment**: this module never parses a single metafile *record* — no
//! `EMR_HEADER`/GDI record is ever interpreted, no vector content is
//! ever extracted or rasterized. [`sniff_metafile`] only inspects a
//! small, fixed number of bytes at fixed offsets to *recognize the
//! container format* (the same bounded-read discipline SPEC-17's own
//! "Image sniffer byte layouts" section documents for the PNG/JPEG/GIF
//! opacity sniffs), strictly to decide *which deterministic placeholder
//! pattern to paint instead of nothing* — recognizing a format is not
//! "decoding" it (MEDIA-REQ-1's own "no asset-class bytes other than
//! fonts are parsed/decoded" holds: a container-format signature check
//! is not a parse of the format's own content). The MEDIA-REQ-5 spike
//! (subset-rasterization of the actual metafile record stream) is a
//! separate, much larger, security-reviewed undertaking this module
//! makes zero progress toward and explicitly does not attempt.
//!
//! **"hatch + label"**: MEDIA-REQ-3's full phrase, both halves now shipped.
//! [`metafile_placeholder`] is the hatch alone (kept as its own function --
//! see its own doc comment for why callers/tests still want the label-free
//! tile directly); [`metafile_placeholder_with_label`] paints the
//! identical hatch as a base layer, then a short literal naming the
//! recognized [`MetafileKind`] ("EMF"/"WMF") centered over it, shaped and
//! painted through the exact same [`crate::render::paint_glyph_run`]
//! glyph-outline pipeline any ordinary scene's own text already goes
//! through -- not a second, drifting text-painting mechanism reserved for
//! placeholders. `crate::render::decode_paintable_image` is this module's
//! one real caller, and always reaches for the labeled variant; the plain
//! [`metafile_placeholder`] stays exported for exactly the case a caller
//! has no font bytes worth shaping against (this module's own test suite,
//! and any hypothetical future caller with the same constraint).

use crate::backend::{
    GlyphRunPaint, ImageCrop, ImagePaint, QuadPath, RasterBackend, Rgba8, TextDecoration,
    TinySkiaBackend,
};
use xenon_layout::math::{emu_to_px_scaled, SCALE_FX_ONE};
use xenon_layout::shape::{advance_to_emu, RustybuzzShaper, Shaper};

/// Which of the two legacy Windows metafile container formats
/// [`sniff_metafile`] recognized. EMF+ (GDI+ records embedded inside EMF
/// comment records, per SPEC-17's own "Per-format policy detail"
/// section) is not a distinct container signature — an EMF+-bearing file
/// is still a plain EMF container at the byte level, so it is already
/// covered under [`MetafileKind::Emf`]; nothing here ever looks past the
/// container header to tell EMF and EMF+ apart, matching the "the same
/// placeholder either way" policy SPEC-17's asset-class table gives both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetafileKind {
    /// Enhanced Metafile (`.emf`, `image/x-emf`).
    Emf,
    /// Windows Metafile (`.wmf`, `image/x-wmf`) — either the "standard"
    /// (bare `METAHEADER`) or "Aldus Placeable" (APM-wrapped) framing.
    Wmf,
}

/// `EMR_HEADER`'s own `iType` field value (`ENHMETAHEADER.iType`, MS-EMF
/// §2.3.4.2): the *first* DWORD of every well-formed EMF file, always
/// `1`, stored little-endian.
const EMR_HEADER_TYPE_LE: [u8; 4] = [1, 0, 0, 0];

/// Byte offset of `ENHMETAHEADER.dSignature` — 4 (iType) + 4 (nSize) + 16
/// (rclBounds, four `LONG`s) + 16 (rclFrame, four `LONG`s) = 40.
const EMF_SIGNATURE_OFFSET: usize = 40;

/// `ENHMETA_SIGNATURE` (MS-EMF §2.1.1), the DWORD `0x464D4520`, stored
/// little-endian — read as bytes this spells out `" EMF"` (space, E, M,
/// F), the well-known ASCII rendering every EMF-aware tool checks for.
const EMF_SIGNATURE_LE: [u8; 4] = *b" EMF";

/// The shortest prefix [`is_emf`] ever reads: through the end of
/// `dSignature` (offset 40, 4 bytes) — nowhere near the *declared*
/// `nSize`/`nBytes` fields' own values, so a truncated or hostile file
/// claiming a huge size never drives a larger read than this fixed
/// constant (the same "fixed-size reads at fixed offsets, no seeks
/// driven by file-declared lengths" discipline SPEC-17's sniffer-layout
/// section pins for the raster-format sniffers).
const EMF_MIN_LEN: usize = EMF_SIGNATURE_OFFSET + 4;

/// Aldus Placeable Metafile header's own magic number (`0x9AC6CDD7`),
/// stored little-endian as the file's first four bytes — the common
/// "APM-wrapped" WMF framing most real authoring tools actually produce
/// (a bare, un-wrapped `METAHEADER` — [`is_bare_wmf_header`] — is the
/// other, rarer-but-real shape; both are recognized).
const WMF_PLACEABLE_MAGIC_LE: [u8; 4] = [0xD7, 0xCD, 0xC6, 0x9A];

/// A bare (non-placeable) `METAHEADER.mtType` value: `1` = memory
/// metafile, `2` = disk metafile (MS-WMF §2.2.2.10) — the only two
/// values a conformant WMF ever declares here.
const WMF_BARE_TYPES: [u16; 2] = [1, 2];

/// `METAHEADER.mtHeaderSize`: always `9` (WORDs) for a conformant WMF —
/// checked alongside `mtType` so this does not false-positive on other
/// formats whose first two bytes happen to equal 1 or 2.
const WMF_BARE_HEADER_SIZE_WORDS: u16 = 9;

/// The shortest prefix either WMF check ever reads: 4 bytes (either the
/// Aldus magic, or `mtType` + `mtHeaderSize` for the bare form).
const WMF_MIN_LEN: usize = 4;

fn is_emf(bytes: &[u8]) -> bool {
    bytes.len() >= EMF_MIN_LEN
        && bytes[0..4] == EMR_HEADER_TYPE_LE
        && bytes[EMF_SIGNATURE_OFFSET..EMF_SIGNATURE_OFFSET + 4] == EMF_SIGNATURE_LE
}

fn is_wmf(bytes: &[u8]) -> bool {
    if bytes.len() < WMF_MIN_LEN {
        return false;
    }
    if bytes[0..4] == WMF_PLACEABLE_MAGIC_LE {
        return true;
    }
    let mt_type = u16::from_le_bytes([bytes[0], bytes[1]]);
    let mt_header_size = u16::from_le_bytes([bytes[2], bytes[3]]);
    WMF_BARE_TYPES.contains(&mt_type) && mt_header_size == WMF_BARE_HEADER_SIZE_WORDS
}

/// Recognize `raw_bytes` as an EMF or WMF container by a small, fixed
/// number of bounded, fixed-offset reads — never a full parse, never a
/// seek driven by any length the bytes themselves declare (see this
/// module's own doc comment for the "recognizing is not decoding"
/// distinction). `None` for anything else, **including the other
/// still-genuinely-unhandled raster sub-formats** (BMP/TIFF/WebP — GIF
/// moved to `crate::image::decode_gif`'s own real decoder, not this
/// function's sniff-and-placeholder path):
/// SPEC-17's asset-class table gives raster images and metafiles two
/// *different* policy rows, and this function's whole job is telling
/// those two rows apart by container signature — it is not, and must
/// never become, a general "is this some unsupported format" catch-all.
/// A truncated/empty slice, or one belonging to neither recognized
/// signature (including a real PNG/JPEG/GIF/BMP header — GIF's own
/// container signature belongs to `crate::image::decode_gif` to
/// recognize now, not this function), returns `None`.
#[must_use]
pub fn sniff_metafile(raw_bytes: &[u8]) -> Option<MetafileKind> {
    if is_emf(raw_bytes) {
        Some(MetafileKind::Emf)
    } else if is_wmf(raw_bytes) {
        Some(MetafileKind::Wmf)
    } else {
        None
    }
}

/// Side length, in pixels, of the placeholder tile [`metafile_placeholder`]
/// builds. Small and fixed on purpose: [`crate::backend::RasterBackend::
/// fill_quad_image`] maps an `ImagePaint`'s *whole* pixel rect onto the
/// shape's own resolved device-space quad regardless of the image's
/// intrinsic size (the same posture a real decoded photo already gets,
/// per that method's own doc comment) — the placeholder does not need to
/// match the metafile's own declared bounds (MEDIA-REQ-1's "Dimensions
/// for poster bounds come from the shape transform, never from the image
/// header" applies here exactly as it does to real raster images), it
/// only needs enough resolution that the diagonal hatch shows multiple
/// visible bands once stretched across a typical picture-sized shape.
pub const PLACEHOLDER_TILE_PX: u32 = 32;

/// Hatch stripe period, in placeholder-tile pixels — four on, four off
/// per diagonal cycle.
const STRIPE_PERIOD_PX: u32 = 8;

/// The "on" stripe color: a warm amber, chosen only to read visibly as a
/// deliberate diagnostic mark rather than an accidental fill (no
/// normative meaning is attached to the exact hue — MEDIA-REQ-3 pins
/// determinism, not a specific palette).
const HATCH_ON_RGBA: [u8; 4] = [224, 150, 40, 255];

/// The "off" stripe color: a neutral light gray.
const HATCH_OFF_RGBA: [u8; 4] = [232, 232, 232, 255];

/// The single, fixed, deterministic placeholder image MEDIA-REQ-3 calls
/// for ("the placeholder paint is deterministic... so frames stay
/// bit-stable"): a 45-degree diagonal two-tone hatch, [`PLACEHOLDER_TILE_PX`]
/// square, fully opaque. Every call returns field-for-field identical
/// output — a pure function of no input at all, so determinism is a
/// property of the source, not something that needs re-checking per
/// call site (still pinned by [`tests::metafile_placeholder_is_deterministic_across_calls`]
/// rather than merely assumed).
///
/// Both stripe colors are fully opaque (`alpha == 255`), so
/// premultiplication is a provable no-op here too, the same "always
/// opaque, premultiply anyway for one shared policy" posture
/// [`crate::image::decode_jpeg`]'s own doc comment already establishes
/// for JPEG's no-alpha case — reusing [`crate::image::premultiply`]
/// directly rather than special-casing "skip it, it's a no-op here."
///
/// The hatch half only -- no text, see this module's own doc comment.
/// [`metafile_placeholder_with_label`] is the base layer this function
/// produces plus MEDIA-REQ-3's other half, and is what
/// `crate::render::decode_paintable_image` actually calls; this function
/// stays a separate, exported, font-bytes-free primitive for a caller
/// (this module's own test suite included) that wants the hatch alone.
#[must_use]
pub fn metafile_placeholder() -> ImagePaint {
    let side = PLACEHOLDER_TILE_PX;
    let mut straight = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            // Diagonal bands: constant along every anti-diagonal
            // (x + y == constant), the standard 45-degree hatch
            // construction — never a per-row or per-column-only
            // stripe, which a caller could mistake for a (non-
            // diagonal) simple gradient or a rendering artifact.
            let on_stripe = (x + y) % STRIPE_PERIOD_PX < STRIPE_PERIOD_PX / 2;
            let px = if on_stripe {
                HATCH_ON_RGBA
            } else {
                HATCH_OFF_RGBA
            };
            straight.extend_from_slice(&px);
        }
    }
    ImagePaint {
        width: side,
        height: side,
        premultiplied_rgba: crate::image::premultiply(&straight),
        // A synthesized placeholder tile has no authored `a:srcRect` to
        // begin with -- always the full, uncropped tile.
        crop: ImageCrop::NONE,
    }
}

/// The label's own fixed em size, hundredths of a point
/// (`GlyphRunPaint::sz_centipt`'s own unit) — `600` (6pt) is not an
/// arbitrary round number: at [`SCALE_FX_ONE`] it resolves to *exactly*
/// `8.0` device px (`600 * 127 = 76_200` EMU; `76_200 / EMU_PER_PX_AT_SCALE_1`
/// (`9_525`) `== 8.0` on the nose, no fractional remainder), small enough
/// that a three-character label ("EMF"/"WMF") comfortably fits inside
/// [`PLACEHOLDER_TILE_PX`] with margin on every side.
const LABEL_SZ_CENTIPT: i32 = 600;

/// The label's own fixed baseline position, device px down from the
/// tile's own top edge. A single fixed constant, not a per-font-metrics
/// computation: [`crate::glyph::font_summary`] exposes only
/// `units_per_em`/`glyph_count`, not ascent/descent, and pulling those in
/// just to vertically center a 3-character diagnostic label is not worth
/// the added surface — `21.0` is simply a reasonable middle-of-the-tile
/// placement for an 8px-em label, chosen once and pinned by this module's
/// own tests, not re-derived per call.
const LABEL_BASELINE_Y_PX: f32 = 21.0;

/// The label glyphs' own fixed paint color — a near-black, chosen purely
/// for maximum contrast against both hatch stripe colors ([`HATCH_ON_RGBA`]/
/// [`HATCH_OFF_RGBA`]) and matching neither, so the label reads as
/// unambiguously "on top of" the hatch rather than blending into it. No
/// normative meaning attaches to the exact shade, the same posture
/// [`HATCH_ON_RGBA`]'s own doc comment already takes for its hue.
const LABEL_COLOR: Rgba8 = Rgba8 {
    r: 20,
    g: 20,
    b: 20,
    a: 255,
};

/// The short literal [`metafile_placeholder_with_label`] paints for each
/// recognized container format — MEDIA-REQ-3's own "label naming the
/// asset class" phrase, read literally: the asset class's own short name,
/// not a longer sentence a 32px tile has no room for.
fn label_text(kind: MetafileKind) -> &'static str {
    match kind {
        MetafileKind::Emf => "EMF",
        MetafileKind::Wmf => "WMF",
    }
}

/// [`metafile_placeholder`] extended with MEDIA-REQ-3's other half: the
/// identical hatch tile as an unchanged base layer, then `kind`'s own
/// short label ([`label_text`]) shaped against `font_bytes` and painted
/// centered on top, through [`crate::render::paint_glyph_run`] — the same
/// glyph-outline paint mechanics an ordinary scene's own text already
/// uses, run against a standalone [`TinySkiaBackend`] allocated at this
/// module's own [`PLACEHOLDER_TILE_PX`] tile size rather than whatever
/// pixmap a real slide render happens to be using (this placeholder has
/// no `Slide`/`ResolvedScene` of its own to paint into — see this
/// module's own doc comment for why a byte-sniffed container format is
/// resolved this far downstream, well past where a real scene graph would
/// already exist).
///
/// `font_bytes` is never a font this crate selects on its own (ARCH-REQ-1:
/// `xenon-raster` -> `xenon-layout` only, never `xenon-core`, which is
/// what actually owns font bundling/selection) — it is whatever bytes the
/// caller already has in hand, the identical shared-default-font
/// parameter [`crate::render::decode_paintable_image`]'s own doc comment
/// describes threading through unchanged. Unparseable/empty `font_bytes`
/// (shaping or [`crate::glyph::font_summary`] failing) degrades
/// gracefully to the plain hatch with **no** label — never a panic, the
/// same REL-REQ-5 posture every other font-consuming call site in this
/// crate already takes — rather than a placeholder that silently omits
/// half of MEDIA-REQ-3's own requirement without any indication why.
///
/// Purely additive over [`metafile_placeholder`]: the hatch pixels this
/// function paints as its own base layer are the *exact* bytes
/// [`metafile_placeholder`] itself produces, blitted through
/// [`RasterBackend::fill_quad_image`] at a native 1:1, axis-aligned,
/// unrotated, uncropped tile-to-tile mapping — an identity affine
/// transform (`tiny_skia`'s own pattern-transform fast path, per
/// [`crate::backend`]'s own `image_filter_quality` doc comment), so every
/// hatch pixel a caller never overpaints with a glyph reaches the output
/// byte-for-byte unchanged, never resampled/blurred by the blit itself.
#[must_use]
pub fn metafile_placeholder_with_label(kind: MetafileKind, font_bytes: &[u8]) -> ImagePaint {
    let hatch = metafile_placeholder();
    paint_label_over_hatch(kind, font_bytes, &hatch).unwrap_or(hatch)
}

/// [`metafile_placeholder_with_label`]'s own real work, split out only so
/// its every early-`None` degrade path (unshapeable text, unparseable
/// font, a pixmap allocation failure defensively bounded-checked the same
/// way every other [`TinySkiaBackend::begin`] caller in this crate treats
/// it) can use plain `?` and fall through to the caller's own
/// `unwrap_or(hatch)` fallback, rather than repeating that fallback at
/// each individual failure site.
fn paint_label_over_hatch(kind: MetafileKind, font_bytes: &[u8], hatch: &ImagePaint) -> Option<ImagePaint> {
    let text = label_text(kind);
    let shaped = RustybuzzShaper.shape(font_bytes, text)?;
    if shaped.glyphs.is_empty() {
        return None;
    }
    let (upem, _glyph_count) = crate::glyph::font_summary(font_bytes)?;
    let sz_centipt = i64::from(LABEL_SZ_CENTIPT);

    // One rounding site for the whole run's width (this crate's own
    // "round once" discipline, [`crate::render::paint_glyph_run`]'s own
    // per-EMU-conversion posture applied here to a *sum* of font-unit
    // advances instead of a single value) -- summing raw font-design-unit
    // advances first, then converting the total once, rather than
    // converting each glyph's advance to EMU/px individually and summing
    // *those*, which would accumulate up to one rounding step of drift
    // per glyph.
    let total_advance_units: i64 = shaped.glyphs.iter().map(|g| g.x_advance).sum();
    let total_width_emu = advance_to_emu(total_advance_units, sz_centipt, upem);
    let total_width_px = emu_to_px_scaled(total_width_emu, SCALE_FX_ONE);
    #[allow(clippy::cast_precision_loss)]
    let side_f32 = PLACEHOLDER_TILE_PX as f32;
    #[allow(clippy::cast_precision_loss)]
    let total_width_px_f32 = total_width_px as f32;
    // Horizontal centering; `.max(0.0)` defensively floors an
    // (unreachable at this label's own fixed short text/size, but never
    // assumed) wider-than-the-tile run at the tile's own left edge rather
    // than a negative start position.
    let start_pen_x = ((side_f32 - total_width_px_f32) / 2.0).max(0.0);

    let glyphs = shaped
        .glyphs
        .iter()
        .map(|g| g.to_emu(sz_centipt, upem))
        .collect();
    let run = GlyphRunPaint {
        line_index: 0,
        sz_centipt: LABEL_SZ_CENTIPT,
        color: LABEL_COLOR,
        bold: false,
        italic: false,
        // `None`: shape/paint against `font_bytes` exactly as handed in,
        // the same "no per-run override" default every real caller with
        // no matched real weight file already falls back to.
        font_bytes: None,
        underline: TextDecoration::None,
        strike: TextDecoration::None,
        baseline_shift_pct1000: 0,
        // Both left unread here: `start_pen_x`/`shared_baseline_y`,
        // passed directly to `paint_glyph_run` below, already fully
        // determine this run's own single-line position -- see
        // `GlyphRunPaint::line_start_offset_emu`'s own doc comment for
        // why it is only ever consulted when `start_pen_x` is `None`.
        line_start_offset_emu: 0,
        line_top_offset_emu: 0,
        glyphs,
        shadow: None,
    };

    let side_i64 = i64::from(PLACEHOLDER_TILE_PX);
    let quad_px: [(i64, i64); 4] = [
        (0, 0),
        (side_i64, 0),
        (side_i64, side_i64),
        (0, side_i64),
    ];
    let full_tile = QuadPath {
        corners: [
            (0.0, 0.0),
            (side_f32, 0.0),
            (side_f32, side_f32),
            (0.0, side_f32),
        ],
    };

    let mut backend = TinySkiaBackend::default();
    // `begin`'s own `background` fill is immediately, fully overwritten
    // by the `fill_quad_image` blit just below (an opaque, native-1:1,
    // whole-tile image over a whole-tile quad) -- `Rgba8::WHITE` here is
    // an arbitrary placeholder value, not a color that ever reaches the
    // output.
    backend.begin(PLACEHOLDER_TILE_PX, PLACEHOLDER_TILE_PX, Rgba8::WHITE).ok()?;
    backend.fill_quad_image(&full_tile, hatch);
    crate::render::paint_glyph_run(
        &mut backend,
        &quad_px,
        &run,
        font_bytes,
        SCALE_FX_ONE,
        Some(start_pen_x),
        Some(LABEL_BASELINE_Y_PX),
    );
    let buf = backend.end().ok()?;
    Some(ImagePaint {
        width: buf.width,
        height: buf.height,
        premultiplied_rgba: buf.pixels,
        // Same rationale as `metafile_placeholder`'s own construction: a
        // synthesized tile has no authored `a:srcRect` to begin with.
        crop: ImageCrop::NONE,
    })
}

/// Side length, in pixels, of the placeholder tile [`ole_object_placeholder`]
/// builds — same role and same fixed size as [`PLACEHOLDER_TILE_PX`], see
/// that constant's own doc comment for why the exact size does not need to
/// match anything about the frame's own authored bounds.
pub const OLE_PLACEHOLDER_TILE_PX: u32 = 32;

/// Grid-line period, in placeholder-tile pixels — every eighth row/column
/// is a "line" pixel, the rest is background, tracing a plain graph-paper
/// grid (a common "framed content" visual idiom) rather than a diagonal
/// hatch.
const GRID_LINE_PERIOD_PX: u32 = 8;

/// The grid-line color: a steel blue.
const GRID_LINE_RGBA: [u8; 4] = [70, 110, 165, 255];

/// The grid background color: a pale blue-gray.
const GRID_BACKGROUND_RGBA: [u8; 4] = [225, 230, 236, 255];

/// SPEC-17's "OLE/embedded objects" asset-class row (the table: "framed
/// placeholder (GraphicFrame bounds)") plus the same MEDIA-REQ-3 "poster
/// honesty... deterministic (fixed hatch + label)" posture
/// [`metafile_placeholder`] already establishes for its own, byte-
/// recognized asset class — the genuinely different recognition mechanism
/// here (a `p:graphicFrame`'s already-mined `a:graphicData@uri`,
/// `xenon_core::shape_kind::slide_ole_object_ids`, never a byte sniff: an
/// OLE payload's own CFB/open-format bytes are opaque per the "OLE & chart
/// part inventories" section, so there is nothing to sniff even in
/// principle) is exactly why this is its own function rather than a
/// [`MetafileKind`] variant reusing the diagonal hatch: `p:graphicFrame`
/// has no `p:spPr` at all (`xenon_model::tree::GraphicFrame`'s own doc
/// comment), so before this function existed, an OLE-classified graphic
/// frame painted **nothing whatsoever** on a rendered slide — not even the
/// placeholder wrong, just silence indistinguishable from an empty region
/// of the slide. This closes that gap the same way [`metafile_placeholder`]
/// closed the EMF/WMF one: a deterministic, structured, non-flat pattern
/// painted across the frame's own resolved bounds instead of nothing.
///
/// A distinct crosshatch **grid** pattern (not the diagonal hatch) and a
/// distinct **blue-gray** palette (not the amber/gray metafile pair) —
/// deliberately, so the two placeholder kinds never read as "the same
/// unsupported-media mark" to anyone inspecting a rendered frame; SPEC-17's
/// own asset-class table gives EMF/WMF and OLE objects two different rows
/// for a reason, and a shared visual would blur that distinction back
/// together. No normative meaning attaches to the exact hue (same as
/// [`metafile_placeholder`]'s own note) — only the "recognizably different
/// from the other placeholder, and from any real authored content" property
/// is load-bearing. The single, fixed, deterministic image this returns —
/// [`OLE_PLACEHOLDER_TILE_PX`] square, fully opaque — is a pure function of
/// no input at all, so every call returns field-for-field identical output
/// (pinned by [`tests::ole_object_placeholder_is_deterministic_across_calls`],
/// the same property/test shape [`metafile_placeholder`]'s own doc comment
/// already establishes, rather than merely assumed).
#[must_use]
pub fn ole_object_placeholder() -> ImagePaint {
    let side = OLE_PLACEHOLDER_TILE_PX;
    let mut straight = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            // A plain axis-aligned grid: constant along every row/column
            // that is itself a multiple of the period, unlike
            // `metafile_placeholder`'s diagonal (x + y) construction —
            // deliberately a different geometric rule, not just a
            // different color pair, so the two placeholders cannot be
            // confused even by someone who only inspects the pattern's
            // *shape* rather than its exact colors.
            let on_line = x % GRID_LINE_PERIOD_PX == 0 || y % GRID_LINE_PERIOD_PX == 0;
            let px = if on_line {
                GRID_LINE_RGBA
            } else {
                GRID_BACKGROUND_RGBA
            };
            straight.extend_from_slice(&px);
        }
    }
    ImagePaint {
        width: side,
        height: side,
        premultiplied_rgba: crate::image::premultiply(&straight),
        // Same rationale as `metafile_placeholder`'s own construction,
        // just above: a synthesized tile has no `a:srcRect` to crop.
        crop: ImageCrop::NONE,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A real, structurally self-consistent minimal EMF: exactly an
    /// `ENHMETAHEADER` (88 bytes, the base/non-extended header size)
    /// followed by an `EMR_EOF` record (20 bytes) — `nBytes`/`nRecords`
    /// both correctly reflect the actual two-record, 108-byte file, not
    /// placeholder zeros, so this is a genuine (if content-free) EMF, not
    /// merely "the first 44 bytes an over-fitted check would want."
    fn build_minimal_emf() -> Vec<u8> {
        let mut out = Vec::new();
        // ENHMETAHEADER
        out.extend_from_slice(&1u32.to_le_bytes()); // iType = EMR_HEADER
        out.extend_from_slice(&88u32.to_le_bytes()); // nSize (base header)
        out.extend_from_slice(&0i32.to_le_bytes()); // rclBounds.left
        out.extend_from_slice(&0i32.to_le_bytes()); // rclBounds.top
        out.extend_from_slice(&100i32.to_le_bytes()); // rclBounds.right
        out.extend_from_slice(&100i32.to_le_bytes()); // rclBounds.bottom
        out.extend_from_slice(&0i32.to_le_bytes()); // rclFrame.left
        out.extend_from_slice(&0i32.to_le_bytes()); // rclFrame.top
        out.extend_from_slice(&2540i32.to_le_bytes()); // rclFrame.right (.01mm)
        out.extend_from_slice(&2540i32.to_le_bytes()); // rclFrame.bottom
        out.extend_from_slice(b" EMF"); // dSignature, ASCII rendering
        out.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // nVersion
        out.extend_from_slice(&108u32.to_le_bytes()); // nBytes (whole file)
        out.extend_from_slice(&2u32.to_le_bytes()); // nRecords
        out.extend_from_slice(&0u16.to_le_bytes()); // nHandles
        out.extend_from_slice(&0u16.to_le_bytes()); // sReserved
        out.extend_from_slice(&0u32.to_le_bytes()); // nDescription
        out.extend_from_slice(&0u32.to_le_bytes()); // offDescription
        out.extend_from_slice(&0u32.to_le_bytes()); // nPalEntries
        out.extend_from_slice(&1024i32.to_le_bytes()); // szlDevice.cx
        out.extend_from_slice(&768i32.to_le_bytes()); // szlDevice.cy
        out.extend_from_slice(&320i32.to_le_bytes()); // szlMillimeters.cx
        out.extend_from_slice(&240i32.to_le_bytes()); // szlMillimeters.cy
        assert_eq!(out.len(), 88, "sanity: base ENHMETAHEADER is 88 bytes");
        // EMR_EOF
        out.extend_from_slice(&14u32.to_le_bytes()); // iType = EMR_EOF
        out.extend_from_slice(&20u32.to_le_bytes()); // nSize
        out.extend_from_slice(&0u32.to_le_bytes()); // nPalEntries
        out.extend_from_slice(&16u32.to_le_bytes()); // offPalEntries
        out.extend_from_slice(&20u32.to_le_bytes()); // nSizeLast
        assert_eq!(out.len(), 108, "sanity: header + EOF is 108 bytes total");
        out
    }

    /// A real, extracted WMF header prefix (`01 00 09 00 ...`) — the
    /// exact first bytes `Test_Examples/pptx/lo_sd_activex_fontproperties
    /// .pptx`'s own `ppt/media/image1.wmf` (and every sibling `.wmf` part
    /// in that same deck, and in `lo_sd_activex_picture.pptx`) carries,
    /// confirmed by direct inspection of the real file this run — not
    /// invented, so this test's own "is this what real WMFs look like"
    /// claim is checked against real-world evidence, not merely the spec
    /// text.
    const REAL_BARE_WMF_PREFIX: [u8; 8] = [0x01, 0x00, 0x09, 0x00, 0x00, 0x03, 0xbc, 0x01];

    #[test]
    fn sniff_metafile_recognizes_a_real_shaped_emf() {
        let emf = build_minimal_emf();
        assert_eq!(sniff_metafile(&emf), Some(MetafileKind::Emf));
    }

    #[test]
    fn sniff_metafile_recognizes_a_real_extracted_wmf_header_prefix() {
        assert_eq!(
            sniff_metafile(&REAL_BARE_WMF_PREFIX),
            Some(MetafileKind::Wmf)
        );
    }

    #[test]
    fn sniff_metafile_recognizes_an_aldus_placeable_wmf() {
        let mut apm = WMF_PLACEABLE_MAGIC_LE.to_vec();
        apm.extend_from_slice(&[0u8; 18]); // rest of the placeable header, unread
        assert_eq!(sniff_metafile(&apm), Some(MetafileKind::Wmf));
    }

    #[test]
    fn sniff_metafile_rejects_a_real_png_signature() {
        let png_sig: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        assert_eq!(sniff_metafile(png_sig), None);
    }

    #[test]
    fn sniff_metafile_rejects_a_real_jpeg_signature() {
        assert_eq!(sniff_metafile(&[0xFF, 0xD8, 0xFF, 0xE0]), None);
    }

    #[test]
    fn sniff_metafile_rejects_empty_and_truncated_input() {
        assert_eq!(sniff_metafile(&[]), None);
        assert_eq!(sniff_metafile(&[1, 0, 0, 0]), None); // EMR type only, no signature
        assert_eq!(sniff_metafile(&REAL_BARE_WMF_PREFIX[..2]), None); // WMF, too short
    }

    /// A near-miss: `mtType` correct (1) but `mtHeaderSize` wrong — must
    /// not false-positive just because the first byte matches.
    #[test]
    fn sniff_metafile_rejects_wmf_type_with_wrong_header_size() {
        assert_eq!(sniff_metafile(&[0x01, 0x00, 0x05, 0x00]), None);
    }

    #[test]
    fn metafile_placeholder_is_deterministic_across_calls() {
        let first = metafile_placeholder();
        let second = metafile_placeholder();
        assert_eq!(first, second);
    }

    #[test]
    fn metafile_placeholder_has_the_declared_fixed_dimensions() {
        let image = metafile_placeholder();
        assert_eq!(image.width, PLACEHOLDER_TILE_PX);
        assert_eq!(image.height, PLACEHOLDER_TILE_PX);
        assert_eq!(
            image.premultiplied_rgba.len(),
            (PLACEHOLDER_TILE_PX * PLACEHOLDER_TILE_PX * 4) as usize
        );
    }

    /// Structure, not just presence: the hatch must genuinely vary
    /// (never collapse to one flat color a caller could confuse with an
    /// ordinary solid fill), and the variation must follow the
    /// documented 45-degree diagonal rule (constant along `x + y`), not
    /// merely "some pixels differ from others" in an unspecified layout.
    #[test]
    fn metafile_placeholder_is_a_genuine_diagonal_hatch_not_a_flat_fill() {
        let image = metafile_placeholder();
        let side = PLACEHOLDER_TILE_PX as usize;
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * side + x) * 4;
            [
                image.premultiplied_rgba[i],
                image.premultiplied_rgba[i + 1],
                image.premultiplied_rgba[i + 2],
                image.premultiplied_rgba[i + 3],
            ]
        };
        // Both colors actually appear (not a flat fill).
        assert_eq!(px(0, 0), HATCH_ON_RGBA, "(0,0): x+y=0 < 4 -> on-stripe");
        assert_eq!(px(4, 0), HATCH_OFF_RGBA, "(4,0): x+y=4, not < 4 -> off");
        // Same anti-diagonal (x + y constant) must match: (4,0) and
        // (0,4) and (2,2) all sum to 4.
        assert_eq!(
            px(4, 0),
            px(0, 4),
            "pixels sharing x+y must share the same stripe (diagonal, not \
             row- or column-only banding)"
        );
        assert_eq!(px(4, 0), px(2, 2));
        // A full period later (x + y = 12) must repeat the same phase as
        // x + y = 4 (both "off": 12 % 8 = 4, not < 4).
        assert_eq!(px(8, 4), px(4, 0), "the stripe period must repeat exactly");
        // Every pixel must be fully opaque (MEDIA-REQ-3 does not call for
        // a translucent placeholder).
        for y in 0..side {
            for x in 0..side {
                assert_eq!(px(x, y)[3], 255, "({x},{y}) must be fully opaque");
            }
        }
    }

    #[test]
    fn ole_object_placeholder_is_deterministic_across_calls() {
        let first = ole_object_placeholder();
        let second = ole_object_placeholder();
        assert_eq!(first, second);
    }

    #[test]
    fn ole_object_placeholder_has_the_declared_fixed_dimensions() {
        let image = ole_object_placeholder();
        assert_eq!(image.width, OLE_PLACEHOLDER_TILE_PX);
        assert_eq!(image.height, OLE_PLACEHOLDER_TILE_PX);
        assert_eq!(
            image.premultiplied_rgba.len(),
            (OLE_PLACEHOLDER_TILE_PX * OLE_PLACEHOLDER_TILE_PX * 4) as usize
        );
    }

    /// Structure, not just presence: the grid must genuinely vary (never
    /// collapse to one flat color a caller could confuse with an ordinary
    /// solid fill), must follow the documented axis-aligned grid rule (a
    /// pixel is "on" iff its `x` or `y` is a multiple of the period — not
    /// merely "some pixels differ"), and must be geometrically distinct
    /// from [`metafile_placeholder`]'s own diagonal rule: e.g. (4, 4) is
    /// off-diagonal-hatch-on (4+4=8, `8 % 8 == 0` -> the diagonal hatch's
    /// own "on" phase at that period) but grid-off (4 % 8 != 0 and
    /// 4 % 8 != 0), a concrete point where the two placeholders actually
    /// diverge, not just "use different constants."
    #[test]
    fn ole_object_placeholder_is_a_genuine_grid_not_a_flat_fill_or_the_metafile_hatch() {
        let image = ole_object_placeholder();
        let side = OLE_PLACEHOLDER_TILE_PX as usize;
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * side + x) * 4;
            [
                image.premultiplied_rgba[i],
                image.premultiplied_rgba[i + 1],
                image.premultiplied_rgba[i + 2],
                image.premultiplied_rgba[i + 3],
            ]
        };
        // Both colors actually appear (not a flat fill).
        assert_eq!(px(0, 0), GRID_LINE_RGBA, "(0,0): x%8==0 -> on-line");
        assert_eq!(
            px(4, 4),
            GRID_BACKGROUND_RGBA,
            "(4,4): neither x nor y is a multiple of 8"
        );
        // A row (y=0) is a full on-line row regardless of x.
        assert_eq!(
            px(3, 0),
            GRID_LINE_RGBA,
            "(3,0): y%8==0 -> on-line for the whole row"
        );
        // A column (x=8) is a full on-line column regardless of y.
        assert_eq!(
            px(8, 5),
            GRID_LINE_RGBA,
            "(8,5): x%8==0 -> on-line for the whole column"
        );
        // Period repeats exactly: (19, 3) and (3, 3) share the same phase
        // (neither coordinate is a multiple of 8 at either point: 19 % 8
        // == 3, 3 % 8 == 3), so both must be background.
        assert_eq!(px(19, 3), px(3, 3), "the grid period must repeat exactly");
        assert_eq!(px(19, 3), GRID_BACKGROUND_RGBA);
        // Every pixel must be fully opaque.
        for y in 0..side {
            for x in 0..side {
                assert_eq!(px(x, y)[3], 255, "({x},{y}) must be fully opaque");
            }
        }
        // The two placeholder kinds must never share a palette: neither
        // of this placeholder's own two colors may equal either of the
        // metafile hatch's own two colors, so a caller inspecting raw
        // pixel values (not just the geometric rule) can still tell the
        // two apart.
        for c in [GRID_LINE_RGBA, GRID_BACKGROUND_RGBA] {
            assert_ne!(
                c, HATCH_ON_RGBA,
                "palette must not collide with the metafile hatch"
            );
            assert_ne!(
                c, HATCH_OFF_RGBA,
                "palette must not collide with the metafile hatch"
            );
        }
    }

    /// The exact production font this engine bundles as its own default
    /// typeface (FONT-REQ-1's "single bundled font"; `xenon-core`'s own
    /// `assets/fonts/carlito/`, `crates/xenon-core/src/fonts.rs`), read
    /// directly rather than duplicated into this crate's own `tests/
    /// fixtures/` (this module's sibling `crate::image` tests' own
    /// convention for genuinely crate-local fixtures, `crate::image`'s
    /// `lo_sd_greysscale_image1.jpeg`/`python_pptx_test_slides_image1.gif`)
    /// because this *is* that asset's one canonical, licensed (its own
    /// sibling `OFL.txt`) copy -- duplicating a ~600KB binary here would
    /// only add a second copy to keep in sync. `include_bytes!` is a
    /// compile-time file read, not a Cargo dependency edge:
    /// `crates/xenon-core/tests/layer_check.rs`'s own ARCH-REQ-1
    /// enforcement only scans `Cargo.toml` `[dependencies]`/`[dev-
    /// dependencies]`/`[build-dependencies]` sections (that test's own
    /// doc comment), so this reference trips no layering violation -- and,
    /// being `#[cfg(test)]`-only, never reaches the real, non-test
    /// `xenon-raster` library artifact ARCH-REQ-1 actually governs (the
    /// same "font bytes are always caller-supplied, this crate never
    /// selects one" property [`metafile_placeholder_with_label`]'s own doc
    /// comment states holds for every *production* code path unchanged).
    ///
    /// Needed specifically because `font_test_data::AHEM` -- this module's
    /// own [`metafile_placeholder_with_label_paints_a_real_label_over_the_hatch`]
    /// test's font below, the same deterministic, every-glyph-a-filled-
    /// block test font this crate's other `glyph`/`render` test modules
    /// already lean on -- deliberately paints *every* character as the
    /// identical solid square (Ahem's whole design point, for letter-
    /// agnostic CSS box-model testing): shaping "EMF" and "WMF" through
    /// Ahem produces byte-for-byte *identical* rendered output, verified
    /// empirically while writing this test (both are three same-advance,
    /// same-outline glyphs). Proving the label's own pixels genuinely
    /// depend on which text was shaped needs a font whose glyphs actually
    /// differ by letter -- this one.
    const CARLITO_REGULAR: &[u8] =
        include_bytes!("../../xenon-core/assets/fonts/carlito/Carlito-Regular.ttf");

    /// MEDIA-REQ-3's other half ("hatch + label"), pinned as an observable
    /// property of [`metafile_placeholder_with_label`]'s own public output
    /// -- not just that [`paint_label_over_hatch`] happens to return
    /// `Some` internally. `font_test_data::AHEM` -- the same deterministic,
    /// every-glyph-a-filled-block test font this crate's own `glyph`/
    /// `render` test modules already lean on for exactly this "prove real
    /// glyph pixels landed" shape of assertion -- stands in for the real
    /// shared-default-font bytes a live caller would supply. This test
    /// covers everything Ahem's own uniform glyph shapes *can* show
    /// (label-changes-the-hatch, exact label color, corners untouched);
    /// [`metafile_placeholder_with_label_text_genuinely_depends_on_the_metafile_kind`]
    /// below covers the one property Ahem cannot ([`CARLITO_REGULAR`]'s
    /// own doc comment).
    #[test]
    fn metafile_placeholder_with_label_paints_a_real_label_over_the_hatch() {
        let hatch = metafile_placeholder();
        let labeled_emf =
            metafile_placeholder_with_label(MetafileKind::Emf, font_test_data::AHEM);
        let labeled_wmf =
            metafile_placeholder_with_label(MetafileKind::Wmf, font_test_data::AHEM);

        // Painting a label never changes the placeholder's own declared
        // fixed tile dimensions.
        for image in [&labeled_emf, &labeled_wmf] {
            assert_eq!(image.width, PLACEHOLDER_TILE_PX);
            assert_eq!(image.height, PLACEHOLDER_TILE_PX);
        }

        let side = PLACEHOLDER_TILE_PX as usize;
        let px = |buf: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * side + x) * 4;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        let label_rgba = [LABEL_COLOR.r, LABEL_COLOR.g, LABEL_COLOR.b, LABEL_COLOR.a];
        let count_label_pixels = |buf: &[u8]| -> usize {
            (0..side * side)
                .filter(|&i| buf[i * 4..i * 4 + 4] == label_rgba)
                .count()
        };

        // 1. The label must actually change pixels relative to the plain
        // hatch -- a no-op label would be indistinguishable from calling
        // `metafile_placeholder()` directly.
        assert_ne!(
            labeled_emf.premultiplied_rgba, hatch.premultiplied_rgba,
            "an EMF label shaped against real font bytes must change hatch pixels"
        );
        assert_ne!(
            labeled_wmf.premultiplied_rgba, hatch.premultiplied_rgba,
            "a WMF label shaped against real font bytes must change hatch pixels"
        );

        // 2. Some pixels must be the label's own exact paint color -- not
        // merely "some pixels differ" (a resampling artifact could also
        // produce that), the *specific* [`LABEL_COLOR`]
        // `paint_label_over_hatch` asks `paint_glyph_run` to paint with.
        let emf_label_px = count_label_pixels(&labeled_emf.premultiplied_rgba);
        let wmf_label_px = count_label_pixels(&labeled_wmf.premultiplied_rgba);
        assert!(
            emf_label_px > 0,
            "the EMF label must paint at least one exact-LABEL_COLOR pixel"
        );
        assert!(
            wmf_label_px > 0,
            "the WMF label must paint at least one exact-LABEL_COLOR pixel"
        );
        // A floor beyond "at least one": Ahem's own solid-block glyphs
        // (this test's own doc comment) should paint a real, legible
        // three-character label, not a single stray antialiased pixel a
        // pathological edge case could also produce.
        assert!(
            emf_label_px >= 8,
            "expected a real block-glyph label, not a sliver: {emf_label_px} pixels"
        );
        assert!(
            wmf_label_px >= 8,
            "expected a real block-glyph label, not a sliver: {wmf_label_px} pixels"
        );

        // 3. The corners stay pure hatch: the label is horizontally
        // centered (`paint_label_over_hatch`'s own `start_pen_x`
        // centering) and sits at a fixed baseline well clear of the
        // tile's own edges, so every corner must survive untouched,
        // byte-for-byte identical to the plain hatch at that same
        // coordinate.
        let corners = [(0, 0), (side - 1, 0), (0, side - 1), (side - 1, side - 1)];
        for &(x, y) in &corners {
            assert_eq!(
                px(&labeled_emf.premultiplied_rgba, x, y),
                px(&hatch.premultiplied_rgba, x, y),
                "EMF label corner ({x},{y}) must stay pure hatch"
            );
            assert_eq!(
                px(&labeled_wmf.premultiplied_rgba, x, y),
                px(&hatch.premultiplied_rgba, x, y),
                "WMF label corner ({x},{y}) must stay pure hatch"
            );
        }

        // Deliberately NOT asserted here: "EMF" vs "WMF" pixel
        // difference. Ahem's own uniform glyph shapes make that
        // assertion false for this specific font (see
        // [`CARLITO_REGULAR`]'s own doc comment for the empirical
        // reason) -- [`metafile_placeholder_with_label_text_genuinely_depends_on_the_metafile_kind`]
        // below is where that property is actually pinned.
    }

    /// The complement to
    /// [`metafile_placeholder_with_label_paints_a_real_label_over_the_hatch`]'s
    /// own Ahem-based coverage: proves the label's own pixels genuinely
    /// depend on which [`MetafileKind`] was painted, using
    /// [`CARLITO_REGULAR`] (real, per-letter-distinct outlines) precisely
    /// because Ahem cannot show this (that constant's own doc comment).
    /// Also re-checks the two properties that must hold regardless of
    /// which real font is handed in -- changes something relative to the
    /// plain hatch, and leaves the corners alone -- so this test stands on
    /// its own rather than depending on the Ahem test's own font choice.
    #[test]
    fn metafile_placeholder_with_label_text_genuinely_depends_on_the_metafile_kind() {
        let hatch = metafile_placeholder();
        let labeled_emf = metafile_placeholder_with_label(MetafileKind::Emf, CARLITO_REGULAR);
        let labeled_wmf = metafile_placeholder_with_label(MetafileKind::Wmf, CARLITO_REGULAR);

        assert_ne!(
            labeled_emf.premultiplied_rgba, hatch.premultiplied_rgba,
            "an EMF label shaped against a real font must change hatch pixels"
        );
        assert_ne!(
            labeled_wmf.premultiplied_rgba, hatch.premultiplied_rgba,
            "a WMF label shaped against a real font must change hatch pixels"
        );

        let side = PLACEHOLDER_TILE_PX as usize;
        let px = |buf: &[u8], x: usize, y: usize| -> [u8; 4] {
            let i = (y * side + x) * 4;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        for &(x, y) in &[(0, 0), (side - 1, 0), (0, side - 1), (side - 1, side - 1)] {
            assert_eq!(
                px(&labeled_emf.premultiplied_rgba, x, y),
                px(&hatch.premultiplied_rgba, x, y),
                "EMF label corner ({x},{y}) must stay pure hatch"
            );
            assert_eq!(
                px(&labeled_wmf.premultiplied_rgba, x, y),
                px(&hatch.premultiplied_rgba, x, y),
                "WMF label corner ({x},{y}) must stay pure hatch"
            );
        }

        // The core property this test exists to pin: different text
        // ("EMF" vs "WMF") shaped against a font with real per-letter
        // outlines must not collapse to the same rendered pixels.
        assert_ne!(
            labeled_emf.premultiplied_rgba, labeled_wmf.premultiplied_rgba,
            "the EMF and WMF labels must paint different pixels when shaped \
             against a font whose glyphs actually differ by letter"
        );
    }
}
