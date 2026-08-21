//! EMF/WMF metafile record-stream interpreter (SPEC-17 MEDIA-REQ-5): a
//! real, if deliberately scoped, GDI record parser + rasterizer for the
//! two legacy Windows metafile container formats [`crate::placeholder::
//! sniff_metafile`] already recognizes by signature but, before this
//! module, never looked inside — every EMF/WMF-backed `p:pic` (or OLE
//! preview, resolved through [`crate::placeholder::ole_object_placeholder`]'s
//! own sibling path) painted [`crate::placeholder::metafile_placeholder`]'s
//! fixed diagonal hatch regardless of what the metafile actually drew.
//!
//! **Scope, stated plainly (REL-REQ-5 "degrade, never fabricate" applies
//! throughout)**: this is not a general GDI player. It implements exactly
//! the record families real-world Office-embedded metafiles in this
//! project's own `Test_Examples/pptx` corpus actually use — verified by
//! hex-dumping and record-disassembling the real files, not guessed:
//! rectangle/ellipse/polygon/polyline/polypolygon vector fills+strokes,
//! `PatBlt` solid rectangle fills, a small solid-color pen/brush/font
//! object table, `SaveDC`/`RestoreDC`, window/viewport coordinate mapping
//! (WMF) and window/viewport/world-transform mapping (EMF), best-effort
//! single-run text (`EXTTEXTOUT`/`EMR_EXTTEXTOUTW`) painted with this
//! crate's own bundled Carlito fallback via a plain Unicode-cmap + glyph-
//! outline lookup (no shaping engine — see [`text`]'s own doc comment),
//! and a shared, bounded, uncompressed-DIB (`BITMAPINFOHEADER`, `BI_RGB`
//! only) decoder for the small icon/pattern bitmaps `META_DIBBITBLT`/
//! `META_DIBSTRETCHBLT`/`META_STRETCHDIB`/`EMR_STRETCHDIBITS` carry
//! inline (`EMR_BITBLT`'s own structurally different layout is not
//! decoded — `emf::paint_stretchdibits`'s own doc comment has the full
//! account). Every record type outside this set —
//! notably every *compressed* or `BI_BITFIELDS` DIB, every region/
//! palette/clip record, `META_ESCAPE`, EMF+ (GDI+ comment records) — is
//! recognized by its own declared size and skipped, never guessed at,
//! never aborting the rest of the stream (a metafile with one
//! unsupported record in the middle still renders every other record
//! around it).
//!
//! Every field read in every record layout implemented here was checked
//! against the real `[MS-WMF]`/`[MS-EMF]` Microsoft Open Specifications
//! pages (not reconstructed from memory) — see each submodule's own doc
//! comment for the specific section numbers/field orders that turned out
//! to matter (WMF's legacy reversed-declaration-order rect fields and
//! `Y`-before-`X` point fields especially, both cross-checked against
//! this project's own real extracted fixture bytes before being trusted).
//!
//! **REL-REQ-5, concretely**: every byte read in both submodules goes
//! through bounds-checked slicing (`get(..)`/`checked_*`, never a raw
//! index that can panic on truncated/adversarial input); a malformed
//! header, an impossible declared size, or a record claiming to run past
//! the buffer's own end stops the parse and returns `None` (falling back
//! to [`crate::placeholder::metafile_placeholder`] at the call site,
//! [`crate::render::decode_paintable_image`]'s own dispatch) rather than
//! panicking or fabricating a partial canvas from garbage. The rasterized
//! canvas' own pixel dimensions are clamped ([`MIN_CANVAS_DIM`]..=
//! [`MAX_CANVAS_DIM`] per side) regardless of what the metafile's own
//! header declares, and the record loop is capped at [`MAX_RECORDS`] —
//! both defend against a hostile file claiming an astronomical bounds
//! rectangle or an unbounded record stream.

mod dib;
mod emf;
mod text;
mod wmf;

use crate::backend::{ImageCrop, ImagePaint, Rgba8};
use crate::placeholder::MetafileKind;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Longest side, in pixels, the rasterized canvas is ever allowed to be —
/// generous enough for real embedded logos/screenshots to stay legible
/// once painted onto a typical picture-sized shape (the same "intrinsic
/// resolution doesn't need to match the shape's own size" posture
/// [`crate::placeholder::PLACEHOLDER_TILE_PX`]'s own doc comment already
/// states — [`crate::backend::RasterBackend::fill_quad_image`] maps the
/// whole image rect onto the shape's resolved quad regardless), capped
/// low enough that a hostile metafile declaring an astronomical logical
/// extent can never drive a multi-gigabyte pixel allocation.
pub(crate) const MAX_CANVAS_DIM: u32 = 1024;
/// Shortest side the rasterized canvas is ever allowed to be — avoids a
/// degenerate 0/1px allocation from a metafile declaring a zero or
/// near-zero logical extent.
pub(crate) const MIN_CANVAS_DIM: u32 = 16;
/// Hard ceiling on records processed from one metafile, independent of
/// what any header field declares — real fixtures in this corpus top out
/// around 3100 (WMF) / 1250 (EMF) records; this is a defensive multiple
/// of that, not a tuned-to-the-corpus value.
pub(crate) const MAX_RECORDS: usize = 200_000;

/// Top-level entry point [`crate::render::decode_paintable_image`] calls:
/// parse `raw_bytes` as the recognized `kind` and paint whatever this
/// module's own disclosed record subset understood into a fixed-size
/// [`ImagePaint`]. `None` on any parse failure, truncation, or a metafile
/// whose content this subset simply cannot make sense of (an empty/
/// pathological record stream, a canvas of zero drawable area, …) — the
/// caller's own fallback to [`crate::placeholder::metafile_placeholder`]
/// is what actually keeps MEDIA-REQ-3's "poster honesty" guarantee alive
/// for every metafile this module doesn't (yet) handle, exactly the same
/// "recognize the container, degrade gracefully on real content" split
/// [`crate::placeholder::sniff_metafile`]'s own doc comment already
/// establishes for the pre-existing sniff-only path.
#[must_use]
pub fn rasterize(raw_bytes: &[u8], kind: MetafileKind) -> Option<ImagePaint> {
    match kind {
        MetafileKind::Wmf => wmf::rasterize(raw_bytes),
        MetafileKind::Emf => emf::rasterize(raw_bytes),
    }
}

/// A resolved logical-units bounding box -> this module's own clamped
/// device pixel canvas size, preserving aspect ratio (never stretching a
/// wide logical extent into a square canvas or vice versa) — shared by
/// both [`wmf`] (window extent) and [`emf`] (header `rclFrame`/window
/// extent) since both ultimately reduce to "some positive logical width
/// and height, clamp and scale." Degenerate input (zero/negative/
/// overflowing extent) falls back to a square [`MAX_CANVAS_DIM`] canvas —
/// a defensive default, not a claim about the metafile's own real shape.
pub(crate) fn canvas_dims_for_aspect(logical_w: i64, logical_h: i64) -> (u32, u32) {
    if logical_w <= 0 || logical_h <= 0 {
        return (MAX_CANVAS_DIM, MAX_CANVAS_DIM);
    }
    let aspect = logical_w as f64 / logical_h as f64;
    let (w, h) = if aspect >= 1.0 {
        (
            MAX_CANVAS_DIM,
            ((MAX_CANVAS_DIM as f64) / aspect).round() as u32,
        )
    } else {
        (
            ((MAX_CANVAS_DIM as f64) * aspect).round() as u32,
            MAX_CANVAS_DIM,
        )
    };
    (
        w.clamp(MIN_CANVAS_DIM, MAX_CANVAS_DIM),
        h.clamp(MIN_CANVAS_DIM, MAX_CANVAS_DIM),
    )
}

/// A brush, reduced to exactly what this module's own paint ops need: a
/// solid fill color, or "no fill at all" (`BS_NULL`/`BS_HOLLOW`,
/// MS-WMF's own `LogBrush` table). Every other real `BrushStyle`
/// (`BS_HATCHED`, `BS_PATTERN`, `BS_DIBPATTERN*`) is deliberately folded
/// into [`GraphicsObject::Brush`]'s own construction site down to
/// whichever of these two is the closer honest approximation — see that
/// call site's own comment — rather than this type growing a hatch-
/// pattern or pattern-bitmap renderer neither real fixture in this
/// corpus's own record dump ever actually uses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Brush {
    Solid(Rgba8),
    Null,
}

/// A pen, reduced the same way [`Brush`] is: a solid stroke color +
/// width in logical units (converted to device px at paint time, once
/// the active coordinate mapping is known — never carried pre-scaled),
/// or "no stroke at all" (`PS_NULL`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pen {
    pub color: Rgba8,
    pub width_logical: i32,
    pub null: bool,
}

impl Pen {
    pub const DEFAULT: Pen = Pen {
        color: Rgba8 {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        width_logical: 1,
        null: false,
    };
}

/// A font, reduced to exactly what [`text`]'s own best-effort renderer
/// uses: a device-independent point size (from the object's own logical
/// height, sign and mapping-mode nuance both collapsed to a plain
/// positive magnitude — see [`GraphicsObject::Font`]'s own construction
/// site) and a bold/italic pair for [`crate::glyph::glyph_path_at`]'s own
/// faux-italic parameter (bold is not separately faked — Carlito Regular
/// is the only weight this module vendors, see [`text`]'s own doc
/// comment).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FontSpec {
    pub height_logical: i32,
    pub italic: bool,
}

impl FontSpec {
    pub const DEFAULT: FontSpec = FontSpec {
        height_logical: 240,
        italic: false,
    };
}

/// One entry of either format's own object table (WMF: implicit lowest-
/// free-index allocation, MS-WMF "Managing Objects" §3.1.4; EMF: an
/// explicit `ihObject`/`ihPen`/`ihBrush` handle the creating record
/// itself names, MS-EMF's own convention) — both submodules store
/// exactly this shared three-way enum, keyed by whatever index scheme
/// their own format uses, so [`Pen`]/[`Brush`]/[`FontSpec`] resolution at
/// `SelectObject` time is one shared match rather than two divergent
/// copies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum GraphicsObject {
    Pen(Pen),
    Brush(Brush),
    Font(FontSpec),
}

/// This module's own shared drawing surface: a thin, paint-op-level
/// wrapper over `tiny_skia::Pixmap` (already this crate's one approved
/// raster backend, `crate::backend`'s own doc comment) — deliberately
/// **not** built on [`crate::backend::RasterBackend`]'s own trait, which
/// is shaped around this crate's scene-graph "shape's own resolved
/// device quad" model (always exactly four corners); a GDI polygon/
/// polyline can have any vertex count and this canvas is filled directly
/// from parsed metafile point lists, not from a [`crate::scene`] node —
/// a new, narrower surface is more honest here than forcing an N-point
/// path through a 4-corner-shaped API.
pub(crate) struct Canvas {
    pixmap: Pixmap,
}

impl Canvas {
    /// A fully transparent canvas of exactly `(w, h)` device pixels —
    /// transparent, not white/opaque, so a metafile that never paints a
    /// background (the overwhelmingly common case: real GDI content
    /// assumes it is composited over whatever was already there) leaves
    /// the *shape's own* existing fill showing through at paint time,
    /// the same "no fabricated backdrop" posture every other decoded-
    /// image path in this crate already has for a source format with a
    /// genuine alpha channel.
    pub fn new(w: u32, h: u32) -> Option<Self> {
        let mut pixmap = Pixmap::new(w.max(1), h.max(1))?;
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        Some(Self { pixmap })
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// Fill a closed polygon — `even_odd` selects `ALTERNATE` (the WMF/
    /// EMF default polygon fill mode) vs. `WINDING`, MS-WMF §2.1.1.22
    /// `PolyFillMode Enumeration`. Fewer than 3 points, or a degenerate
    /// (zero-area) path, is silently a no-op — `tiny_skia::PathBuilder::
    /// finish` itself already returns `None` for a degenerate path, the
    /// same defensive posture `crate::backend`'s own `polygon_path`
    /// helper (this function's closest sibling) already established.
    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: Rgba8, even_odd: bool) {
        let Some(path) = closed_path(points) else {
            return;
        };
        let paint = sk_paint(color);
        let rule = if even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::Winding
        };
        self.pixmap
            .fill_path(&path, &paint, rule, Transform::identity(), None);
    }

    /// Stroke an open or closed polyline. `width_px < 1.0` is snapped up
    /// to a 1px hairline (a `0`-width WMF pen is explicitly "cosmetic,
    /// one device pixel", MS-WMF Pen Object's own doc comment) rather
    /// than silently vanishing.
    pub fn stroke_polyline(&mut self, points: &[(f32, f32)], color: Rgba8, width_px: f32) {
        if points.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        let (&(x0, y0), rest) = points.split_first().expect("len >= 2 checked above");
        pb.move_to(x0, y0);
        for &(x, y) in rest {
            pb.line_to(x, y);
        }
        let Some(path) = pb.finish() else {
            return;
        };
        let paint = sk_paint(color);
        let stroke = Stroke {
            width: width_px.max(1.0),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    /// Fill+stroke dispatch shared by every closed-shape record
    /// (rectangle/ellipse/polygon/…): a `Brush::Null` skips the fill, a
    /// null [`Pen`] skips the stroke — mirrors real GDI's own "outlined
    /// by the pen and filled by the brush... that are defined in the
    /// playback device context" wording every MS-WMF drawing-record page
    /// repeats verbatim.
    pub fn fill_and_stroke(
        &mut self,
        points: &[(f32, f32)],
        brush: Brush,
        pen: Pen,
        stroke_width_px: f32,
        even_odd: bool,
    ) {
        if let Brush::Solid(color) = brush {
            self.fill_polygon(points, color, even_odd);
        }
        if !pen.null {
            if let Some(path) = closed_path(points) {
                let paint = sk_paint(pen.color);
                let stroke = Stroke {
                    width: stroke_width_px.max(1.0),
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Miter,
                    ..Stroke::default()
                };
                self.pixmap
                    .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }

    /// Blit an already-decoded, straight-alpha, top-down RGBA8 buffer
    /// (`crate::metafile::dib::decode_dib`'s own output shape) onto this
    /// canvas at `(dst_x, dst_y)`, stretched to `(dst_w, dst_h)` device
    /// px — the shared paint step [`wmf`]/[`emf`] both reduce their own
    /// `DIBBITBLT`/`STRETCHDIB`/`STRETCHDIBITS`/`BITBLT` handling to once
    /// a DIB is actually decoded. A source or destination extent of zero
    /// (or a source pixel buffer whose length disagrees with its own
    /// declared `src_w`/`src_h`, defensively re-checked here rather than
    /// trusted from the caller) is a silent no-op, never a panic.
    ///
    /// **Deliberately `tiny_skia::PixmapPaint::default()`, i.e.
    /// `FilterQuality::Nearest`, checked against real PowerPoint rather
    /// than assumed** (`lo_sd_activex_picture.pptx` real-PowerPoint
    /// pixel-diff investigation, `docs/PROGRESS.md`): its own ActiveX
    /// fallback-picture icons are small inline DIBs stretched several
    /// times their own source size, and at `Nearest` this canvas
    /// reproduces visibly blocky/jagged source texels where real
    /// PowerPoint's own render (the *live* control, not this WMF preview)
    /// shows smooth antialiased edges — true on inspection. Switching to
    /// [`crate::backend::image_filter_quality`]'s own scale-derived rule
    /// (Bicubic magnifying, the same rule already correct for ordinary
    /// `p:pic` images) was tried and *measured worse*, not better: whole-
    /// slide diff against real PowerPoint went **3.09% -> 3.74%**
    /// (Bicubic) / **3.09% -> 3.43%** (Bilinear, also tried), the
    /// regression spread across nearly every one of the fixture's 17
    /// control icons, not concentrated in one outlier. The reason: this
    /// canvas's own source DIB is a small LibreOffice-baked *preview*
    /// bitmap, while real PowerPoint is not resampling that same source
    /// at all — it renders the live ActiveX control from its own,
    /// independently-sourced OLE `Picture` bitmap. Smoothing this
    /// module's own (wrong-resolution) source pixels doesn't converge
    /// toward a target that was never derived from them; it just moves
    /// the per-pixel error around, and empirically makes more of it cross
    /// the `>20`-per-pixel-sum diff threshold than `Nearest`'s blockiness
    /// does. Left at `Nearest`, the *measured*-better choice, even though
    /// it looks rougher up close — see this module's own top doc comment,
    /// REL-REQ-5 "degrade, never fabricate": guessing a "nicer-looking"
    /// filter here would be exactly that.
    pub fn blit_rgba_stretch(
        &mut self,
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        src_w: u32,
        src_h: u32,
        straight_rgba: &[u8],
    ) {
        if src_w == 0 || src_h == 0 || dst_w <= 0.0 || dst_h <= 0.0 {
            return;
        }
        if straight_rgba.len() != (src_w as usize) * (src_h as usize) * 4 {
            return;
        }
        let premultiplied = crate::image::premultiply(straight_rgba);
        let Some(src_size) = tiny_skia::IntSize::from_wh(src_w, src_h) else {
            return;
        };
        let Some(src_pixmap) = Pixmap::from_vec(premultiplied, src_size) else {
            return;
        };
        let sx = dst_w / src_w as f32;
        let sy = dst_h / src_h as f32;
        let transform = Transform::from_translate(dst_x, dst_y).pre_scale(sx, sy);
        self.pixmap.draw_pixmap(
            0,
            0,
            src_pixmap.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            transform,
            None,
        );
    }

    /// Fill an already-built `tiny_skia::Path` with an already-built
    /// `tiny_skia::Paint` directly — [`text`]'s own one call site, since
    /// a glyph outline ([`crate::backend::glyph_sk_path`]'s own output)
    /// is not a plain point-list polygon [`Self::fill_polygon`] can take;
    /// kept as a thin pass-through here (rather than exposing
    /// `self.pixmap` itself) so every real pixel-mutating call in this
    /// module still goes through one shared surface type.
    pub fn fill_path_raw(&mut self, path: &tiny_skia::Path, paint: &Paint<'_>) {
        self.pixmap
            .fill_path(path, paint, FillRule::Winding, Transform::identity(), None);
    }

    /// Finalize into the crate's own backend-agnostic paint-parameter
    /// shape — `tiny_skia::Pixmap`'s own storage is already premultiplied
    /// RGBA8, row-major top-down (the exact layout [`ImagePaint::
    /// premultiplied_rgba`]'s own doc comment requires), so this is a
    /// plain move, the same "no separate premultiply step" shortcut
    /// [`crate::backend::TinySkiaBackend::end`] already documents for
    /// its own, structurally identical, finalize step.
    pub fn into_image_paint(self) -> ImagePaint {
        let width = self.pixmap.width();
        let height = self.pixmap.height();
        ImagePaint {
            width,
            height,
            premultiplied_rgba: self.pixmap.take(),
            crop: ImageCrop::NONE,
        }
    }
}

fn closed_path(points: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let (&(x0, y0), rest) = points.split_first()?;
    if rest.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    for &(x, y) in rest {
        pb.line_to(x, y);
    }
    pb.close();
    pb.finish()
}

fn sk_paint(color: Rgba8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = true;
    paint
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn canvas_dims_for_aspect_clamps_a_wide_extent_to_the_max_on_its_long_side() {
        let (w, h) = canvas_dims_for_aspect(2000, 1000);
        assert_eq!(w, MAX_CANVAS_DIM);
        assert_eq!(h, MAX_CANVAS_DIM / 2);
    }

    #[test]
    fn canvas_dims_for_aspect_clamps_a_tall_extent_to_the_max_on_its_long_side() {
        let (w, h) = canvas_dims_for_aspect(1000, 2000);
        assert_eq!(h, MAX_CANVAS_DIM);
        assert_eq!(w, MAX_CANVAS_DIM / 2);
    }

    #[test]
    fn canvas_dims_for_aspect_falls_back_to_a_square_max_canvas_for_degenerate_input() {
        assert_eq!(canvas_dims_for_aspect(0, 100), (MAX_CANVAS_DIM, MAX_CANVAS_DIM));
        assert_eq!(canvas_dims_for_aspect(100, 0), (MAX_CANVAS_DIM, MAX_CANVAS_DIM));
        assert_eq!(canvas_dims_for_aspect(-5, 100), (MAX_CANVAS_DIM, MAX_CANVAS_DIM));
    }

    #[test]
    fn canvas_new_produces_a_fully_transparent_canvas() {
        let canvas = Canvas::new(8, 8).unwrap();
        let paint = canvas.into_image_paint();
        assert!(paint.premultiplied_rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn fill_polygon_paints_a_solid_rectangle() {
        let mut canvas = Canvas::new(10, 10).unwrap();
        canvas.fill_polygon(
            &[(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 9.0)],
            Rgba8 {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            false,
        );
        let paint = canvas.into_image_paint();
        let idx = (5 * 10 + 5) * 4;
        assert_eq!(
            paint.premultiplied_rgba[idx..idx + 4],
            [255, 0, 0, 255],
            "center pixel must be opaque red"
        );
        let corner = 0;
        assert_eq!(
            paint.premultiplied_rgba[corner..corner + 4],
            [0, 0, 0, 0],
            "outside the polygon must stay transparent"
        );
    }

    #[test]
    fn fill_polygon_with_fewer_than_three_points_is_a_no_op() {
        let mut canvas = Canvas::new(4, 4).unwrap();
        canvas.fill_polygon(
            &[(1.0, 1.0), (2.0, 2.0)],
            Rgba8 {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            false,
        );
        let paint = canvas.into_image_paint();
        assert!(paint.premultiplied_rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn stroke_polyline_paints_visible_pixels_along_the_line() {
        let mut canvas = Canvas::new(10, 10).unwrap();
        canvas.stroke_polyline(
            &[(1.0, 5.0), (8.0, 5.0)],
            Rgba8 {
                r: 0,
                g: 0,
                b: 255,
                a: 255,
            },
            2.0,
        );
        let paint = canvas.into_image_paint();
        let idx = (5 * 10 + 4) * 4;
        assert!(
            paint.premultiplied_rgba[idx + 3] > 0,
            "a pixel along the stroked line must be non-transparent"
        );
    }

    #[test]
    fn fill_and_stroke_skips_fill_for_a_null_brush_and_skips_stroke_for_a_null_pen() {
        let mut canvas = Canvas::new(10, 10).unwrap();
        canvas.fill_and_stroke(
            &[(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 9.0)],
            Brush::Null,
            Pen {
                null: true,
                ..Pen::DEFAULT
            },
            1.0,
            false,
        );
        let paint = canvas.into_image_paint();
        assert!(
            paint.premultiplied_rgba.iter().all(|&b| b == 0),
            "a null brush and null pen together must paint nothing at all"
        );
    }

    #[test]
    fn blit_rgba_stretch_rejects_a_mismatched_buffer_length_without_panicking() {
        let mut canvas = Canvas::new(10, 10).unwrap();
        // Declares 4x4 but supplies only a 2x2 buffer's worth of bytes.
        canvas.blit_rgba_stretch(0.0, 0.0, 10.0, 10.0, 4, 4, &[255u8; 2 * 2 * 4]);
        let paint = canvas.into_image_paint();
        assert!(paint.premultiplied_rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn blit_rgba_stretch_paints_the_source_pixel_at_the_destination() {
        let mut canvas = Canvas::new(4, 4).unwrap();
        // A solid opaque green 2x2 source, stretched to fill the whole canvas.
        let src = [0u8, 255, 0, 255].repeat(4);
        canvas.blit_rgba_stretch(0.0, 0.0, 4.0, 4.0, 2, 2, &src);
        let paint = canvas.into_image_paint();
        let idx = (2 * 4 + 2) * 4;
        assert_eq!(paint.premultiplied_rgba[idx..idx + 4], [0, 255, 0, 255]);
    }

    /// Locks in a deliberate, investigated-and-rejected finding (this
    /// function's own doc comment has the full account): a large
    /// magnifying stretch stays plain nearest-neighbor -- every
    /// destination pixel is an exact copy of one source texel, never a
    /// blend across a color seam -- because switching to a smoothing
    /// filter here was tried against the real fixture this behavior
    /// exists for (`lo_sd_activex_picture.pptx`) and *increased* the
    /// measured real-PowerPoint pixel diff (3.09% -> 3.43%/3.74%
    /// depending on filter), not decreased it. A 2x1 half-red/half-blue
    /// source stretched 10x wide must therefore land only ever pure red
    /// or pure blue at every destination pixel -- if this ever starts
    /// failing because someone re-adds a smoothing filter, that change
    /// needs its own fresh real-PowerPoint remeasurement, not just this
    /// test updated to match.
    #[test]
    fn blit_rgba_stretch_stays_nearest_neighbor_never_blending_across_a_magnified_seam() {
        let mut canvas = Canvas::new(20, 4).unwrap();
        let mut src = Vec::with_capacity(2 * 4);
        src.extend_from_slice(&[255, 0, 0, 255]); // left texel: opaque red
        src.extend_from_slice(&[0, 0, 255, 255]); // right texel: opaque blue
        canvas.blit_rgba_stretch(0.0, 0.0, 20.0, 4.0, 2, 1, &src);
        let paint = canvas.into_image_paint();
        let row_start = 2 * 20 * 4; // an interior row, avoiding top/bottom edge taps
        for x in 0..20 {
            let idx = row_start + x * 4;
            let px = &paint.premultiplied_rgba[idx..idx + 4];
            assert!(
                px == [255, 0, 0, 255] || px == [0, 0, 255, 255],
                "pixel {x} was {px:?}, neither pure source color -- nearest-neighbor stretch must \
                 never blend"
            );
        }
    }
}
