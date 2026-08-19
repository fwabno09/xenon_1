//! Shared device-independent bitmap (DIB) decoder — the small inline
//! bitmaps `META_DIBBITBLT`/`META_DIBSTRETCHBLT`/`META_STRETCHDIB` (WMF)
//! and `EMR_STRETCHDIBITS` (EMF) both carry as their own
//! trailing variable-length field, real fixture-confirmed: a checkbox/
//! button ActiveX control's own WMF preview
//! (`Test_Examples/pptx/lo_sd_control_background_color.pptx`'s own
//! `ppt/media/image1.wmf`) ends in exactly a `META_DIBBITBLT` whose own
//! params, byte-for-byte, decode as `RasterOperation=SRCCOPY,
//! YSrc=XSrc=0, Height=Width=13, YDest=0, XDest=1`, immediately followed
//! by a `BITMAPINFOHEADER` (`biSize=40`, confirmed against those exact
//! bytes) whose own `biWidth`/`biHeight` independently agree with that
//! same declared 13×13 size — a small checkbox glyph.
//!
//! **`BI_RGB` uncompressed only, 1/4/8/24/32 bpp** — real GDI's
//! `BITMAPINFOHEADER.biCompression` also allows `BI_RLE8`/`BI_RLE4`
//! (run-length compressed) and `BI_BITFIELDS` (custom channel masks,
//! usually 16/32bpp); none of those are decoded here (`None`, the same
//! "recognized but out of scope" posture the rest of this module already
//! has for unimplemented *record* types — see `metafile`'s own module
//! doc comment). `BITMAPCOREHEADER`'s older 12-byte form
//! (`biSize == 12`) is likewise not decoded — every real fixture DIB in
//! this corpus uses the standard 40-byte `BITMAPINFOHEADER`.

/// A decoded DIB: straight (non-premultiplied) RGBA8, row-major
/// **top-down** (row 0 is the visually topmost row) regardless of the
/// source DIB's own on-disk row order — `tiny_skia::Pixmap::from_vec`'s
/// own required layout, [`crate::metafile::Canvas::blit_rgba_stretch`]'s
/// own doc comment.
pub(crate) struct DecodedDib {
    pub width: u32,
    pub height: u32,
    pub straight_rgba: Vec<u8>,
}

const BITMAPINFOHEADER_SIZE: usize = 40;
const BI_RGB: u32 = 0;

/// Decode `bytes` as a `BITMAPINFOHEADER`-prefixed DIB (the exact inline
/// shape every WMF/EMF bitmap-carrying record embeds — see this module's
/// own doc comment). `None` on anything this narrow decoder doesn't
/// recognize: too-short input, a non-`BITMAPINFOHEADER` `biSize`, a
/// `biPlanes` other than 1, an unsupported `biBitCount`, non-`BI_RGB`
/// compression, a non-positive `biWidth`, a `biHeight` of `0`, or a
/// declared row/pixel-data extent that does not actually fit in `bytes`
/// (REL-REQ-5: a truncated/adversarial DIB degrades to `None`, never an
/// out-of-bounds read or a panic).
#[must_use]
pub(crate) fn decode_dib(bytes: &[u8]) -> Option<DecodedDib> {
    if bytes.len() < BITMAPINFOHEADER_SIZE {
        return None;
    }
    let bi_size = read_u32(bytes, 0)?;
    if bi_size as usize != BITMAPINFOHEADER_SIZE {
        return None; // BITMAPCOREHEADER / V4 / V5 -- not decoded, see doc comment.
    }
    let width = read_i32(bytes, 4)?;
    let height_raw = read_i32(bytes, 8)?;
    let planes = read_u16(bytes, 12)?;
    let bit_count = read_u16(bytes, 14)?;
    let compression = read_u32(bytes, 16)?;
    let clr_used = read_u32(bytes, 32)?;

    if width <= 0 || height_raw == 0 || planes != 1 || compression != BI_RGB {
        return None;
    }
    let top_down = height_raw < 0;
    // `i32::MIN` has no positive absolute value representable in `i32`;
    // `unsigned_abs` sidesteps that overflow entirely rather than
    // `.abs()` panicking on the one adversarial input that hits it.
    let height = height_raw.unsigned_abs();
    let width = width as u32;

    let (row_stride, has_palette) = match bit_count {
        1 | 4 | 8 => (((width as u64 * u64::from(bit_count) + 31) / 32) * 4, true),
        24 => (((width as u64 * 24 + 31) / 32) * 4, false),
        32 => (width as u64 * 4, false),
        _ => return None, // 2/16bpp and anything else: not decoded.
    };
    let pixel_bytes_needed = row_stride.checked_mul(u64::from(height))?;
    // Defends the `bytes.get(pixel_start..)` bounds read below against a
    // maliciously huge declared width/height product driving a huge
    // slice-length computation, independent of whether `bytes` itself is
    // actually that long.
    if pixel_bytes_needed > 256 * 1024 * 1024 {
        return None;
    }
    // A **separate** cap on the eventual RGBA8 *output* buffer
    // (`width * height * 4`, always 4 bytes/px regardless of source bit
    // depth): for 1/4/8bpp source data, `pixel_bytes_needed` above (the
    // *source* row-stride cap) does not bound this at all — a 1bpp DIB
    // packs 8 pixels/byte, so a source small enough to pass the 256 MiB
    // check above can still claim a `width` large enough to demand a
    // *32x* bigger RGBA8 output allocation. Capped independently here
    // (64 MiB, ~16.7M pixels — every real fixture DIB in this corpus is
    // a small icon/pattern, nowhere close to this bound) rather than
    // relying on the source-side check to imply an output-side one that
    // it does not for any bit depth below 32.
    let output_bytes = (u64::from(width))
        .checked_mul(u64::from(height))
        .and_then(|px| px.checked_mul(4))?;
    if output_bytes > 64 * 1024 * 1024 {
        return None;
    }

    let palette_len = if has_palette {
        let entries = if clr_used != 0 {
            clr_used
        } else {
            1u32 << bit_count
        };
        (entries as usize).saturating_mul(4)
    } else {
        0
    };
    let palette_start = BITMAPINFOHEADER_SIZE;
    let palette = if has_palette {
        bytes.get(palette_start..palette_start + palette_len)?
    } else {
        &[]
    };
    let pixel_start = palette_start + palette_len;
    let pixel_data = bytes.get(pixel_start..pixel_start + pixel_bytes_needed as usize)?;

    let mut straight_rgba = vec![0u8; width as usize * height as usize * 4];
    for row in 0..height {
        let src_row = pixel_data.get(
            (row as u64 * row_stride) as usize..(row as u64 * row_stride + row_stride) as usize,
        )?;
        // DIB rows are bottom-up on disk unless `biHeight` was negative;
        // either way this writes into the correct **top-down** output
        // row directly, so no separate post-pass flip is needed.
        let dst_row_idx = if top_down { row } else { height - 1 - row };
        let dst = &mut straight_rgba
            [(dst_row_idx as usize * width as usize * 4)..((dst_row_idx as usize + 1) * width as usize * 4)];
        decode_row(src_row, palette, bit_count, width, dst)?;
    }
    Some(DecodedDib {
        width,
        height,
        straight_rgba,
    })
}

fn decode_row(src_row: &[u8], palette: &[u8], bit_count: u16, width: u32, dst: &mut [u8]) -> Option<()> {
    match bit_count {
        1 => {
            for x in 0..width {
                let byte = *src_row.get((x / 8) as usize)?;
                let bit = 7 - (x % 8);
                let idx = usize::from((byte >> bit) & 1);
                write_palette_pixel(dst, x, palette, idx)?;
            }
        }
        4 => {
            for x in 0..width {
                let byte = *src_row.get((x / 2) as usize)?;
                let idx = if x % 2 == 0 {
                    usize::from(byte >> 4)
                } else {
                    usize::from(byte & 0x0F)
                };
                write_palette_pixel(dst, x, palette, idx)?;
            }
        }
        8 => {
            for x in 0..width {
                let idx = usize::from(*src_row.get(x as usize)?);
                write_palette_pixel(dst, x, palette, idx)?;
            }
        }
        24 => {
            for x in 0..width {
                let o = (x as usize) * 3;
                let px = src_row.get(o..o + 3)?;
                write_rgb_pixel(dst, x, px[2], px[1], px[0]);
            }
        }
        32 => {
            for x in 0..width {
                let o = (x as usize) * 4;
                let px = src_row.get(o..o + 4)?;
                // The fourth byte is `BI_RGB`'s own reserved/unused
                // channel, not a real alpha (that's `BI_BITFIELDS`
                // territory, out of scope) -- always painted opaque.
                write_rgb_pixel(dst, x, px[2], px[1], px[0]);
            }
        }
        _ => return None,
    }
    Some(())
}

fn write_palette_pixel(dst: &mut [u8], x: u32, palette: &[u8], idx: usize) -> Option<()> {
    let o = idx * 4;
    let entry = palette.get(o..o + 4)?;
    // RGBQUAD is B,G,R,Reserved.
    write_rgb_pixel(dst, x, entry[2], entry[1], entry[0]);
    Some(())
}

fn write_rgb_pixel(dst: &mut [u8], x: u32, r: u8, g: u8, b: u8) {
    let o = (x as usize) * 4;
    if let Some(px) = dst.get_mut(o..o + 4) {
        px[0] = r;
        px[1] = g;
        px[2] = b;
        px[3] = 255;
    }
}

fn read_u16(bytes: &[u8], off: usize) -> Option<u16> {
    bytes.get(off..off + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(bytes: &[u8], off: usize) -> Option<u32> {
    bytes
        .get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_i32(bytes: &[u8], off: usize) -> Option<i32> {
    read_u32(bytes, off).map(|v| v as i32)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A minimal, hand-built 2x2 24bpp `BI_RGB` DIB: bottom-up row order
    /// (positive `biHeight`), no palette, 4-byte-aligned row stride
    /// (2*3=6 bytes rounds up to 8). Row 0 on disk (the *bottom* row,
    /// since `biHeight > 0`) is red,red; row 1 on disk (the *top* row)
    /// is green,blue -- so a correct decode's own top-down output row 0
    /// must be green,blue and row 1 must be red,red.
    fn build_2x2_24bpp_bottom_up() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&40u32.to_le_bytes()); // biSize
        out.extend_from_slice(&2i32.to_le_bytes()); // biWidth
        out.extend_from_slice(&2i32.to_le_bytes()); // biHeight (positive = bottom-up)
        out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        out.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
        out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
        out.extend_from_slice(&0u32.to_le_bytes()); // biSizeImage
        out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
        out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
        out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
        out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant
        assert_eq!(out.len(), 40);
        // Disk row 0 (bottom, drawn last visually): red, red + 2 pad bytes.
        out.extend_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0]); // BGR,BGR,pad
        // Disk row 1 (top): green, blue + 2 pad bytes.
        out.extend_from_slice(&[0, 255, 0, 255, 0, 0, 0, 0]); // BGR,BGR,pad
        out
    }

    #[test]
    fn decode_dib_flips_bottom_up_rows_to_top_down_output() {
        let dib = decode_dib(&build_2x2_24bpp_bottom_up()).unwrap();
        assert_eq!((dib.width, dib.height), (2, 2));
        // Top-down row 0, pixel 0 must be the disk's top row's own first
        // pixel: green.
        assert_eq!(dib.straight_rgba[0..4], [0, 255, 0, 255]);
        // Top-down row 0, pixel 1: blue.
        assert_eq!(dib.straight_rgba[4..8], [0, 0, 255, 255]);
        // Top-down row 1 (disk's bottom row): red, red.
        assert_eq!(dib.straight_rgba[8..12], [255, 0, 0, 255]);
        assert_eq!(dib.straight_rgba[12..16], [255, 0, 0, 255]);
    }

    #[test]
    fn decode_dib_rejects_truncated_input() {
        assert!(decode_dib(&[0u8; 10]).is_none());
        let mut truncated = build_2x2_24bpp_bottom_up();
        truncated.truncate(45); // header + palette-less start, but short of full pixel data
        assert!(decode_dib(&truncated).is_none());
    }

    #[test]
    fn decode_dib_rejects_non_bi_rgb_compression() {
        let mut bytes = build_2x2_24bpp_bottom_up();
        bytes[16..20].copy_from_slice(&1u32.to_le_bytes()); // BI_RLE8
        assert!(decode_dib(&bytes).is_none());
    }

    #[test]
    fn decode_dib_rejects_a_bitmapcoreheader_sized_input() {
        let mut bytes = build_2x2_24bpp_bottom_up();
        bytes[0..4].copy_from_slice(&12u32.to_le_bytes());
        assert!(decode_dib(&bytes).is_none());
    }

    /// 1bpp with a 2-entry palette (black/white), top-down (`biHeight`
    /// negative), real-shape sanity check for the palette path.
    #[test]
    fn decode_dib_decodes_1bpp_palette_top_down() {
        let mut out = Vec::new();
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&8i32.to_le_bytes()); // width 8 (byte-aligned)
        out.extend_from_slice(&(-1i32).to_le_bytes()); // height -1: top-down
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // 1bpp
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // clrUsed 0 -> 2 entries
        out.extend_from_slice(&0u32.to_le_bytes());
        // Palette: index 0 = black, index 1 = white.
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&[255, 255, 255, 0]);
        // One row, 8 pixels: 0b10101010 -> alternating white/black, then
        // 3 padding bytes -- every DIB row is padded to a 4-byte
        // boundary (MS-WMF/MS-EMF's own DIB row-stride rule), and 8
        // pixels at 1bpp is only 1 real data byte.
        out.extend_from_slice(&[0b1010_1010, 0, 0, 0]);
        let dib = decode_dib(&out).unwrap();
        assert_eq!((dib.width, dib.height), (8, 1));
        assert_eq!(dib.straight_rgba[0..4], [255, 255, 255, 255], "bit 1 -> white");
        assert_eq!(dib.straight_rgba[4..8], [0, 0, 0, 255], "bit 0 -> black");
    }
}
