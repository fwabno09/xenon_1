//! End-to-end SPEC-05 driver for this slice: [`xenon_layout::scene::ResolvedScene`]
//! -> retained scene graph ([`crate::scene`]) -> [`crate::backend::TinySkiaBackend`]
//! -> pinned PNG bytes (App K B.10; RN-A1's reference pipeline, geometry/
//! paint halves only — no glyphs/fills/clips exist in this slice's scene
//! graph, so `RN-A1`'s `match node` only ever takes the `Path` arm).

use xenon_layout::math::emu_to_px;
use xenon_layout::scene::{ObjectId, ResolvedScene};

use crate::backend::{RasterBackend, RectPath, Rgba8, TinySkiaBackend};
use crate::raster::RasterError;
use crate::scene::{build_scene, paint_order, SceneNode};

/// Render one resolved slide to PNG bytes under the pinned encoder
/// settings (App K B.10): RGBA8, bit depth 8, filter `None`, compression
/// level 6, chunk order IHDR->IDAT->IEND, no ancillary chunks. Render
/// scale is hardcoded to 1.0 (RN-INV-2's decimal-string `k` knob is a
/// later ticket) — `px = round_emu(emu, 9525)` at 96 DPI. Every shape is
/// stroked outline-only, never filled — see
/// [`render_scene_png_with_fills`] for the fill-aware sibling.
pub fn render_scene_png(resolved: &ResolvedScene) -> Result<Vec<u8>, RasterError> {
    render_scene_png_with_fills(resolved, &[])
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
    let w = px_dimension(resolved.slide_w_emu).ok_or(RasterError::InvalidDimensions)?;
    let h = px_dimension(resolved.slide_h_emu).ok_or(RasterError::InvalidDimensions)?;

    let scene = build_scene(resolved);
    let mut backend = TinySkiaBackend::default();
    backend.begin(w, h, Rgba8::WHITE)?;
    for node in paint_order(&scene) {
        let SceneNode::Path { rect_px, src } = node else {
            continue; // no other node kind is ever built in this slice
        };
        let (x, y, cx, cy) = *rect_px;
        let (Some(x), Some(y), Some(cx), Some(cy)) =
            (i64_to_f32(x), i64_to_f32(y), i64_to_f32(cx), i64_to_f32(cy))
        else {
            continue;
        };
        if cx <= 0.0 || cy <= 0.0 {
            continue; // zero/negative extent after conversion: nothing to draw
        }
        let rect = RectPath { x, y, w: cx, h: cy };
        if let Some(&(_, fill)) = fills.iter().find(|(id, _)| *id == src.id) {
            backend.fill_path(&rect, fill);
        }
        backend.stroke_path(&rect, Rgba8::BLACK, 1.0);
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
}
