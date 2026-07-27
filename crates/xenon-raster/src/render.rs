//! End-to-end SPEC-05 driver for this slice: [`xenon_layout::scene::ResolvedScene`]
//! -> retained scene graph ([`crate::scene`]) -> [`crate::backend::TinySkiaBackend`]
//! -> pinned PNG bytes (App K B.10; RN-A1's reference pipeline, geometry/
//! paint halves only — no glyphs/fills/clips exist in this slice's scene
//! graph, so `RN-A1`'s `match node` only ever takes the `Path` arm).

use xenon_layout::math::emu_to_px;
use xenon_layout::scene::{ObjectId, ResolvedScene};

use crate::backend::{QuadPath, RasterBackend, RectPath, Rgba8, TinySkiaBackend};
use crate::raster::RasterError;
use crate::scene::{build_scene_with_kinds, paint_order, PathKind, SceneNode};

/// Render one resolved slide to PNG bytes under the pinned encoder
/// settings (App K B.10): RGBA8, bit depth 8, filter `None`, compression
/// level 6, chunk order IHDR->IDAT->IEND, no ancillary chunks. Render
/// scale is hardcoded to 1.0 (RN-INV-2's decimal-string `k` knob is a
/// later ticket) — `px = round_emu(emu, 9525)` at 96 DPI. Every shape is
/// stroked outline-only, never filled, and painted as a rectangle — see
/// [`render_scene_png_with_fills`] and
/// [`render_scene_png_with_fills_and_kinds`] for the richer siblings.
pub fn render_scene_png(resolved: &ResolvedScene) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(resolved, &[], &[])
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
    render_scene_png_core(resolved, fills, &[])
}

/// Like [`render_scene_png_with_fills`], but shapes whose `ObjectId`
/// appears in `kinds` paint as that [`PathKind`] (currently: a true
/// inscribed ellipse for `PathKind::Ellipse`) instead of a rectangle —
/// see [`crate::scene::build_scene_with_kinds`]'s docs for the exact
/// (tiny, honest) scope: only `rect`/`ellipse` `prstGeom` presets are
/// distinguished, everything else still renders as its bounding box.
pub fn render_scene_png_with_fills_and_kinds(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
) -> Result<Vec<u8>, RasterError> {
    render_scene_png_core(resolved, fills, kinds)
}

fn render_scene_png_core(
    resolved: &ResolvedScene,
    fills: &[(ObjectId, Rgba8)],
    kinds: &[(ObjectId, PathKind)],
) -> Result<Vec<u8>, RasterError> {
    let w = px_dimension(resolved.slide_w_emu).ok_or(RasterError::InvalidDimensions)?;
    let h = px_dimension(resolved.slide_h_emu).ok_or(RasterError::InvalidDimensions)?;

    let scene = build_scene_with_kinds(resolved, kinds);
    let mut backend = TinySkiaBackend::default();
    backend.begin(w, h, Rgba8::WHITE)?;
    for node in paint_order(&scene) {
        let SceneNode::Path {
            rect_px,
            quad_px,
            src,
            kind,
        } = node
        else {
            continue; // no other node kind is ever built in this slice
        };
        let fill = fills.iter().find(|(id, _)| *id == src.id).map(|&(_, f)| f);
        match kind {
            PathKind::Rect => {
                // The true (possibly rotated/flipped) quad, not the AABB
                // (RN-REQ-16): a shape with no rotation anywhere in its
                // ancestor chain has quad_px == rect_px's four corners,
                // so this renders identically to the old rect path in
                // that (common) case and correctly slanted otherwise.
                let Some(corners) = quad_f32(quad_px) else {
                    continue; // degenerate/out-of-range coordinates
                };
                let quad = QuadPath { corners };
                if let Some(fill) = fill {
                    backend.fill_quad(&quad, fill);
                }
                backend.stroke_quad(&quad, Rgba8::BLACK, 1.0);
            }
            PathKind::Ellipse => {
                // Still the unrotated bounding-box ellipse (a documented,
                // narrower gap than Rect's — see PathKind's doc comment).
                let (x, y, cx, cy) = *rect_px;
                let (Some(x), Some(y), Some(cx), Some(cy)) =
                    (i64_to_f32(x), i64_to_f32(y), i64_to_f32(cx), i64_to_f32(cy))
                else {
                    continue;
                };
                if cx <= 0.0 || cy <= 0.0 {
                    continue; // zero/negative extent: nothing to draw
                }
                let rect = RectPath { x, y, w: cx, h: cy };
                if let Some(fill) = fill {
                    backend.fill_ellipse(&rect, fill);
                }
                backend.stroke_ellipse(&rect, Rgba8::BLACK, 1.0);
            }
        }
    }
    let buf = backend.end()?;
    encode_png(buf.width, buf.height, &buf.pixels)
}

fn px_dimension(emu: i64) -> Option<u32> {
    let px = emu_to_px(emu);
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::affine::Affine2Fx;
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

        let corner_pixel = |png_bytes: &[u8]| -> [u8; 4] {
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let mut reader = decoder.read_info().expect("valid PNG");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("known size")];
            reader.next_frame(&mut buf).expect("decode frame");
            [buf[0], buf[1], buf[2], buf[3]]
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
    }
}
