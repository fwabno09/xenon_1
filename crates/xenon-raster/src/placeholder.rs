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
//! from the still-genuinely-out-of-scope GIF/BMP/TIFF/WebP raster
//! sub-formats, which stay exactly as blank as before this module —
//! see [`sniff_metafile`]'s own doc comment for why only EMF/WMF are
//! recognized here).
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
//! **Not yet implemented, honestly**: MEDIA-REQ-3 asks for "hatch +
//! label"; this module ships the hatch only. A text label naming the
//! asset class (e.g. "EMF") would need glyph shaping/painting wired into
//! this same call site, a real but separable follow-up left for a future
//! slice rather than rushed into this one.

use crate::backend::ImagePaint;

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
/// still-genuinely-unhandled raster sub-formats** (GIF/BMP/TIFF/WebP):
/// SPEC-17's asset-class table gives raster images and metafiles two
/// *different* policy rows, and this function's whole job is telling
/// those two rows apart by container signature — it is not, and must
/// never become, a general "is this some unsupported format" catch-all.
/// A truncated/empty slice, or one belonging to neither recognized
/// signature (including a real PNG/JPEG/GIF/BMP header), returns `None`.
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
    }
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
    }
}

/// Side length, in pixels, of the placeholder tile [`video_placeholder`]
/// builds — same role and same fixed size as [`PLACEHOLDER_TILE_PX`]/
/// [`OLE_PLACEHOLDER_TILE_PX`]; see [`PLACEHOLDER_TILE_PX`]'s own doc
/// comment for why the exact size does not need to match anything about
/// the shape's own authored bounds.
pub const VIDEO_PLACEHOLDER_TILE_PX: u32 = 32;

/// Vertical-stripe period, in placeholder-tile pixels — four columns "on",
/// four "off" per cycle, varying with `x` alone (never `y`) so this
/// pattern is geometrically distinct from both [`metafile_placeholder`]'s
/// diagonal hatch (constant along `x + y`) and [`ole_object_placeholder`]'s
/// axis-aligned grid (constant when *either* coordinate hits the period).
const VIDEO_STRIPE_PERIOD_PX: u32 = 8;

/// The "on" stripe color: a deep teal, distinct from both the metafile
/// hatch's amber/gray pair and the OLE grid's steel-blue/pale-blue-gray
/// pair (checked directly by
/// [`tests::video_placeholder_palette_never_collides_with_the_other_two_placeholders`]).
const VIDEO_STRIPE_ON_RGBA: [u8; 4] = [20, 92, 88, 255];

/// The "off" stripe color: a pale mint.
const VIDEO_STRIPE_OFF_RGBA: [u8; 4] = [212, 235, 232, 255];

/// SPEC-17's "Video" asset-class row (the table: "poster policy:
/// placeholder rect (no stream decode, no frame extraction --- D14/D3)")
/// plus the v1.9 "Video/audio" per-format-policy subsection's own
/// "v0.1 renders the placeholder glyph + bounds (never the posterFrame
/// pixels -- that would require decode)" -- the same MEDIA-REQ-3 "poster
/// honesty... deterministic (fixed hatch + label)" posture
/// [`metafile_placeholder`]/[`ole_object_placeholder`] already establish
/// for their own asset classes, for the genuinely different recognition
/// mechanism [`crate::render::paint_scene`]'s own doc comment describes:
/// a `p:pic` a caller has already classified as video
/// ([`xenon_core::shape_kind::slide_video_object_ids`], a marker mined
/// from `p:nvPicPr/p:nvPr/a:videoFile`, never a byte sniff of the
/// picture's own blip bytes) skips the ordinary PNG/JPEG/metafile decode
/// dispatch entirely and always paints this pattern instead -- even when
/// the picture's own `p:blipFill` poster-frame blip is a perfectly real,
/// decodable PNG or JPEG (SPEC-17's own policy is that the poster's real
/// pixels are never painted in v0.1, precisely because painting them
/// would be a decode this engine has not sanctioned for this asset class).
///
/// A distinct **vertical-stripe** geometry (not the metafile's diagonal
/// hatch, not the OLE grid) and a distinct **teal/mint** palette --
/// deliberately, so all three placeholder kinds stay visually and
/// programmatically distinguishable from each other and from any real
/// authored content, the same reasoning [`ole_object_placeholder`]'s own
/// doc comment already gives for its own choice of a different pattern
/// than [`metafile_placeholder`]. The single, fixed, deterministic image
/// this returns -- [`VIDEO_PLACEHOLDER_TILE_PX`] square, fully opaque --
/// is a pure function of no input at all, so every call returns
/// field-for-field identical output (pinned by
/// [`tests::video_placeholder_is_deterministic_across_calls`]).
///
/// **Not yet implemented, honestly**: same as the other two placeholders
/// in this module, MEDIA-REQ-3 asks for "hatch + label"; this ships the
/// stripe pattern only, no text label naming the asset class.
#[must_use]
pub fn video_placeholder() -> ImagePaint {
    let side = VIDEO_PLACEHOLDER_TILE_PX;
    let mut straight = Vec::with_capacity((side * side * 4) as usize);
    for _y in 0..side {
        for x in 0..side {
            let on_stripe = x % VIDEO_STRIPE_PERIOD_PX < VIDEO_STRIPE_PERIOD_PX / 2;
            let px = if on_stripe {
                VIDEO_STRIPE_ON_RGBA
            } else {
                VIDEO_STRIPE_OFF_RGBA
            };
            straight.extend_from_slice(&px);
        }
    }
    ImagePaint {
        width: side,
        height: side,
        premultiplied_rgba: crate::image::premultiply(&straight),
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

    #[test]
    fn video_placeholder_is_deterministic_across_calls() {
        let first = video_placeholder();
        let second = video_placeholder();
        assert_eq!(first, second);
    }

    #[test]
    fn video_placeholder_has_the_declared_fixed_dimensions() {
        let image = video_placeholder();
        assert_eq!(image.width, VIDEO_PLACEHOLDER_TILE_PX);
        assert_eq!(image.height, VIDEO_PLACEHOLDER_TILE_PX);
        assert_eq!(
            image.premultiplied_rgba.len(),
            (VIDEO_PLACEHOLDER_TILE_PX * VIDEO_PLACEHOLDER_TILE_PX * 4) as usize
        );
    }

    /// Structure, not just presence: the stripe must genuinely vary
    /// (never collapse to one flat color), must follow the documented
    /// vertical-stripe rule (a pixel's "on"-ness depends on `x` alone,
    /// never `y`), and must be geometrically distinct from both
    /// [`metafile_placeholder`]'s diagonal hatch and
    /// [`ole_object_placeholder`]'s axis-aligned grid: e.g. `(0, 0)` and
    /// `(0, 7)` share the same `x` (0, on-stripe) but differ in `y` --
    /// both must still be "on," a concrete point where a diagonal-hatch
    /// rule (which varies with `x + y`) or a grid rule (which also
    /// depends on `y % period`) would disagree with this pattern.
    #[test]
    fn video_placeholder_is_a_genuine_vertical_stripe_not_a_flat_fill_or_the_other_two_patterns() {
        let image = video_placeholder();
        let side = VIDEO_PLACEHOLDER_TILE_PX as usize;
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
        assert_eq!(px(0, 0), VIDEO_STRIPE_ON_RGBA, "(0,0): x%8=0 < 4 -> on");
        assert_eq!(
            px(4, 0),
            VIDEO_STRIPE_OFF_RGBA,
            "(4,0): x%8=4, not<4 -> off"
        );
        // Fixed x, varying y: must stay constant -- the "varies with x
        // alone" property, the one thing that distinguishes this pattern
        // from both the diagonal hatch and the grid.
        assert_eq!(
            px(0, 0),
            px(0, 7),
            "same x, different y must share the same stripe (vertical, not \
             diagonal or grid-lined)"
        );
        assert_eq!(px(4, 0), px(4, 7));
        // A full period later (x = 8) must repeat the same phase as x = 0.
        assert_eq!(px(8, 3), px(0, 3), "the stripe period must repeat exactly");
        // Every pixel must be fully opaque.
        for y in 0..side {
            for x in 0..side {
                assert_eq!(px(x, y)[3], 255, "({x},{y}) must be fully opaque");
            }
        }
    }

    #[test]
    fn video_placeholder_palette_never_collides_with_the_other_two_placeholders() {
        for c in [VIDEO_STRIPE_ON_RGBA, VIDEO_STRIPE_OFF_RGBA] {
            assert_ne!(c, HATCH_ON_RGBA, "must not collide with the metafile hatch");
            assert_ne!(
                c, HATCH_OFF_RGBA,
                "must not collide with the metafile hatch"
            );
            assert_ne!(c, GRID_LINE_RGBA, "must not collide with the OLE grid");
            assert_ne!(
                c, GRID_BACKGROUND_RGBA,
                "must not collide with the OLE grid"
            );
        }
    }
}
