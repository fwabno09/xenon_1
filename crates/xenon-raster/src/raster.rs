//! SPEC-05 raster v0: shape-bounding-box rendering for the P0 geometry
//! slice ([`xenon_layout::geometry::resolve_shape_rects`]) — RN-REQ-18's
//! `RasterBackend` trait abstraction is deliberately not introduced yet
//! (there is exactly one backend so far; the trait earns its keep when a
//! second one exists, not before). tiny-skia owns pixels; the `png` crate
//! owns encoding, under App K B.10's pinned settings.
//!
//! **Deliberately out of scope for this slice** (later tickets, not
//! silently approximated): fills/colors (`p:spPr`'s fill/line properties
//! are not in the P0 model — every rect is stroked outline-only, never
//! filled, so nothing is invented), text glyphs (no shaping/font system
//! exists yet), rotation/flip (RN-REQ-16's rotate step —
//! [`xenon_layout::geometry`] resolves pre-rotation axis-aligned boxes
//! only). Stroke width uses the spec's own documented hairline default
//! (`a:ln@w` absent ⇒ 9525 EMU = 1 px at scale 1.0) since `a:ln` itself
//! is not in the P0 model — this is the spec's stated default, not a
//! fabricated value.

use png::{BitDepth, ColorType, DeflateCompression, Encoder, Filter};
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use xenon_layout::geometry::ResolvedRect;
use xenon_layout::math::emu_to_px;

/// Raster v0 failure classes. Not yet mapped to the frozen SPEC-07 error
/// catalog (that mapping is xenon-core's job, landing with the public
/// API); this is the crate-internal rich form, same posture as
/// `xenon_opc::container::ContainerError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RasterError {
    /// The slide's EMU dimensions convert to a zero, negative, or
    /// `u32`-overflowing pixel size (RN-INV-2's output caps are a later
    /// ticket; this is the degenerate-input floor).
    InvalidDimensions,
    /// tiny-skia refused to allocate a pixmap of the requested size.
    PixmapAllocation,
    /// The `png` crate reported an encode failure.
    Encode,
    /// The `jpeg-encoder` crate reported an encode failure
    /// (`xenon_raster::render::encode_jpeg`, `docs/decisions/
    /// dep-intake-010-jpeg-encoder.md`) — kept as its own variant rather
    /// than widening [`RasterError::Encode`]'s existing meaning after the
    /// fact: that variant's own name and `Display` text were fixed,
    /// PNG-specific, before a second output format existed.
    JpegEncode,
}

impl core::fmt::Display for RasterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RasterError::InvalidDimensions => write!(f, "slide dimensions resolve to 0x0 px"),
            RasterError::PixmapAllocation => write!(f, "pixmap allocation failed"),
            RasterError::Encode => write!(f, "PNG encode failed"),
            RasterError::JpegEncode => write!(f, "JPEG encode failed"),
        }
    }
}

impl std::error::Error for RasterError {}

fn px_dimension(emu: i64) -> Option<u32> {
    let px = emu_to_px(emu);
    u32::try_from(px).ok().filter(|&p| p > 0)
}

/// Render every resolved shape rect as a black hairline-stroked outline
/// (RN-INV-2 pixel mapping, scale 1.0 only) onto an opaque white
/// background (`background:true` per App K B.10) and encode the result
/// as a PNG under the pinned settings: RGBA8, bit depth 8, filter
/// `NoFilter`, `DeflateCompression::Level(6)`, chunk order
/// IHDR→IDAT→IEND with no ancillary chunks (no pixel-dimension/gamma/
/// sRGB/text setters are called, so `png` never emits pHYs/gAMA/sRGB/
/// tEXt).
///
/// Premultiplied-vs-straight alpha is a non-issue for this slice: every
/// pixel painted here composites source-over an already-fully-opaque
/// background, so output alpha is always 255 and premultiplied RGB at
/// alpha 255 equals straight RGB — `pixmap.data()` can go straight to
/// the RGBA8 encoder with no unpremultiply step.
pub fn render_shape_boxes_png(
    slide_w_emu: i64,
    slide_h_emu: i64,
    rects: &[ResolvedRect],
) -> Result<Vec<u8>, RasterError> {
    let w = px_dimension(slide_w_emu).ok_or(RasterError::InvalidDimensions)?;
    let h = px_dimension(slide_h_emu).ok_or(RasterError::InvalidDimensions)?;
    let mut pixmap = Pixmap::new(w, h).ok_or(RasterError::PixmapAllocation)?;
    pixmap.fill(Color::WHITE);

    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    paint.anti_alias = true;

    // hairline default (a:ln@w absent -> 9525 EMU = 1px)
    let stroke = Stroke {
        width: 1.0,
        ..Stroke::default()
    };

    for r in rects {
        let (Some(x_px), Some(y_px)) = (i32_px(r.off_x), i32_px(r.off_y)) else {
            continue;
        };
        let (Some(cx_px), Some(cy_px)) = (px_dimension(r.ext_cx), px_dimension(r.ext_cy)) else {
            continue; // zero/negative extent after conversion: nothing to draw
        };
        let Some(rect) = Rect::from_xywh(x_px as f32, y_px as f32, cx_px as f32, cy_px as f32)
        else {
            continue;
        };
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(path) = pb.finish() {
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    encode_png(w, h, pixmap.data())
}

fn i32_px(emu: i64) -> Option<i32> {
    i32::try_from(emu_to_px(emu)).ok()
}

fn encode_png(width: u32, height: u32, rgba8: &[u8]) -> Result<Vec<u8>, RasterError> {
    let mut buf = Vec::new();
    {
        let mut encoder = Encoder::new(&mut buf, width, height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_deflate_compression(DeflateCompression::Level(6));
        encoder.set_filter(Filter::NoFilter);
        let mut writer = encoder.write_header().map_err(|_| RasterError::Encode)?;
        writer
            .write_image_data(rgba8)
            .map_err(|_| RasterError::Encode)?;
    }
    Ok(buf)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::geometry::ObjectId;

    fn dummy_id() -> ObjectId {
        ObjectId::from_key("test#cNvPr:1")
    }

    #[test]
    fn renders_a_valid_png_for_one_rect() {
        let rects = vec![ResolvedRect {
            id: dummy_id(),
            off_x: 914_400,
            off_y: 914_400,
            ext_cx: 1_828_800,
            ext_cy: 914_400,
        }];
        let png_bytes =
            render_shape_boxes_png(12_192_000, 6_858_000, &rects).expect("render succeeds");

        // PNG magic + IHDR/IDAT/IEND chunk order, no ancillary chunks.
        assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
        let chunk_types = chunk_type_sequence(&png_bytes);
        assert_eq!(chunk_types, vec!["IHDR", "IDAT", "IEND"]);

        // Round-trip decode: dimensions match RN-INV-2's px = emu/9525.
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let reader = decoder.read_info().expect("valid PNG");
        assert_eq!(reader.info().width, 1280);
        assert_eq!(reader.info().height, 720);
        assert_eq!(reader.info().color_type, png::ColorType::Rgba);
        assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    }

    #[test]
    fn invalid_dimensions_are_rejected_not_panicked() {
        assert_eq!(
            render_shape_boxes_png(0, 6_858_000, &[]),
            Err(RasterError::InvalidDimensions)
        );
        assert_eq!(
            render_shape_boxes_png(-100, 6_858_000, &[]),
            Err(RasterError::InvalidDimensions)
        );
    }

    #[test]
    fn empty_rect_list_still_renders_a_blank_canvas() {
        let png_bytes = render_shape_boxes_png(9_144_000, 5_143_500, &[]).expect("renders");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
        let mut reader = decoder.read_info().expect("valid PNG");
        assert_eq!(reader.info().width, 960);
        assert_eq!(reader.info().height, 540);
        let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
        let info = reader.next_frame(&mut buf).expect("decode frame");
        let px = &buf[..info.buffer_size()];
        // Every pixel is opaque white (the unpainted background).
        assert!(px.chunks_exact(4).all(|p| p == [255, 255, 255, 255]));
    }

    fn chunk_type_sequence(png_bytes: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = 8usize; // past the 8-byte PNG signature
        while i + 8 <= png_bytes.len() {
            let len = u32::from_be_bytes([
                png_bytes[i],
                png_bytes[i + 1],
                png_bytes[i + 2],
                png_bytes[i + 3],
            ]) as usize;
            let kind = String::from_utf8_lossy(&png_bytes[i + 4..i + 8]).into_owned();
            out.push(kind);
            i += 8 + len + 4; // length + type + data + CRC
        }
        out
    }
}
