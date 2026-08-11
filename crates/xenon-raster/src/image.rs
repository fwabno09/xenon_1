//! Raster-image decode (SPEC-17's own MEDIA-REQ-1 asset-class policy
//! table row for "Raster images", promoted from "not decoded" to
//! "decoded" for **PNG**, then **JPEG**, across two rounds —
//! `docs/decisions/media-intake-001-png-raster-decode.md` (PNG) and
//! `docs/decisions/media-intake-002-jpeg-raster-decode.md` (JPEG, plus
//! its own companion crate audit,
//! `docs/decisions/dep-intake-008-zune-jpeg.md`) record the full
//! MEDIA-REQ-4 sandboxing-checklist accounting for each, including what
//! is and is not covered).
//!
//! **Scope, stated plainly**: PNG ([`decode_png`]) and JPEG
//! ([`decode_jpeg`]), each its own independent, format-specific
//! function — this module does not attempt to sniff or dispatch on
//! format itself at all (that dispatch, "try PNG then JPEG," lives at
//! `xenon_raster::render`'s own paint-time call site, not here). GIF/
//! BMP/TIFF/WebP all stay MEDIA-REQ-1's placeholder posture, unchanged.
//! Both decoders share this module's REL-REQ-5 posture: fail closed
//! (`None`) on any bytes that are not a well-formed, decodable image of
//! their own respective format — never panic, never fabricate.
//!
//! **Resource ceiling (MEDIA-REQ-4(e))**: both decoders reject, before
//! allocating any decode buffer, any image whose declared
//! `width * height` exceeds the same shared [`MAX_DECODED_PIXELS`] (100
//! megapixels, the exact number MEDIA-REQ-4 itself states as the
//! default) — [`decode_png`] checks it from the header (`read_info`)
//! before the expensive `next_frame` call, [`decode_jpeg`] checks it
//! from the header (`decode_headers`) before the expensive `decode`
//! call. [`png::Decoder::set_limits`] additionally bounds `decode_png`'s
//! own decoder's internal intermediate allocations as defense-in-depth,
//! not just the final output size; `decode_jpeg` leaves `zune_jpeg`'s
//! own `DecoderOptions::max_scans` at its sane library default (100) as
//! its own analogous defense-in-depth layer against a progressive-JPEG
//! scan-count DoS vector, rather than disabling it (see [`decode_jpeg`]'s
//! own doc comment for the full account).

use crate::backend::{ImageCrop, ImagePaint};

/// MEDIA-REQ-4(e)'s own stated default pixel-count budget.
pub const MAX_DECODED_PIXELS: u64 = 100_000_000;

/// The same budget, in bytes, used for [`png::Decoder::set_limits`] —
/// `MAX_DECODED_PIXELS` RGBA8 pixels' worth (4 bytes each), a defense-
/// in-depth ceiling on the decoder's *own* internal allocations (row
/// buffers, the deflate window), independent of the header-declared-
/// dimensions check this module also performs up front.
const MAX_DECODE_BYTES: usize = 400_000_000;

/// Decode `png_bytes` into straight-alpha RGBA8, then convert to the
/// **premultiplied** RGBA8 [`tiny_skia::PixmapRef::from_bytes`] requires
/// (its own doc comment: "the data is assumed to have premultiplied RGBA
/// pixels") — `r' = r * a / 255` per channel (integer, rounded down;
/// this is the one sanctioned "raster backend call boundary" float/pixel
/// exception this workspace's own B.2 guardrails already carve out for
/// paint-time color math, same posture `xenon_layout::color`'s own gamma
/// math takes, though this particular conversion needs no float at all).
///
/// `None` on: unparseable/truncated bytes, a bit depth other than 8 (16-
/// bit PNGs are downsampled to 8 via [`png::Transformations::
/// normalize_to_color8`], so this should not occur for a source PNG that
/// itself declares 8-bit — a stricter-than-necessary but honestly-scoped
/// choice, not attempted), or `width * height` exceeding
/// [`MAX_DECODED_PIXELS`] — REL-REQ-5 discipline throughout: never
/// panic, never fabricate a plausible-looking image from bytes that
/// aren't really a decodable PNG.
#[must_use]
pub fn decode_png(png_bytes: &[u8]) -> Option<ImagePaint> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_limits(png::Limits {
        bytes: MAX_DECODE_BYTES,
    });
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let pixel_count = u64::from(info.width) * u64::from(info.height);
    if pixel_count == 0 || pixel_count > MAX_DECODED_PIXELS {
        return None;
    }

    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let output_info = reader.next_frame(&mut buf).ok()?;
    if output_info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let width = output_info.width;
    let height = output_info.height;
    let straight_rgba =
        to_straight_rgba8(&buf[..output_info.buffer_size()], output_info.color_type)?;

    Some(ImagePaint {
        width,
        height,
        premultiplied_rgba: premultiply(&straight_rgba),
        // This function decodes raw bytes only -- it has no access to the
        // owning shape's own `p:blipFill/a:srcRect` (a model-layer fact,
        // ARCH-REQ-1 layering keeps this crate from ever seeing it), so
        // it can never resolve a real crop itself. `ImageCrop::NONE` is
        // this field's own documented default for exactly that case
        // (`ImagePaint::crop`'s own doc comment) -- a caller that *does*
        // have a resolved crop overwrites this field before painting;
        // none does yet (a pre-existing, disclosed gap this fix does not
        // close -- see this crate's own git history for the `a:srcRect`
        // model-layer wiring landing separately from its raster-side
        // consumer).
        crop: ImageCrop::NONE,
    })
}

/// Decode `jpeg_bytes` into premultiplied RGBA8, the direct JPEG sibling
/// of [`decode_png`] — same module, same [`MAX_DECODED_PIXELS`] budget
/// (shared, not duplicated per format), same [`ImagePaint`] output type,
/// same `None`-on-anything-not-cleanly-decodable REL-REQ-5 contract
/// (never panic, never fabricate a plausible-looking image from bytes
/// that aren't really a decodable JPEG). Design authority:
/// `docs/decisions/media-intake-002-jpeg-raster-decode.md` (the
/// MEDIA-REQ-4 sandboxing-checklist scoring for *using* this decoder on
/// untrusted, embedded bytes) and
/// `docs/decisions/dep-intake-008-zune-jpeg.md` (the crate audit itself
/// — licence, maintenance, unsafe surface, determinism, pins).
///
/// **Dependency safety note, load-bearing, not incidental**: this
/// function's own safety rests on this crate's own `Cargo.toml` pin,
/// `zune-jpeg = { workspace = true }` resolving to exactly `0.5.15` with
/// `default-features = false, features = ["std"]`. That feature pin
/// disables `zune-jpeg`'s own default `x86`/`neon` SIMD-acceleration
/// features, which removes every one of its (96, per
/// `dep-intake-008-zune-jpeg.md` §4) `unsafe` occurrences from the
/// compiled artifact — every single one lives inside those two
/// feature-gated modules and simply does not exist in the binary
/// otherwise. This is a de facto `forbid(unsafe_code)` outcome achieved
/// through Cargo feature selection, not the crate's own unconditional
/// attribute (unlike [`png`], which is `#![forbid(unsafe_code)]`
/// unconditionally regardless of its feature set) — a real, narrower
/// property than `decode_png`'s own dependency enjoys, and one a future
/// edit to this workspace's feature flags for `zune-jpeg` would need to
/// re-verify, not assume still holds.
///
/// **No alpha channel**: baseline JFIF JPEG carries no alpha channel at
/// all, so every pixel this function decodes is fully opaque by
/// construction — the straight-RGB8 bytes `zune_jpeg` returns are widened
/// to straight RGBA8 by appending a constant `255` alpha byte per pixel,
/// then still routed through the same shared [`premultiply`] helper
/// [`decode_png`] uses (premultiplying an always-255 alpha is a
/// mathematical no-op, expected and fine, not a sign anything is wrong —
/// this keeps "one premultiplication policy for this whole module" a
/// real property of the code, not an accident of which format happens to
/// have alpha).
///
/// **Resource ceiling (MEDIA-REQ-4(e))**: [`zune_jpeg::JpegDecoder::
/// decode_headers`] parses only the `SOF` marker (width/height), not the
/// entropy-coded scan data — `width * height` is checked against the
/// *same* shared [`MAX_DECODED_PIXELS`] budget [`decode_png`] already
/// enforces (not duplicated per format) and rejected, before the
/// expensive [`zune_jpeg::JpegDecoder::decode`] call is ever made,
/// mirroring `decode_png`'s own header-check-before-alloc structure
/// exactly. `zune_jpeg`'s own `DecoderOptions::max_scans` is left at its
/// sane library default (100 — a real, upstream-provided mitigation
/// against a progressive-JPEG scan-count DoS vector PNG has no
/// equivalent of) rather than disabled: this function never calls
/// `jpeg_set_max_scans`, so the default already applies via
/// [`zune_jpeg::JpegDecoder::new`]'s own internal `DecoderOptions::
/// default()`.
///
/// `None` on: unparseable/truncated bytes, `width * height` exceeding
/// [`MAX_DECODED_PIXELS`], or a decoded buffer whose length does not
/// equal `width * height * 3` (the expected straight-RGB8 byte count —
/// REL-REQ-5: never read out of bounds, never fabricate, the same
/// posture [`decode_png`] takes checking `output_info.bit_depth` before
/// trusting its own decode buffer).
#[must_use]
pub fn decode_jpeg(jpeg_bytes: &[u8]) -> Option<ImagePaint> {
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg_bytes));
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let pixel_count = u64::from(info.width) * u64::from(info.height);
    if pixel_count == 0 || pixel_count > MAX_DECODED_PIXELS {
        return None;
    }

    let straight_rgb = decoder.decode().ok()?;
    let width = u32::from(info.width);
    let height = u32::from(info.height);
    let expected_len = (width as usize) * (height as usize) * 3;
    if straight_rgb.len() != expected_len {
        return None;
    }
    // Reuses `to_straight_rgba8`'s own `Rgb` arm directly: JPEG's
    // straight-RGB8 -> straight-RGBA8-with-255-alpha transform is
    // byte-for-byte the identical logic PNG's own no-alpha RGB case
    // already needs, regardless of which format the bytes actually came
    // from -- not a near-duplicate worth writing twice.
    let straight_rgba = to_straight_rgba8(&straight_rgb, png::ColorType::Rgb)?;

    Some(ImagePaint {
        width,
        height,
        premultiplied_rgba: premultiply(&straight_rgba),
        // See `decode_png`'s own identical field, just above -- same
        // reasoning applies unchanged.
        crop: ImageCrop::NONE,
    })
}

/// `data` (already bit-depth-8, per [`png::Transformations::
/// normalize_to_color8`]) in its own decoded `color_type`, expanded to
/// straight (non-premultiplied) RGBA8 — the same four-way match
/// `tiny_skia::Pixmap::decode_png` itself uses internally for the
/// identical conversion (that method is unavailable here: this
/// workspace's own `tiny-skia` feature pin does not enable
/// `png-format`, a deliberate, narrower Cargo.toml surface than
/// enabling it would need — see this module's own doc comment for why
/// this crate owns PNG decode directly instead).
fn to_straight_rgba8(data: &[u8], color_type: png::ColorType) -> Option<Vec<u8>> {
    match color_type {
        png::ColorType::Rgba => Some(data.to_vec()),
        png::ColorType::Rgb => Some(
            data.chunks_exact(3)
                .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
                .collect(),
        ),
        png::ColorType::GrayscaleAlpha => Some(
            data.chunks_exact(2)
                .flat_map(|ga| [ga[0], ga[0], ga[0], ga[1]])
                .collect(),
        ),
        png::ColorType::Grayscale => Some(data.iter().flat_map(|&g| [g, g, g, 255]).collect()),
        // Expanded away by `normalize_to_color8` for a well-formed
        // stream; a decoder that still reports Indexed here is treated
        // as an unsupported/anomalous case, not guessed at.
        png::ColorType::Indexed => None,
    }
}

/// Straight RGBA8 -> premultiplied RGBA8: `c' = c * a / 255` per RGB
/// channel (integer division, rounds down), alpha unchanged.
///
/// `pub(crate)`, not private: [`crate::placeholder::metafile_placeholder`]
/// (SPEC-17 MEDIA-REQ-3's deterministic hatch placeholder for recognized-
/// but-undecodable metafile bytes) reuses this exact helper too, keeping
/// "one premultiplication policy for the whole crate" a real property
/// rather than a per-module accident, the same posture this module's own
/// doc comment already claims for [`decode_png`]/[`decode_jpeg`] sharing
/// it.
pub(crate) fn premultiply(straight_rgba: &[u8]) -> Vec<u8> {
    straight_rgba
        .chunks_exact(4)
        .flat_map(|p| {
            let a = u16::from(p[3]);
            let mul = |c: u8| (u16::from(c) * a / 255) as u8;
            [mul(p[0]), mul(p[1]), mul(p[2]), p[3]]
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Hand-encodes a tiny PNG in memory (via the already-approved `png`
    /// encoder this crate's own `render.rs` already uses for output) so
    /// this test needs no external fixture file — a self-contained round
    /// trip through this workspace's own already-vetted encoder.
    fn encode_test_png(width: u32, height: u32, rgba8: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            writer.write_image_data(rgba8).expect("valid image data");
        }
        out
    }

    #[test]
    fn decode_png_round_trips_a_real_rgba_image() {
        // 2x2: opaque red, opaque green, opaque blue, transparent black.
        let pixels: [u8; 16] = [
            255, 0, 0, 255, //
            0, 255, 0, 255, //
            0, 0, 255, 255, //
            0, 0, 0, 0, //
        ];
        let png_bytes = encode_test_png(2, 2, &pixels);
        let image = decode_png(&png_bytes).expect("a real, well-formed PNG must decode");
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(image.premultiplied_rgba.len(), 16);
        // Opaque pixels are unchanged by premultiplication (alpha=255).
        assert_eq!(&image.premultiplied_rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&image.premultiplied_rgba[4..8], &[0, 255, 0, 255]);
        assert_eq!(&image.premultiplied_rgba[8..12], &[0, 0, 255, 255]);
        // Fully transparent: premultiplied RGB collapses to 0 regardless
        // of the (already-zero here) straight RGB, alpha stays 0.
        assert_eq!(&image.premultiplied_rgba[12..16], &[0, 0, 0, 0]);
    }

    #[test]
    fn decode_png_premultiplies_a_genuinely_partial_alpha_pixel() {
        // A single pixel: straight RGB (200, 100, 50), alpha 128 (~50%).
        // Premultiplied: floor(200*128/255)=100, floor(100*128/255)=50,
        // floor(50*128/255)=25 -- independently hand-computed, not just
        // re-deriving the function's own formula.
        let pixels: [u8; 4] = [200, 100, 50, 128];
        let png_bytes = encode_test_png(1, 1, &pixels);
        let image = decode_png(&png_bytes).expect("decodes");
        assert_eq!(image.premultiplied_rgba, vec![100, 50, 25, 128]);
    }

    #[test]
    fn decode_png_handles_rgb_with_no_alpha_channel_as_fully_opaque() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("valid header");
            writer
                .write_image_data(&[10, 20, 30])
                .expect("valid image data");
        }
        let image = decode_png(&out).expect("a real RGB (no-alpha) PNG must decode");
        assert_eq!(
            image.premultiplied_rgba,
            vec![10, 20, 30, 255],
            "opaque alpha=255 means premultiplication is a no-op on RGB"
        );
    }

    /// `to_straight_rgba8`'s own `Indexed => None` arm is only ever
    /// reached if `png::Transformations::normalize_to_color8`'s own
    /// `EXPAND` flag somehow failed to convert a real indexed/palette
    /// PNG to direct color first — this test proves the actual, common
    /// real-world case (many optimized/office-embedded PNGs are
    /// palette-based) decodes correctly end to end, rather than only
    /// ever exercising the already-expanded Rgb/Rgba/Grayscale paths.
    #[test]
    fn decode_png_expands_a_real_indexed_palette_image_to_the_correct_rgba() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 2, 2);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            // Palette: index 0 = red, index 1 = green (RGB triplets).
            encoder.set_palette(vec![255u8, 0, 0, 0, 255, 0]);
            let mut writer = encoder.write_header().expect("valid header");
            // 2x2 pixel indices: red, green, green, red.
            writer
                .write_image_data(&[0u8, 1, 1, 0])
                .expect("valid image data");
        }
        let image = decode_png(&out).expect("a real indexed/palette PNG must decode");
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(
            image.premultiplied_rgba,
            vec![
                255, 0, 0, 255, // index 0 -> red, opaque (EXPAND adds full alpha)
                0, 255, 0, 255, // index 1 -> green
                0, 255, 0, 255, // index 1 -> green
                255, 0, 0, 255, // index 0 -> red
            ],
            "palette indices must resolve to their own real RGB entries, \
             not be misread as raw color values or dropped"
        );
    }

    #[test]
    fn decode_png_returns_none_for_unparseable_bytes() {
        assert!(decode_png(&[]).is_none());
        assert!(decode_png(b"not a png").is_none());
        // A real PNG signature with nothing real after it.
        assert!(decode_png(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]).is_none());
    }

    #[test]
    fn decode_png_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating() {
        // A crafted IHDR declaring a pixel count just over the ceiling —
        // built by hand (not the real encoder, which would refuse to
        // write image data this large without actually providing it)
        // to prove the *header-declared* dimensions are checked before
        // any decode buffer is allocated, the MEDIA-REQ-4(e) mitigation
        // this module's own doc comment describes.
        let mut png_bytes = Vec::new();
        png_bytes.extend_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        let width: u32 = 20_000;
        let height: u32 = 20_000; // 400,000,000 px > MAX_DECODED_PIXELS
        let mut ihdr_data = Vec::new();
        ihdr_data.extend_from_slice(&width.to_be_bytes());
        ihdr_data.extend_from_slice(&height.to_be_bytes());
        ihdr_data.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
        push_chunk(&mut png_bytes, b"IHDR", &ihdr_data);
        push_chunk(&mut png_bytes, b"IEND", &[]);

        assert!(
            u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS,
            "sanity: this test's own crafted dimensions must exceed the budget"
        );
        assert!(
            decode_png(&png_bytes).is_none(),
            "an image declaring more pixels than MAX_DECODED_PIXELS must be \
             rejected, not decoded"
        );
    }

    /// Minimal PNG chunk writer (length + type + data + CRC32) for the
    /// one hand-crafted-header test above — this module has no other
    /// need to construct raw PNG bytes itself (every other test uses the
    /// real `png::Encoder`). `crc32_ieee` is a small, self-contained,
    /// independently-verified implementation (see its own test) rather
    /// than a new dependency for one test's own fixture-building need.
    fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
        let len = u32::try_from(data.len()).expect("test data fits u32");
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        let mut crc_input = Vec::with_capacity(chunk_type.len() + data.len());
        crc_input.extend_from_slice(chunk_type);
        crc_input.extend_from_slice(data);
        out.extend_from_slice(&crc32_ieee(&crc_input).to_be_bytes());
    }

    /// The standard CRC-32/IEEE-802.3 (zlib/PNG) checksum, bit-by-bit —
    /// used only to build this test's own hand-crafted PNG chunks, never
    /// shipped code. Verified below against the textbook `"123456789"`
    /// test vector (`0xCBF43926`) rather than trusted on sight.
    fn crc32_ieee(data: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = 0u32.wrapping_sub(crc & 1);
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    #[test]
    fn crc32_ieee_matches_the_textbook_test_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    /// A real, small, extracted JPEG fixture — `ppt/media/image1.jpeg`
    /// from `Test_Examples/pptx/lo_sd_greysscale-graphic.pptx` (a real
    /// `.pptx` already in this repo's own `Test_Examples` test corpus),
    /// copied byte-for-byte to
    /// `crates/xenon-raster/tests/fixtures/lo_sd_greysscale_image1.jpeg`
    /// via `unzip -p ... ppt/media/image1.jpeg > ...`. JPEG (unlike PNG)
    /// has no pure-Rust encoder available in this workspace to build a
    /// synthetic fixture with, so this module's own JPEG tests use a
    /// real extracted file instead of hand-constructed bytes (not
    /// practical for a real DCT-coded format) — test fixture data only,
    /// no separate vendoring/licence treatment needed, per
    /// `Test_Examples`'s own already-established status as this
    /// workspace's test corpus.
    const REAL_JPEG_FIXTURE: &[u8] =
        include_bytes!("../tests/fixtures/lo_sd_greysscale_image1.jpeg");

    /// The fixture's own real dimensions, determined empirically (not
    /// guessed) by parsing its `SOF0` marker directly: `precision=8,
    /// height=550, width=825, components=3` — read byte-for-byte at
    /// file offset 158 with a throwaway Python probe
    /// (`struct.unpack('>H', ...)` on the two big-endian dimension
    /// fields), then independently cross-checked by calling this
    /// module's own real [`decode_jpeg`] on the fixture and observing
    /// `ImagePaint::width`/`height` match.
    const FIXTURE_WIDTH: u32 = 825;
    const FIXTURE_HEIGHT: u32 = 550;

    #[test]
    fn decode_jpeg_decodes_a_real_extracted_jpeg_with_the_correct_dimensions() {
        let image = decode_jpeg(REAL_JPEG_FIXTURE).expect("a real, well-formed JPEG must decode");
        assert_eq!(image.width, FIXTURE_WIDTH);
        assert_eq!(image.height, FIXTURE_HEIGHT);
        assert_eq!(
            image.premultiplied_rgba.len(),
            (FIXTURE_WIDTH * FIXTURE_HEIGHT * 4) as usize,
            "one RGBA8 (4-byte) pixel per declared source pixel, no more, no fewer"
        );
    }

    /// JPEG's own "no alpha channel at all" contract (baseline JFIF
    /// carries none) — mirrors
    /// `decode_png_handles_rgb_with_no_alpha_channel_as_fully_opaque`'s
    /// own spirit for PNG's no-alpha case, but checked across *every*
    /// pixel of a real, non-synthetic image rather than a single
    /// hand-picked one, since `decode_jpeg` has no PNG-style "this
    /// format happens to carry alpha too" branch to also exercise.
    #[test]
    fn decode_jpeg_reports_every_pixel_as_fully_opaque() {
        let image = decode_jpeg(REAL_JPEG_FIXTURE).expect("decodes");
        assert!(
            image
                .premultiplied_rgba
                .chunks_exact(4)
                .all(|pixel| pixel[3] == 255),
            "JPEG has no alpha channel; every decoded pixel must be alpha=255"
        );
    }

    #[test]
    fn decode_jpeg_returns_none_for_unparseable_bytes() {
        assert!(decode_jpeg(&[]).is_none());
        assert!(decode_jpeg(b"not a jpeg").is_none());
        // A real JPEG SOI marker with nothing real after it.
        assert!(decode_jpeg(&[0xFF, 0xD8]).is_none());
    }

    /// Minimal hand-crafted `SOF0`-then-`SOS` byte stream — no actual
    /// entropy-coded scan data or `EOI` needed, mirroring
    /// `decode_png_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating`'s
    /// own IHDR+IEND-only crafted shape. Determined empirically (via a
    /// throwaway probe against the real `zune_jpeg::JpegDecoder`, not
    /// guessed) that `decode_headers()` only needs to reach the `SOS`
    /// marker's own header fields (component id/table selectors, Ss/Se/
    /// Ah/Al) to set `headers_decoded = true` and return `Ok(())` — it
    /// does not require `DQT`/`DHT` tables to already be registered
    /// (those are only consulted by the actual entropy decode this test
    /// never reaches) nor any scan/`EOI` bytes to follow. `push_sof0`/
    /// `push_minimal_sos` build exactly that minimal-but-real prefix.
    fn push_sof0(out: &mut Vec<u8>, width: u16, height: u16) {
        out.extend_from_slice(&[0xFF, 0xC0]); // SOF0 marker
        out.extend_from_slice(&17u16.to_be_bytes()); // length: 8 + 3*3 components
        out.push(8); // precision
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&width.to_be_bytes());
        out.push(3); // 3 components (Y, Cb, Cr)
        for id in 1u8..=3 {
            out.extend_from_slice(&[id, 0x11, 0x00]); // id, sampling 1x1, qtable 0
        }
    }

    fn push_minimal_sos(out: &mut Vec<u8>) {
        out.extend_from_slice(&[0xFF, 0xDA]); // SOS marker
        out.extend_from_slice(&12u16.to_be_bytes()); // length: 6 + 2*3 components
        out.push(3); // 3 components in scan
        for id in 1u8..=3 {
            out.extend_from_slice(&[id, 0x00]); // id, dc/ac huffman table 0/0
        }
        out.extend_from_slice(&[0x00, 0x3F, 0x00]); // Ss=0, Se=63, Ah/Al=0
    }

    /// `SOI` + a `SOF0` declaring `width`/`height` + a minimal `SOS`
    /// header — real enough for `zune_jpeg::JpegDecoder::decode_headers`
    /// to run to completion and populate `info()`, without needing any
    /// actual entropy-coded pixel data.
    fn craft_jpeg_header_only(width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8]; // SOI marker
        push_sof0(&mut out, width, height);
        push_minimal_sos(&mut out);
        out
    }

    #[test]
    fn decode_jpeg_rejects_a_declared_dimension_exceeding_the_pixel_budget_before_allocating() {
        // Both dimensions individually stay under zune-jpeg's own
        // built-in `DecoderOptions::max_width`/`max_height` default
        // (16,384 each) -- deliberately, so this test's rejection is
        // proven to come from *this module's own* MAX_DECODED_PIXELS
        // check, not incidentally from the upstream crate's own
        // unrelated per-dimension ceiling. Their product,
        // 10_001 * 10_000 = 100,010,000, still exceeds the 100,000,000
        // budget.
        let width: u16 = 10_001;
        let height: u16 = 10_000;
        let crafted = craft_jpeg_header_only(width, height);

        assert!(
            u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS,
            "sanity: this test's own crafted dimensions must exceed the budget"
        );
        // Sanity: decode_headers() genuinely reaches SOS and reports
        // these exact dimensions back -- proving the rejection below is
        // a real budget check on real header-parsed values, not a
        // decode_headers() failure that happens to also return None.
        let mut probe_decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(&crafted));
        probe_decoder
            .decode_headers()
            .expect("this crafted header-only stream must parse cleanly up to SOS");
        let probe_info = probe_decoder
            .info()
            .expect("headers decoded, info must be available");
        assert_eq!(probe_info.width, width);
        assert_eq!(probe_info.height, height);

        assert!(
            decode_jpeg(&crafted).is_none(),
            "an image declaring more pixels than MAX_DECODED_PIXELS must be \
             rejected, not decoded"
        );
    }

    /// media-intake-002's own MEDIA-REQ-4(d) determinism commitment,
    /// gotten from the start for JPEG (recorded, per that same document,
    /// as a real gap `decode_png` did NOT get at its own original
    /// intake).
    #[test]
    fn decode_jpeg_is_deterministic_across_repeated_decodes_of_the_same_bytes() {
        let first = decode_jpeg(REAL_JPEG_FIXTURE).expect("decodes");
        let second = decode_jpeg(REAL_JPEG_FIXTURE).expect("decodes");
        assert_eq!(first.width, second.width);
        assert_eq!(first.height, second.height);
        assert_eq!(
            first.premultiplied_rgba, second.premultiplied_rgba,
            "decoding the same real JPEG bytes twice must produce field-for-field \
             identical ImagePaint output"
        );
    }

    /// REL-REQ-5 / SPEC-14 deterministic mutation soak (the sanctioned
    /// stand-in until libFuzzer targets are approved for this
    /// dependency, `dep-intake-008-zune-jpeg.md` §4's own recorded gap)
    /// — same xorshift64* PRNG shape and same "seeded single-byte
    /// mutations of a real fixture, every outcome must not panic"
    /// posture `xenon-opc`'s own `mutation_soak_never_panics` already
    /// establishes for this workspace, applied here to `decode_jpeg`
    /// specifically per media-intake-002's own commitment that this
    /// decoder gets soak coverage from the start (unlike `decode_png`'s
    /// own original intake, which did not).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
    }

    #[test]
    fn decode_jpeg_mutation_soak_never_panics() {
        // 64, not `xenon-opc`'s own 512: that soak mutates a small
        // OPC-container fixture (parse-only cost per iteration); this
        // one mutates a real 129KB photographic JPEG and, per iteration,
        // may run a *full* decode -- including, for some single-byte
        // flips, the worst-case up-to-`max_scans`-passes progressive
        // path the `max_scans` ceiling itself exists to bound (see
        // `decode_jpeg`'s own doc comment) -- so its real per-iteration
        // cost is not comparable. 64 seeded single-byte mutations still
        // exercises header, table, and scan-region corruption across the
        // whole file without the runtime this property test's own value
        // does not need to pay for.
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..64 {
            let mut mutated = REAL_JPEG_FIXTURE.to_vec();
            let pos = (rng.next() as usize) % mutated.len();
            let val = (rng.next() & 0xFF) as u8;
            mutated[pos] = val;
            // Outcome (Some or None) is unconstrained; the property this
            // soak proves is that no mutation of a real JPEG's bytes
            // ever makes decode_jpeg panic.
            let _ = decode_jpeg(&mutated);
        }
    }
}
