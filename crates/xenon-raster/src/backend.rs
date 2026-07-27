//! RN-REQ-18's backend trait (normative shape): `trait RasterBackend {
//! fn begin(w,h,dpi); fn fill_path(..); fn stroke_path(..); fn
//! blit_glyphs(..); fn set_clip(..); fn end() -> RgbaBuf }` — the spec
//! text is pseudocode, not a literal Rust signature; [`RasterBackend`]
//! below is this iteration's concrete adaptation, with a `tiny-skia`-
//! backed implementation ([`TinySkiaBackend`]). "Swapping backends
//! changes no caller code" (RN-REQ-18) is not yet exercised by a second
//! implementation — there is exactly one — but the trait boundary is real
//! (`crate::render` is written against `&mut dyn RasterBackend`, not
//! `TinySkiaBackend` directly).
//!
//! `blit_glyphs`/`set_clip` are part of the trait's normative shape but
//! are unreachable no-ops in this slice: no `GlyphRun`/`Clip` scene node
//! is ever built (no text shaping, no clip-stack semantics exist yet in
//! `xenon-layout`'s model input). Declaring them now (rather than growing
//! the trait later) is what makes "every implementation must pass the
//! identical RAS-* acceptance battery" (RN-REQ-18) a meaningful statement
//! about the trait's eventual full shape.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::raster::RasterError;

/// Straight (non-premultiplied) RGBA8 pixel buffer, row-major top-down —
/// what [`RasterBackend::end`] returns and what the pinned PNG encoder
/// (App K B.10) consumes directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaBuf {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, RGBA8 straight alpha, row-major.
    pub pixels: Vec<u8>,
}

/// sRGB8 + alpha (RN-REQ-6). Not premultiplied at this API boundary —
/// backends premultiply internally as their own implementation needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba8 {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel (255 = opaque).
    pub a: u8,
}

impl Rgba8 {
    /// Opaque white (this slice's background fill).
    pub const WHITE: Rgba8 = Rgba8 {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    /// Opaque black (this slice's stroke color).
    pub const BLACK: Rgba8 = Rgba8 {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
}

/// This slice's only path kind: an axis-aligned device-pixel rectangle
/// (`xenon-raster::scene`'s honesty note — every `Path` node is literally
/// a shape's resolved bounding rectangle, never a real preset/custom
/// outline).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectPath {
    /// Left edge, device px.
    pub x: f32,
    /// Top edge, device px.
    pub y: f32,
    /// Width, device px.
    pub w: f32,
    /// Height, device px.
    pub h: f32,
}

/// RN-REQ-18's backend trait (see module docs for the adaptation note).
pub trait RasterBackend {
    /// Allocate the target at `width_px x height_px` and paint the
    /// background solid (RN-INV-2 output caps / pre-alloc `E_RESOURCE`
    /// checks are `xenon-core`'s job at the public API boundary; this
    /// trait method's only failure is allocation itself).
    fn begin(
        &mut self,
        width_px: u32,
        height_px: u32,
        background: Rgba8,
    ) -> Result<(), RasterError>;
    /// Fill a path with a solid color (nonzero winding, RN-REQ-6/B.10).
    /// Unreachable in this slice's scene graph (every `Path` is stroked
    /// outline-only — `p:spPr` fill/line properties are not in the P0
    /// model yet); present so the trait's shape is complete.
    fn fill_path(&mut self, path: &RectPath, paint: Rgba8);
    /// Stroke a path's outline. This slice always strokes with a flat
    /// cap, miter join, solid pattern, at the hairline default width
    /// (`a:ln@w` absent/not-yet-modeled ⇒ 9525 EMU = 1px at scale 1.0,
    /// App K B.10's stroke-width table).
    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32);
    /// RN-REQ-19 glyph compositing — no-op (no `GlyphRun` nodes exist).
    fn blit_glyphs(&mut self);
    /// RN-REQ-20 clip-stack push (`true`) / pop (`false`) — no-op (no
    /// `Clip` nodes exist).
    fn set_clip(&mut self, active: bool);
    /// Finish and return the rendered buffer.
    fn end(&mut self) -> Result<RgbaBuf, RasterError>;
}

/// The `tiny-skia`-backed [`RasterBackend`] (App K B.1 "Raster" row,
/// RN-REQ-13): CPU only, analytic-coverage AA on, hinting off (N/A yet —
/// no glyphs), sRGB + premultiplied alpha internally, source-over only.
#[derive(Default)]
pub struct TinySkiaBackend {
    pixmap: Option<Pixmap>,
}

fn sk_paint(color: Rgba8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = true;
    paint
}

fn sk_rect(path: &RectPath) -> Option<Rect> {
    Rect::from_xywh(path.x, path.y, path.w, path.h)
}

impl RasterBackend for TinySkiaBackend {
    fn begin(
        &mut self,
        width_px: u32,
        height_px: u32,
        background: Rgba8,
    ) -> Result<(), RasterError> {
        let mut pixmap = Pixmap::new(width_px, height_px).ok_or(RasterError::PixmapAllocation)?;
        pixmap.fill(Color::from_rgba8(
            background.r,
            background.g,
            background.b,
            background.a,
        ));
        self.pixmap = Some(pixmap);
        Ok(())
    }

    fn fill_path(&mut self, path: &RectPath, paint: Rgba8) {
        let (Some(pixmap), Some(rect)) = (self.pixmap.as_mut(), sk_rect(path)) else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(sk_path) = pb.finish() {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32) {
        let (Some(pixmap), Some(rect)) = (self.pixmap.as_mut(), sk_rect(path)) else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = Stroke {
            width: width_px,
            ..Stroke::default()
        };
        let mut pb = PathBuilder::new();
        pb.push_rect(rect);
        if let Some(sk_path) = pb.finish() {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn blit_glyphs(&mut self) {}

    fn set_clip(&mut self, _active: bool) {}

    fn end(&mut self) -> Result<RgbaBuf, RasterError> {
        let pixmap = self.pixmap.take().ok_or(RasterError::PixmapAllocation)?;
        let width = pixmap.width();
        let height = pixmap.height();
        // This slice paints an opaque background then opaque strokes
        // only (source-over, alpha always 255 end to end), so
        // premultiplied RGB at alpha 255 already equals straight RGB —
        // no unpremultiply divide needed yet (documented shortcut, same
        // reasoning as `raster::render_shape_boxes_png`; a partial-alpha
        // fill in a future ticket is what makes the general B.10
        // unpremultiply formula load-bearing here).
        Ok(RgbaBuf {
            width,
            height,
            pixels: pixmap.data().to_vec(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn begin_fills_the_background() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(4, 4, Rgba8::WHITE).expect("alloc ok");
        let buf = backend.end().expect("end ok");
        assert_eq!(buf.width, 4);
        assert_eq!(buf.height, 4);
        assert!(buf
            .pixels
            .chunks_exact(4)
            .all(|p| p == [255, 255, 255, 255]));
    }

    #[test]
    fn zero_sized_target_is_rejected_not_panicked() {
        let mut backend = TinySkiaBackend::default();
        assert_eq!(
            backend.begin(0, 4, Rgba8::WHITE),
            Err(RasterError::PixmapAllocation)
        );
    }

    #[test]
    fn stroke_path_darkens_the_outline() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        backend.stroke_path(
            &RectPath {
                x: 1.0,
                y: 1.0,
                w: 8.0,
                h: 8.0,
            },
            Rgba8::BLACK,
            1.0,
        );
        let buf = backend.end().expect("end ok");
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }
}
