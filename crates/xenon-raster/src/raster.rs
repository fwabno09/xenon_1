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
    /// The resolved render target exceeds SPEC-14's "render pixels"
    /// ceiling (16384 px per edge / 2^28 px total area, error-detail key
    /// `pixel_cap`) — checked and rejected *before* any pixel buffer is
    /// allocated. See [`check_pixel_cap`]'s own doc comment for the full
    /// SEC-REQ-1/A10 account of why this exists.
    PixelCap,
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
            RasterError::PixelCap => write!(
                f,
                "E_RESOURCE: pixel_cap (render target exceeds {MAX_RENDER_EDGE_PX}px/edge \
                 or {MAX_RENDER_AREA_PX}px total area)"
            ),
            RasterError::PixmapAllocation => write!(f, "pixmap allocation failed"),
            RasterError::Encode => write!(f, "PNG encode failed"),
            RasterError::JpegEncode => write!(f, "JPEG encode failed"),
        }
    }
}

impl std::error::Error for RasterError {}

/// SPEC-14 "Ceiling quick-reference (consolidated)" table, "render pixels"
/// row: `16384^2 edge / 2^28 area`, error-detail key `pixel_cap`. This is
/// the *default limits profile*'s value (same posture as
/// `xenon_opc::container::OpcLimits`/`xenon_xml::guard::XmlLimits`: a
/// reviewable constant today, ready to become a profile-driven field once
/// a real limits-merge system exists — SPEC-14 \S "Limits-profile merge &
/// hosted diff" — no such system exists anywhere in this codebase yet, so
/// inventing one here would be scope creep past this one ceiling).
pub const MAX_RENDER_EDGE_PX: u32 = 16_384;
/// See [`MAX_RENDER_EDGE_PX`]. `2^28`, exactly `MAX_RENDER_EDGE_PX^2` —
/// see [`check_pixel_cap`]'s own doc comment for what that coincidence
/// means for which branch can actually reject anything.
pub const MAX_RENDER_AREA_PX: u64 = 1 << 28;

/// The SPEC-14 "render pixels" ceiling, checked against the *resolved*
/// device-pixel canvas size — never against the untrusted declared EMU
/// slide size directly — and always **before** any pixel buffer is
/// allocated (`tiny_skia::Pixmap::new` / the legacy `Vec`-backed encoder
/// path alike).
///
/// **Why this exists**: nothing in the call chain from a hostile
/// `p:sldSz` (or an extreme `k` render-scale argument, App K B.52) to
/// `Pixmap::new(w, h)` checked *anything* before this change —
/// `RasterBackend::begin`'s own doc comment states plainly that "RN-INV-2
/// output caps / pre-alloc `E_RESOURCE` checks are `xenon-core`'s job at
/// the public API boundary", but no such check existed anywhere in
/// `xenon-core` either (confirmed by grep across the workspace before
/// writing this fix): a `p:sldSz` whose `cx`/`cy` resolve to, say,
/// 20000x720 px sailed straight past the pre-existing
/// `InvalidDimensions` floor (which only catches zero/negative/
/// `u32`-overflowing results, not merely-oversized-but-valid ones) and
/// into a real allocation attempt — exactly App H's A10 "allocation
/// storms / ceiling probing" abuse case, unmitigated. Declared EMU sizes
/// are untrusted per SEC-REQ-1 the same way declared ZIP sizes are; this
/// is that same discipline applied to the one remaining unguarded
/// allocation site this crate owns.
///
/// **Both the edge and area checks are enforced, but given the specific
/// values SPEC-14 names, only the edge check can ever independently
/// reject anything**: `MAX_RENDER_EDGE_PX^2 == MAX_RENDER_AREA_PX`
/// exactly (`16384^2 == 2^28`), so any `(w, h)` with both `w <=
/// MAX_RENDER_EDGE_PX` and `h <= MAX_RENDER_EDGE_PX` already satisfies
/// the area ceiling by construction (pigeonhole: violating the area
/// ceiling while both edges are within their own ceiling would require a
/// product exceeding `MAX_RENDER_EDGE_PX^2`, which is impossible once
/// both factors are individually bounded by `MAX_RENDER_EDGE_PX`). The
/// area check stays in, matching the spec table's own two named rows and
/// as defense-in-depth against a future limits-profile override that
/// tunes the two ceilings independently — but honestly: an extreme
/// aspect ratio (e.g. a 1-px-tall, 20000-px-wide canvas — small area,
/// huge edge) is exactly the case the edge check alone catches and a
/// area-only check would miss, which is *why* both rows exist in the
/// spec table in the first place, even though today's exact constants
/// happen to make the area row's own rejection branch unreachable in
/// isolation.
pub(crate) fn check_pixel_cap(width_px: u32, height_px: u32) -> Result<(), RasterError> {
    if width_px > MAX_RENDER_EDGE_PX || height_px > MAX_RENDER_EDGE_PX {
        return Err(RasterError::PixelCap);
    }
    if u64::from(width_px) * u64::from(height_px) > MAX_RENDER_AREA_PX {
        return Err(RasterError::PixelCap);
    }
    Ok(())
}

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
    check_pixel_cap(w, h)?;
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

/// A picture's WHOLE image, uncropped, as a PNG no larger than
/// `max_edge` pixels on its longer side -- what an editor's crop view
/// shows faintly round the part the frame keeps.
///
/// The same decoders the slide renderer uses (PNG, JPEG, GIF, WMF), so
/// the crop view shows what the slide draws; `grayscale` applies the
/// picture's own `a:grayscl`. Shrunk by averaging whole source pixels
/// into each output pixel. `None` when no decoder recognises the bytes:
/// the slide paints a placeholder for those, and there is no image to
/// show round it.
#[must_use]
pub fn source_image_png(raw_bytes: &[u8], grayscale: bool, max_edge: u32) -> Option<Vec<u8>> {
    let mut img = crate::image::decode_png(raw_bytes)
        .or_else(|| crate::image::decode_jpeg(raw_bytes))
        .or_else(|| crate::image::decode_gif(raw_bytes))
        .or_else(|| crate::wmf::decode_wmf(raw_bytes))?;
    if grayscale {
        crate::image::apply_grayscale(&mut img.premultiplied_rgba);
    }
    let (w, h) = (img.width.max(1), img.height.max(1));
    let longer = w.max(h);
    let max_edge = max_edge.max(1);
    let (ow, oh) = if longer > max_edge {
        let k = f64::from(max_edge) / f64::from(longer);
        (
            ((f64::from(w) * k).round() as u32).max(1),
            ((f64::from(h) * k).round() as u32).max(1),
        )
    } else {
        (w, h)
    };
    let src = &img.premultiplied_rgba;
    let mut out = vec![0_u8; (ow * oh * 4) as usize];
    for oy in 0..oh {
        let y0 = (u64::from(oy) * u64::from(h) / u64::from(oh)) as u32;
        let y1 = ((u64::from(oy + 1) * u64::from(h)).div_ceil(u64::from(oh)) as u32).max(y0 + 1);
        for ox in 0..ow {
            let x0 = (u64::from(ox) * u64::from(w) / u64::from(ow)) as u32;
            let x1 =
                ((u64::from(ox + 1) * u64::from(w)).div_ceil(u64::from(ow)) as u32).max(x0 + 1);
            let mut acc = [0_u64; 4];
            let mut n = 0_u64;
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    for (c, a) in acc.iter_mut().enumerate() {
                        *a += u64::from(src.get(i + c).copied().unwrap_or(0));
                    }
                    n += 1;
                }
            }
            let n = n.max(1);
            let px = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n];
            // Back to straight alpha, which is what a PNG holds.
            let a = px[3];
            let o = ((oy * ow + ox) * 4) as usize;
            for c in 0..3 {
                // Nothing covered (alpha 0): the colour is 0, not a division.
                out[o + c] = (px[c] * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8);
            }
            out[o + 3] = a as u8;
        }
    }
    encode_png(ow, oh, &out).ok()
}

/// What one picture has that another of the same size has not: the
/// pixels that differ, cut out on a clear ground, with where they were.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutOut {
    /// The differing pixels as a PNG, clear wherever the two pictures
    /// agree, no larger than the box that holds every difference.
    pub png: Vec<u8>,
    /// Where that box is in the pictures compared, in pixels.
    pub x: u32,
    /// See [`CutOut::x`].
    pub y: u32,
    /// The box's own size, in pixels.
    pub width: u32,
    /// See [`CutOut::width`].
    pub height: u32,
    /// The size of the pictures compared.
    pub full_width: u32,
    /// See [`CutOut::full_width`].
    pub full_height: u32,
}

/// Cut out of `with` everything `without` does not have.
///
/// Both are PNGs of the same size -- two renders of one slide, the second
/// with some shapes left out -- and the result is those shapes by
/// themselves: each pixel of `with` that differs from `without`, at full
/// strength, and nothing anywhere else. An editor shows it over the second
/// render while the shapes are dragged, so that what moves under the
/// pointer is the engine's own drawing of them rather than an outline.
///
/// The pixels are compared exactly: a render is deterministic, so two
/// renders differ only where what was left out had been drawn. A pixel on
/// a shape's soft edge is one the shape only part-covered; it is kept
/// whole, with what was behind it mixed in, which is a rim one pixel wide
/// and the price of telling the two apart without a second kind of render.
///
/// `None` when either is not a PNG this crate decodes, when their sizes
/// differ, or when they are the same picture (what was left out drew
/// nothing).
#[must_use]
pub fn cut_out_png(with: &[u8], without: &[u8]) -> Option<CutOut> {
    let a = crate::image::decode_png(with)?;
    let b = crate::image::decode_png(without)?;
    if a.width != b.width || a.height != b.height {
        return None;
    }
    let (w, h) = (a.width as usize, a.height as usize);
    let (pa, pb) = (&a.premultiplied_rgba, &b.premultiplied_rgba);
    if pa.len() != w * h * 4 || pb.len() != pa.len() {
        return None;
    }
    let differs = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        pa[i..i + 4] != pb[i..i + 4]
    };
    // The box that holds every difference.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0_usize, 0_usize);
    for y in 0..h {
        for x in 0..w {
            if differs(x, y) {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x0 > x1 || y0 > y1 {
        return None;
    }
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut out = vec![0_u8; cw * ch * 4];
    for y in 0..ch {
        for x in 0..cw {
            if !differs(x0 + x, y0 + y) {
                continue;
            }
            let i = ((y0 + y) * w + x0 + x) * 4;
            let o = (y * cw + x) * 4;
            // A render is opaque, so its colour is the same premultiplied
            // or not; it is kept at full strength.
            out[o..o + 3].copy_from_slice(&pa[i..i + 3]);
            out[o + 3] = 255;
        }
    }
    let size = |n: usize| u32::try_from(n).ok();
    Some(CutOut {
        png: encode_png(size(cw)?, size(ch)?, &out).ok()?,
        x: size(x0)?,
        y: size(y0)?,
        width: size(cw)?,
        height: size(ch)?,
        full_width: a.width,
        full_height: a.height,
    })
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
            rot_60kdeg: 0,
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

    /// A flat picture of one colour, with a block of another colour in it.
    fn flat_png(
        w: u32,
        h: u32,
        ground: [u8; 3],
        block: Option<(u32, u32, u32, u32, [u8; 3])>,
    ) -> Vec<u8> {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let inside = block.is_some_and(|(bx, by, bw, bh, _)| {
                    x >= bx && x < bx + bw && y >= by && y < by + bh
                });
                let c = if inside {
                    block.map_or(ground, |b| b.4)
                } else {
                    ground
                };
                px.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        encode_png(w, h, &px).expect("encodes")
    }

    #[test]
    fn a_cut_out_is_the_differing_pixels_and_where_they_were() {
        let ground = [20, 30, 40];
        let with = flat_png(40, 30, ground, Some((7, 5, 12, 9, [250, 200, 10])));
        let without = flat_png(40, 30, ground, None);
        let cut = cut_out_png(&with, &without).expect("they differ");
        assert_eq!((cut.x, cut.y, cut.width, cut.height), (7, 5, 12, 9));
        assert_eq!((cut.full_width, cut.full_height), (40, 30));
        let img = crate::image::decode_png(&cut.png).expect("a PNG");
        assert_eq!((img.width, img.height), (12, 9));
        assert!(
            img.premultiplied_rgba
                .chunks_exact(4)
                .all(|p| p == [250, 200, 10, 255]),
            "every pixel of the block, at full strength"
        );
    }

    #[test]
    fn a_cut_out_is_clear_where_the_two_pictures_agree() {
        // Two blocks differ; the box round both holds ground between them,
        // which must come out clear rather than as a slab of the ground.
        let ground = [9, 9, 9];
        let mut with = Vec::new();
        for y in 0..10_u32 {
            for x in 0..20_u32 {
                let on = (x < 3 && y < 3) || (x >= 15 && y >= 6);
                let c = if on { [200, 0, 0] } else { ground };
                with.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        let with = encode_png(20, 10, &with).expect("encodes");
        let without = flat_png(20, 10, ground, None);
        let cut = cut_out_png(&with, &without).expect("they differ");
        assert_eq!((cut.x, cut.y, cut.width, cut.height), (0, 0, 20, 10));
        let img = crate::image::decode_png(&cut.png).expect("a PNG");
        let at =
            |x: usize, y: usize| &img.premultiplied_rgba[(y * 20 + x) * 4..(y * 20 + x) * 4 + 4];
        assert_eq!(at(1, 1), [200, 0, 0, 255]);
        assert_eq!(at(16, 8), [200, 0, 0, 255]);
        assert_eq!(at(10, 5), [0, 0, 0, 0], "the ground between them is clear");
    }

    #[test]
    fn nothing_is_cut_out_of_the_same_picture_or_of_mismatched_ones() {
        let one = flat_png(8, 8, [1, 2, 3], None);
        assert_eq!(cut_out_png(&one, &one), None, "nothing differs");
        let other = flat_png(9, 8, [1, 2, 3], None);
        assert_eq!(cut_out_png(&one, &other), None, "not the same size");
        assert_eq!(cut_out_png(b"not a png", &one), None);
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

    /// SPEC-14 "render pixels" ceiling: both edges exactly at
    /// `MAX_RENDER_EDGE_PX` (area exactly `MAX_RENDER_AREA_PX` too — the
    /// two coincide at this boundary, see `check_pixel_cap`'s own doc
    /// comment) is a legal, un-rejected size — the ceiling is a "must not
    /// exceed" bound, not a "must stay strictly under" one, the same
    /// `>` (not `>=`) convention every other ceiling in this workspace
    /// uses (`xenon_opc::container`, `xenon_xml::guard`).
    #[test]
    fn pixel_cap_boundary_is_inclusive_not_rejected() {
        assert_eq!(
            check_pixel_cap(MAX_RENDER_EDGE_PX, MAX_RENDER_EDGE_PX),
            Ok(())
        );
    }

    /// One edge one pixel past the ceiling, the other tiny: this is the
    /// case an area-only check would miss entirely (area = 16385, far
    /// under `MAX_RENDER_AREA_PX`) — it is caught here only because the
    /// per-edge check is independent of the area check, exactly the
    /// "thin, absurdly long canvas" shape App H's A10 abuse case names.
    /// Checked on *both* axes so neither `width_px`/`height_px` parameter
    /// is silently exempt from the ceiling.
    #[test]
    fn pixel_cap_rejects_one_edge_past_the_ceiling_even_with_tiny_area() {
        assert_eq!(
            check_pixel_cap(MAX_RENDER_EDGE_PX + 1, 1),
            Err(RasterError::PixelCap)
        );
        assert_eq!(
            check_pixel_cap(1, MAX_RENDER_EDGE_PX + 1),
            Err(RasterError::PixelCap)
        );
    }

    /// The real, previously-missing gap this run closes: a hostile
    /// `p:sldSz` resolving to an oversized-but-otherwise-valid canvas
    /// (not zero/negative/`u32`-overflowing — `InvalidDimensions` already
    /// caught those) must be rejected with the named `pixel_cap` ceiling
    /// **before** `Pixmap::new` ever runs, through this crate's own
    /// legacy P0 entry point (the live `xenon-core` render path is
    /// covered separately in `render.rs`'s own test module and, real end
    /// to end, in `xenon-core/tests/pixel_cap_e2e.rs`). 20000x720 px: an
    /// extreme aspect ratio whose *area* (14.4M px) sits far under
    /// `MAX_RENDER_AREA_PX` (268.4M) — this specific fixture is only ever
    /// caught by the per-edge check, proving that check load-bearing on
    /// its own, not merely redundant with the area check.
    #[test]
    fn render_shape_boxes_png_rejects_an_oversized_canvas_before_allocating() {
        let cx = 20_000i64 * 9525; // 20000px
        let cy = 720i64 * 9525; // 720px
        assert_eq!(
            render_shape_boxes_png(cx, cy, &[]),
            Err(RasterError::PixelCap)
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
