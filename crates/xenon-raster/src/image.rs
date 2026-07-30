//! Raster-image decode (SPEC-17's own MEDIA-REQ-1 asset-class policy
//! table row for "Raster images", promoted from "not decoded" to
//! "decoded" for **PNG only** this round —
//! `docs/decisions/media-intake-001-png-raster-decode.md` records the
//! full MEDIA-REQ-4 sandboxing-checklist accounting, including what is
//! and is not covered).
//!
//! **Deliberately narrow scope, stated plainly**: PNG only. JPEG/GIF/
//! BMP/TIFF/WebP all stay MEDIA-REQ-1's placeholder posture — this
//! module does not attempt to sniff or dispatch on format at all; it is
//! a PNG decoder, nothing more, and simply fails closed (`None`) on any
//! bytes that are not a well-formed PNG it can decode.
//!
//! **Resource ceiling (MEDIA-REQ-4(e))**: rejects, before allocating any
//! decode buffer, any image whose declared `width * height` exceeds
//! [`MAX_DECODED_PIXELS`] (100 megapixels, the exact number MEDIA-REQ-4
//! itself states as the default), checked from the header (`read_info`)
//! before the expensive `next_frame` call. [`png::Decoder::set_limits`]
//! additionally bounds the decoder's own internal intermediate
//! allocations as defense-in-depth, not just the final output size.

use crate::backend::ImagePaint;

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
fn premultiply(straight_rgba: &[u8]) -> Vec<u8> {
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
}
