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

/// Four device-pixel corners in perimeter order (a valid, non-self-
/// intersecting polygon winding) — RN-REQ-16's true rotated/flipped
/// quadrilateral (`xenon-layout::scene::ResolvedShape::device_corners`,
/// device-px-mapped), not just its axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadPath {
    /// The four corners, in order (no closing repeat — the backend
    /// closes the path itself).
    pub corners: [(f32, f32); 4],
}

/// `a:ln@cap` (App K B.10/`spec05.tex`'s own data table row: `"flat,
/// round, sq" -> "butt / round / square caps"`). Backend-agnostic (same
/// posture as [`Rgba8`] not leaking a raw `tiny_skia::Color`) — this
/// crate's one implementation maps it to `tiny_skia::LineCap` internally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    /// `cap="flat"`, or absent (ECMA's own default).
    #[default]
    Butt,
    /// `cap="rnd"`.
    Round,
    /// `cap="sq"`.
    Square,
}

/// `a:ln`'s join choice child (`a:round`/`a:bevel`/`a:miter`; App K
/// B.10's own data table row: `"a:round/bevel/miter" -> join`). The
/// miter *limit* is not part of this type: `spec05.tex` states it as
/// "miter limit 8.0 fixed" — a fixed engine policy, not a per-shape
/// `a:miter@lim` read, so there is nothing here to carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    /// `<a:miter/>`, or absent (ECMA's own default).
    #[default]
    Miter,
    /// `<a:round/>`.
    Round,
    /// `<a:bevel/>`.
    Bevel,
}

/// `a:ln`'s cap + join, always read together from the same element in
/// practice — bundled into one type rather than two independent
/// parameters on every stroke call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StrokeStyle {
    /// The line cap (butt/round/square).
    pub cap: LineCap,
    /// The line join (miter/round/bevel), miter limit fixed at 8.0.
    pub join: LineJoin,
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
    /// Fill a rectangular path with a solid color (nonzero winding,
    /// RN-REQ-6/B.10) — reachable via `crate::render`'s fill-aware
    /// entry points once a shape's `p:spPr`/`p:style` fill resolves to a
    /// color (`xenon-core::theme`).
    fn fill_path(&mut self, path: &RectPath, paint: Rgba8);
    /// Stroke a rectangular path's outline. This slice always strokes
    /// with a flat cap, miter join, solid pattern, at the hairline
    /// default width (`a:ln@w` absent/not-yet-modeled ⇒ 9525 EMU = 1px
    /// at scale 1.0, App K B.10's stroke-width table).
    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32);
    /// Fill an arbitrary (typically rotated/flipped) quadrilateral —
    /// RN-REQ-16's true device-space corners rather than a bounding box.
    fn fill_quad(&mut self, quad: &QuadPath, paint: Rgba8);
    /// Stroke a quadrilateral's outline, same hairline-default posture
    /// as [`Self::stroke_path`]. `style` maps `a:ln@cap`/`a:ln`'s join
    /// choice child (`Default::default()` — butt cap, miter join — for
    /// callers with no resolved style, byte-identical to this method's
    /// pre-`StrokeStyle` behavior).
    fn stroke_quad(&mut self, quad: &QuadPath, paint: Rgba8, width_px: f32, style: StrokeStyle);
    /// Fill the ellipse inscribed in `quad`'s true (typically rotated/
    /// flipped) parallelogram — `prstGeom prst="ellipse"`
    /// (`crate::scene::PathKind::Ellipse`), RN-REQ-16 extended to this
    /// preset: an axis-aligned `quad` gives exactly the old bounding-box
    /// inscribed ellipse; a rotated one gives the true rotated ellipse,
    /// not the ellipse inscribed in the rotated shape's *unrotated* AABB.
    fn fill_quad_ellipse(&mut self, quad: &QuadPath, paint: Rgba8);
    /// Stroke the ellipse inscribed in `quad`'s true parallelogram, same
    /// hairline-default posture as [`Self::stroke_path`], same `style`
    /// contract as [`Self::stroke_quad`].
    fn stroke_quad_ellipse(
        &mut self,
        quad: &QuadPath,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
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

/// `StrokeStyle` -> `tiny_skia::Stroke`, miter limit fixed at 8.0
/// (`spec05.tex`'s own "miter limit 8.0 fixed" policy — not a per-shape
/// `a:miter@lim` read, so there is no limit parameter to thread through
/// here).
fn sk_stroke(width_px: f32, style: StrokeStyle) -> Stroke {
    Stroke {
        width: width_px,
        miter_limit: 8.0,
        line_cap: match style.cap {
            LineCap::Butt => tiny_skia::LineCap::Butt,
            LineCap::Round => tiny_skia::LineCap::Round,
            LineCap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match style.join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        },
        ..Stroke::default()
    }
}

impl TinySkiaBackend {
    /// Shared fill body for [`RasterBackend::fill_path`]: an axis-aligned
    /// rectangle from `path`'s bounds.
    fn fill_shape(&mut self, path: &RectPath, paint: Rgba8) {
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

    /// Shared stroke body for [`RasterBackend::stroke_path`]; see
    /// [`Self::fill_shape`].
    fn stroke_shape(&mut self, path: &RectPath, paint: Rgba8, width_px: f32) {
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
}

/// Build a closed polygon path visiting `quad`'s four corners in order.
fn quad_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = quad.corners;
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.line_to(x2, y2);
    pb.line_to(x3, y3);
    pb.close();
    pb.finish()
}

/// The affine map from the unit circle's local frame (`[-1,1]^2`, origin
/// centered) to `quad`'s true device-space parallelogram: local `(-1,-1)
/// -> corners[0]` (top-left), `(1,-1) -> corners[1]` (top-right), `(-1,1)
/// -> corners[3]` (bottom-left) — the fourth corner (`corners[2]`,
/// bottom-right) is implied by affine-ness, same as every other
/// quadrilateral this crate builds (RN-REQ-16's corners always come from
/// a true affine transform, never an independently-authored fourth
/// point). Matches this project's own `Affine2Fx` convention exactly:
/// `Transform::from_row(sx, ky, kx, sy, tx, ty)` maps `x' = sx*x + kx*y +
/// tx`, `y' = ky*x + sy*y + ty` — the same `(a, b, c, d, e, f)` shape.
fn quad_ellipse_transform(quad: &QuadPath) -> Transform {
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let (ax, ay) = ((trx - tlx) / 2.0, (try_ - tly) / 2.0);
    let (cx, cy) = ((blx - tlx) / 2.0, (bly - tly) / 2.0);
    let (ex, ey) = (tlx + ax + cx, tly + ay + cy);
    Transform::from_row(ax, ay, cx, cy, ex, ey)
}

/// The ellipse inscribed in `quad`'s true parallelogram: a unit circle
/// (Bezier-approximated by [`PathBuilder::push_oval`]) with
/// [`quad_ellipse_transform`] applied to its control points — exact,
/// not an approximation, since cubic Beziers are affine-invariant (the
/// image of a Bezier curve under an affine map is exactly the Bezier
/// curve of the mapped control points). The control points are
/// transformed into device space *before* filling/stroking (rather than
/// passing the transform to `fill_path`/`stroke_path` directly), so a
/// hairline `width_px` stroke stays a constant device-pixel width
/// regardless of the quad's aspect ratio — the same posture
/// [`quad_path`]'s already-device-space corners give `fill_quad`/
/// `stroke_quad`.
fn quad_ellipse_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.push_oval(Rect::from_xywh(-1.0, -1.0, 2.0, 2.0)?);
    pb.finish()?.transform(quad_ellipse_transform(quad))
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
        self.fill_shape(path, paint);
    }

    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32) {
        self.stroke_shape(path, paint, width_px);
    }

    fn fill_quad(&mut self, quad: &QuadPath, paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = quad_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad(&mut self, quad: &QuadPath, paint: Rgba8, width_px: f32, style: StrokeStyle) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(sk_path) = quad_path(quad) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_ellipse(&mut self, quad: &QuadPath, paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_ellipse(
        &mut self,
        quad: &QuadPath,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(sk_path) = quad_ellipse_path(quad) {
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

    /// `StrokeStyle` -> `tiny_skia::Stroke` mapping, checked directly
    /// (this crate's own module, so the private `sk_stroke` helper is
    /// reachable) -- a pixel-level test can't easily discriminate join
    /// kinds on a closed rectangle/quad outline (miter/round/bevel look
    /// nearly identical at a plain 90-degree corner; the visible
    /// difference needs an acute angle or an open path, neither of which
    /// this crate's shapes are), so this checks the mapping logic
    /// directly instead of inferring it from painted pixels.
    #[test]
    fn sk_stroke_maps_cap_and_join_with_a_fixed_miter_limit() {
        let s = sk_stroke(2.0, StrokeStyle::default());
        assert_eq!(s.line_cap, tiny_skia::LineCap::Butt);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Miter);
        assert_eq!(s.miter_limit, 8.0, "spec05.tex's own fixed miter-8 policy");

        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Round,
                join: LineJoin::Round,
            },
        );
        assert_eq!(s.line_cap, tiny_skia::LineCap::Round);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Round);
        assert_eq!(s.miter_limit, 8.0, "fixed regardless of join kind");

        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Square,
                join: LineJoin::Bevel,
            },
        );
        assert_eq!(s.line_cap, tiny_skia::LineCap::Square);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Bevel);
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

    /// The discriminating property that proves `fill_quad_ellipse` paints
    /// an actual ellipse, not just `fill_quad` under a different name:
    /// the bounding box's corner pixel must stay untouched (outside the
    /// inscribed ellipse), while the center must be painted. An
    /// axis-aligned quad (corners == its own bounding rect) is this
    /// method's regression case for the old bounding-box-only ellipse.
    #[test]
    fn fill_quad_ellipse_paints_the_inscribed_ellipse_not_the_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_ellipse(&axis_aligned, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        assert_eq!(
            px(0, 0),
            [255, 255, 255, 255],
            "the bounding box's corner is outside the inscribed ellipse"
        );
        assert_eq!(
            px(10, 10),
            [0, 0, 0, 255],
            "the ellipse's center must be filled"
        );
    }

    #[test]
    fn stroke_quad_ellipse_darkens_the_outline_but_not_the_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(1.0, 1.0), (19.0, 1.0), (19.0, 19.0), (1.0, 19.0)],
        };
        backend.stroke_quad_ellipse(&axis_aligned, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        let corner_i = 0usize;
        assert_eq!(
            &buf.pixels[corner_i..corner_i + 4],
            &[255, 255, 255, 255],
            "the corner sits outside even the stroked ellipse's outline"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    /// The discriminating property that a *rotated* quad's inscribed
    /// ellipse is genuinely driven by the quad's own (possibly slanted)
    /// basis vectors, not by its axis-aligned bounding box (the gap
    /// RN-REQ-16 closed for `Rect`, this test closes for `Ellipse`): a
    /// diamond-shaped quad (a square rotated 45 degrees — both basis
    /// vectors have nonzero x *and* y components, exercising the
    /// transform's off-diagonal terms) has a true inscribed ellipse that
    /// is a *smaller* circle than the one inscribed in its own AABB (the
    /// diamond's corners touch the AABB's edge midpoints, but the
    /// diamond's own sides cut well inside the AABB). Concrete pixel-
    /// buffer divergence, not a hand-derived trig oracle — same posture
    /// as `scene.rs`'s rotated-quad test.
    #[test]
    fn fill_quad_ellipse_uses_the_quads_own_basis_not_its_aabb() {
        let diamond = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse(&diamond, Rgba8::BLACK);
        let buf_diamond = backend.end().expect("end ok");

        // The diamond's own axis-aligned bounding box, as its own quad —
        // what an AABB-only (pre-RN-REQ-16-for-ellipse) implementation
        // would have painted for this shape.
        let aabb = QuadPath {
            corners: [(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse(&aabb, Rgba8::BLACK);
        let buf_aabb = backend.end().expect("end ok");

        assert_ne!(
            buf_diamond.pixels, buf_aabb.pixels,
            "a rotated quad's inscribed ellipse must differ from the ellipse \
             inscribed in its own unrotated bounding box"
        );
    }

    /// The discriminating property for `fill_quad`: a diamond (a square
    /// rotated 45 degrees, corners at the midpoints of a 20x20 bounding
    /// box's edges) must leave the *bounding box's own corners* white
    /// (outside the diamond) while its center is filled — proving a real
    /// quad painted, not the bounding rectangle under a different name.
    #[test]
    fn fill_quad_paints_the_true_quad_not_its_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let diamond = QuadPath {
            corners: [(10.0, 0.0), (20.0, 10.0), (10.0, 20.0), (0.0, 10.0)],
        };
        backend.fill_quad(&diamond, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };
        assert_eq!(
            px(0, 0),
            [255, 255, 255, 255],
            "the bounding box's corner is outside the diamond"
        );
        assert_eq!(px(10, 10), [0, 0, 0, 255], "the diamond's center is filled");
    }

    #[test]
    fn stroke_quad_darkens_the_outline_but_not_the_bounding_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let diamond = QuadPath {
            corners: [(10.0, 1.0), (19.0, 10.0), (10.0, 19.0), (1.0, 10.0)],
        };
        backend.stroke_quad(&diamond, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        let corner_i = 0usize;
        assert_eq!(
            &buf.pixels[corner_i..corner_i + 4],
            &[255, 255, 255, 255],
            "the bounding box's corner sits outside the stroked diamond"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }
}
