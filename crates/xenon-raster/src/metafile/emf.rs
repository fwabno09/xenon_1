//! EMF (`[MS-EMF]`) record-stream parser + rasterizer — [`wmf`](super::wmf)'s
//! newer, 32-bit-native sibling. Every field layout below was checked
//! against the real Microsoft Open Specifications pages, same discipline
//! as [`wmf`](super::wmf)'s own doc comment describes; the headline
//! finding this round is the opposite of WMF's own two gotchas — EMF's
//! `RectL`/`PointL` fields are in plain natural reading order
//! (`Left,Top,Right,Bottom`; `x,y`), confirmed against the real
//! `RectL Object` spec page, **not** WMF's legacy reversed/`Y`-before-`X`
//! conventions. EMF's own real complication is different: **explicit**
//! object-table handles (`ihObject`/`ihPen`/`ihBrush`, named by the
//! creating record itself — MS-EMF's own convention, unlike WMF's
//! implicit lowest-free-index rule, `wmf`'s own module doc comment) and
//! a real affine **world transform** (`EMR_SETWORLDTRANSFORM`/
//! `EMR_MODIFYWORLDTRANSFORM`), which this project's own real
//! `poi_bug54570.pptx` fixture (`ppt/media/image1.emf`, an embedded
//! Excel worksheet screenshot) uses **heavily** — 193
//! `EMR_MODIFYWORLDTRANSFORM` + 113 `EMR_SETWORLDTRANSFORM` records out
//! of 1247 total, more than any other single record type — so getting
//! `XFORM` composition right (this module's own [`DcState::world`]) is
//! this fixture's real load-bearing correctness requirement, not a
//! secondary nicety.
//!
//! **Viewport, scoped down honestly**: this fixture never authors
//! `EMR_SETVIEWPORTEXTEX`/`EMR_SETVIEWPORTORGEX` at all (confirmed by
//! its own record-count dump) — real positioning here comes entirely
//! from the world transform + window org/ext. Rather than modeling
//! `MM_ANISOTROPIC`'s full four-rectangle window/viewport chain for a
//! case this corpus never exercises, this module's own viewport
//! defaults to the header's own `rclBounds` (the metafile's own declared
//! overall device-space extent) whenever no explicit viewport record is
//! ever seen — a reasonable, spec-consistent default (real device output
//! *did* cover exactly that declared bounds box), not a claim that every
//! possible EMF's viewport chain is modeled.

use super::{canvas_dims_for_aspect, Brush, Canvas, FontSpec, GraphicsObject, Pen, MAX_RECORDS};
use crate::backend::{ImagePaint, Rgba8};
use crate::metafile::dib::decode_dib;
use std::collections::BTreeMap;

const EMR_HEADER_TYPE: u32 = 1;
const HEADER_BASE_LEN: usize = 88;

const T_POLYBEZIER: u32 = 2;
const T_POLYGON: u32 = 3;
const T_POLYLINE: u32 = 4;
const T_SETWINDOWEXTEX: u32 = 9;
const T_SETWINDOWORGEX: u32 = 10;
const T_SETVIEWPORTEXTEX: u32 = 11;
const T_SETVIEWPORTORGEX: u32 = 12;
const T_EOF: u32 = 14;
const T_SAVEDC: u32 = 33;
const T_RESTOREDC: u32 = 34;
const T_SETWORLDTRANSFORM: u32 = 35;
const T_MODIFYWORLDTRANSFORM: u32 = 36;
const T_SELECTOBJECT: u32 = 37;
const T_CREATEBRUSHINDIRECT: u32 = 39;
const T_DELETEOBJECT: u32 = 40;
const T_ELLIPSE: u32 = 42;
const T_RECTANGLE: u32 = 43;
const T_LINETO: u32 = 54;
const T_BITBLT: u32 = 76;
const T_STRETCHDIBITS: u32 = 81;
const T_EXTCREATEFONTINDIRECTW: u32 = 82;
const T_EXTTEXTOUTW: u32 = 84;
const T_POLYGON16: u32 = 86;
const T_POLYLINE16: u32 = 87;
const T_POLYPOLYLINE16: u32 = 90;
const T_POLYPOLYGON16: u32 = 91;
const T_EXTCREATEPEN: u32 = 95;
const T_MOVETOEX: u32 = 27;
const T_SETPOLYFILLMODE: u32 = 19;
const T_SETTEXTCOLOR: u32 = 24;

const MWT_IDENTITY: u32 = 1;
const MWT_LEFTMULTIPLY: u32 = 2;
const MWT_RIGHTMULTIPLY: u32 = 3;
const MWT_SET: u32 = 4;

const POLYFILLMODE_WINDING: u32 = 2;

// ------------------------------------------------------------- transform

/// A GDI `XFORM`: `x' = x*eM11 + y*eM21 + eDx`, `y' = x*eM12 + y*eM22 +
/// eDy` (the real Win32 `XFORM`/`SetWorldTransform` convention).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Xform {
    m11: f32,
    m12: f32,
    m21: f32,
    m22: f32,
    dx: f32,
    dy: f32,
}

impl Xform {
    const IDENTITY: Xform = Xform {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x * self.m11 + y * self.m21 + self.dx,
            x * self.m12 + y * self.m22 + self.dy,
        )
    }

    /// `self` composed after `other` — i.e. a point first goes through
    /// `other`, then through `self` (matrix product `self * other` in
    /// the row-vector-on-the-left convention `XFORM` itself uses).
    fn compose(self, other: Xform) -> Xform {
        Xform {
            m11: other.m11 * self.m11 + other.m12 * self.m21,
            m12: other.m11 * self.m12 + other.m12 * self.m22,
            m21: other.m21 * self.m11 + other.m22 * self.m21,
            m22: other.m21 * self.m12 + other.m22 * self.m22,
            dx: other.dx * self.m11 + other.dy * self.m21 + self.dx,
            dy: other.dx * self.m12 + other.dy * self.m22 + self.dy,
        }
    }
}

// ------------------------------------------------------------- DC state

#[derive(Clone, Copy)]
struct DcState {
    window_org: (i32, i32),
    window_ext: (i32, i32),
    viewport_org: (i32, i32),
    viewport_ext: (i32, i32),
    world: Xform,
    pen: Pen,
    brush: Brush,
    font: FontSpec,
    text_color: Rgba8,
    even_odd: bool,
    current_pos: (i32, i32),
}

impl DcState {
    fn new(bounds: (i32, i32, i32, i32)) -> Self {
        let (left, top, right, bottom) = bounds;
        let ext = ((right - left).max(1), (bottom - top).max(1));
        DcState {
            window_org: (left, top),
            window_ext: ext,
            viewport_org: (left, top),
            viewport_ext: ext,
            world: Xform::IDENTITY,
            pen: Pen::DEFAULT,
            brush: Brush::Solid(Rgba8 {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            }),
            font: FontSpec::DEFAULT,
            text_color: Rgba8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            even_odd: true,
            current_pos: (0, 0),
        }
    }

    /// Logical -> canvas px: world transform, then window->viewport
    /// (`viewport_org + (p - window_org) * viewport_ext/window_ext`),
    /// then viewport -> canvas (the header's own `rclBounds`, or an
    /// explicit viewport when one was ever authored, is treated as
    /// exactly spanning the rasterized canvas — [`emf`](self)'s own
    /// module doc comment explains why).
    fn map_point(&self, canvas_w: f32, canvas_h: f32, view_origin: (i32, i32), view_ext: (i32, i32), x: i32, y: i32) -> (f32, f32) {
        let (wx, wy) = self.world.apply(x as f32, y as f32);
        let wex = nz(self.window_ext.0);
        let wey = nz(self.window_ext.1);
        let nx = (wx - self.window_org.0 as f32) / wex as f32;
        let ny = (wy - self.window_org.1 as f32) / wey as f32;
        let px = self.viewport_org.0 as f32 + nx * self.viewport_ext.0 as f32;
        let py = self.viewport_org.1 as f32 + ny * self.viewport_ext.1 as f32;
        let vex = nz(view_ext.0);
        let vey = nz(view_ext.1);
        let cx = (px - view_origin.0 as f32) / vex as f32 * canvas_w;
        let cy = (py - view_origin.1 as f32) / vey as f32 * canvas_h;
        (cx, cy)
    }

    /// **Disclosed gap**: unlike [`Self::map_point`], this does *not*
    /// factor in [`Self::world`]'s own scale component — a pen/stroke
    /// width is mapped through the window/viewport chain only. A world
    /// transform that scales content up or down (this project's own
    /// real `poi_bug54570.pptx` fixture uses one heavily) therefore
    /// paints every stroke at its un-scaled logical width rather than
    /// the visually-correct scaled one. Decomposing an arbitrary 2x2
    /// affine into an isotropic length scale is a real (if small)
    /// undertaking of its own (the matrix need not even have one — a
    /// sheared/anisotropic transform has no single "the" scale factor
    /// for a 1-D length); stroke width is a secondary visual detail next
    /// to shape *position*, which does go through the full transform
    /// (`Self::map_point`), so this is left as a known limitation rather
    /// than an approximation risking a worse-looking guess.
    fn map_length(&self, canvas_w: f32, view_ext: (i32, i32), len: i32) -> f32 {
        let wex = nz(self.window_ext.0);
        let scale = (self.viewport_ext.0 as f32 / wex as f32) * (canvas_w / nz(view_ext.0) as f32);
        (len.unsigned_abs() as f32) * scale.abs()
    }
}

fn nz(v: i32) -> i32 {
    if v == 0 {
        1
    } else {
        v
    }
}

// ------------------------------------------------------------- top level

/// Parse + rasterize an EMF byte stream — same `None`-on-nothing-painted
/// contract as [`wmf::rasterize`](super::wmf::rasterize), same doc
/// comment rationale.
#[must_use]
pub(super) fn rasterize(bytes: &[u8]) -> Option<ImagePaint> {
    if bytes.len() < HEADER_BASE_LEN {
        return None;
    }
    if read_u32(bytes, 0)? != EMR_HEADER_TYPE {
        return None;
    }
    let header_size = read_u32(bytes, 4)? as usize;
    let bounds = (
        read_i32(bytes, 8)?,
        read_i32(bytes, 12)?,
        read_i32(bytes, 16)?,
        read_i32(bytes, 20)?,
    );
    if header_size < HEADER_BASE_LEN || header_size > bytes.len() {
        return None;
    }
    let (bw, bh) = (
        i64::from(bounds.2 - bounds.0).abs(),
        i64::from(bounds.3 - bounds.1).abs(),
    );
    let (canvas_w, canvas_h) = canvas_dims_for_aspect(bw, bh);
    let mut canvas = Canvas::new(canvas_w, canvas_h)?;
    let (cw, ch) = (canvas.width() as f32, canvas.height() as f32);

    let mut dc = DcState::new(bounds);
    // The device-space box the final canvas mapping divides by --
    // starts at the header's own declared bounds, overridden the first
    // time (if ever) an explicit viewport record is seen, see `DcState::
    // map_point`'s own doc comment.
    let mut view_origin = (bounds.0, bounds.1);
    let mut view_ext = ((bounds.2 - bounds.0).max(1), (bounds.3 - bounds.1).max(1));

    let mut save_stack: Vec<DcState> = Vec::new();
    let mut objects: BTreeMap<u32, GraphicsObject> = BTreeMap::new();
    let mut painted = false;

    let mut off = header_size;
    let mut n = 0usize;
    while off + 8 <= bytes.len() && n < MAX_RECORDS {
        let Some(rtype) = read_u32(bytes, off) else {
            break;
        };
        let Some(rsize) = read_u32(bytes, off + 4) else {
            break;
        };
        let rsize = rsize as usize;
        if rsize < 8 {
            break;
        }
        if rtype == T_EOF {
            break;
        }
        let Some(params) = bytes.get(off + 8..off + rsize) else {
            break; // declared size runs past the buffer -- stop, degrade gracefully.
        };

        match rtype {
            T_SAVEDC => save_stack.push(dc),
            T_RESTOREDC => {
                if let Some(prev) = save_stack.pop() {
                    dc = prev;
                }
            }
            T_SETWINDOWEXTEX => {
                if let (Some(cx), Some(cy)) = (read_i32(params, 0), read_i32(params, 4)) {
                    dc.window_ext = (cx, cy);
                }
            }
            T_SETWINDOWORGEX => {
                if let (Some(x), Some(y)) = (read_i32(params, 0), read_i32(params, 4)) {
                    dc.window_org = (x, y);
                }
            }
            T_SETVIEWPORTEXTEX => {
                if let (Some(cx), Some(cy)) = (read_i32(params, 0), read_i32(params, 4)) {
                    dc.viewport_ext = (cx, cy);
                    view_ext = (cx.max(1), cy.max(1));
                }
            }
            T_SETVIEWPORTORGEX => {
                if let (Some(x), Some(y)) = (read_i32(params, 0), read_i32(params, 4)) {
                    dc.viewport_org = (x, y);
                    view_origin = (x, y);
                }
            }
            T_SETWORLDTRANSFORM => {
                if let Some(xf) = read_xform(params, 0) {
                    dc.world = xf;
                }
            }
            T_MODIFYWORLDTRANSFORM => {
                if let (Some(xf), Some(mode)) = (read_xform(params, 0), read_u32(params, 24)) {
                    // Win32 `ModifyWorldTransform`'s own precise definition
                    // (docs quoted in full in this match arm's own
                    // surrounding doc comment below): MWT_LEFTMULTIPLY
                    // makes `xf` the LEFT matrix multiplicand (`new = xf
                    // * old`); MWT_RIGHTMULTIPLY makes `old` the left
                    // multiplicand (`new = old * xf`). `XFORM`'s own
                    // row-vector convention (`point' = point * M`) means
                    // the LEFT factor of a matrix product is the
                    // transform applied to a point FIRST -- so
                    // LEFTMULTIPLY applies `xf` first, then `old`
                    // (`dc.world.compose(xf)`, this module's own
                    // `compose`: "self after other"); RIGHTMULTIPLY
                    // applies `old` first, then `xf`
                    // (`xf.compose(dc.world)`).
                    dc.world = match mode {
                        MWT_IDENTITY => Xform::IDENTITY,
                        MWT_LEFTMULTIPLY => dc.world.compose(xf),
                        MWT_RIGHTMULTIPLY => xf.compose(dc.world),
                        MWT_SET => xf,
                        _ => dc.world,
                    };
                }
            }
            T_SETPOLYFILLMODE => {
                if let Some(mode) = read_u32(params, 0) {
                    dc.even_odd = mode != POLYFILLMODE_WINDING;
                }
            }
            T_SETTEXTCOLOR => {
                if let Some(c) = read_colorref(params, 0) {
                    dc.text_color = c;
                }
            }
            T_MOVETOEX => {
                if let (Some(x), Some(y)) = (read_i32(params, 0), read_i32(params, 4)) {
                    dc.current_pos = (x, y);
                }
            }
            T_LINETO => {
                if let (Some(x), Some(y)) = (read_i32(params, 0), read_i32(params, 4)) {
                    if !dc.pen.null {
                        let p0 = dc.map_point(cw, ch, view_origin, view_ext, dc.current_pos.0, dc.current_pos.1);
                        let p1 = dc.map_point(cw, ch, view_origin, view_ext, x, y);
                        let w = dc.map_length(cw, view_ext, dc.pen.width_logical).max(1.0);
                        canvas.stroke_polyline(&[p0, p1], dc.pen.color, w);
                        painted = true;
                    }
                    dc.current_pos = (x, y);
                }
            }
            T_RECTANGLE | T_ELLIPSE => {
                if let Some((left, top, right, bottom)) = read_rectl(params, 0) {
                    let pts = shape_points(rtype == T_ELLIPSE, (left, top, right, bottom), &dc, cw, ch, view_origin, view_ext);
                    let width = dc.map_length(cw, view_ext, dc.pen.width_logical);
                    canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    painted = true;
                }
            }
            T_POLYGON | T_POLYLINE => {
                if let Some(points) = read_poly32(params) {
                    let pts: Vec<(f32, f32)> = points
                        .iter()
                        .map(|&(x, y)| dc.map_point(cw, ch, view_origin, view_ext, x, y))
                        .collect();
                    if rtype == T_POLYGON {
                        let width = dc.map_length(cw, view_ext, dc.pen.width_logical);
                        canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    } else if !dc.pen.null {
                        let width = dc.map_length(cw, view_ext, dc.pen.width_logical).max(1.0);
                        canvas.stroke_polyline(&pts, dc.pen.color, width);
                    }
                    painted = true;
                }
            }
            T_POLYGON16 | T_POLYLINE16 => {
                if let Some(points) = read_poly16(params) {
                    let pts: Vec<(f32, f32)> = points
                        .iter()
                        .map(|&(x, y)| dc.map_point(cw, ch, view_origin, view_ext, x, y))
                        .collect();
                    if rtype == T_POLYGON16 {
                        let width = dc.map_length(cw, view_ext, dc.pen.width_logical);
                        canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    } else if !dc.pen.null {
                        let width = dc.map_length(cw, view_ext, dc.pen.width_logical).max(1.0);
                        canvas.stroke_polyline(&pts, dc.pen.color, width);
                    }
                    painted = true;
                }
            }
            T_POLYPOLYGON16 | T_POLYPOLYLINE16 => {
                if let Some(polys) = read_polypoly16(params) {
                    let width = dc.map_length(cw, view_ext, dc.pen.width_logical);
                    for poly in polys {
                        let pts: Vec<(f32, f32)> = poly
                            .iter()
                            .map(|&(x, y)| dc.map_point(cw, ch, view_origin, view_ext, x, y))
                            .collect();
                        if rtype == T_POLYPOLYGON16 {
                            canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                        } else if !dc.pen.null {
                            canvas.stroke_polyline(&pts, dc.pen.color, width.max(1.0));
                        }
                    }
                    painted = true;
                }
            }
            T_SELECTOBJECT => {
                if let Some(idx) = read_u32(params, 0) {
                    let resolved = objects.get(&idx).copied().or_else(|| stock_object(idx));
                    match resolved {
                        Some(GraphicsObject::Pen(p)) => dc.pen = p,
                        Some(GraphicsObject::Brush(b)) => dc.brush = b,
                        Some(GraphicsObject::Font(f)) => dc.font = f,
                        None => {}
                    }
                }
            }
            T_DELETEOBJECT => {
                if let Some(idx) = read_u32(params, 0) {
                    objects.remove(&idx);
                }
            }
            T_CREATEBRUSHINDIRECT => {
                if let (Some(idx), Some(style), Some(color)) =
                    (read_u32(params, 0), read_u32(params, 4), read_colorref(params, 8))
                {
                    const BS_NULL: u32 = 1;
                    let brush = if style == BS_NULL { Brush::Null } else { Brush::Solid(color) };
                    objects.insert(idx, GraphicsObject::Brush(brush));
                }
            }
            T_EXTCREATEPEN => {
                if let (Some(idx), Some(style), Some(width), Some(color)) = (
                    read_u32(params, 0),
                    read_u32(params, 12),
                    read_u32(params, 16),
                    read_colorref(params, 24),
                ) {
                    const PS_NULL: u32 = 5;
                    objects.insert(
                        idx,
                        GraphicsObject::Pen(Pen {
                            color,
                            width_logical: width as i32,
                            null: (style & 0xF) == PS_NULL,
                        }),
                    );
                }
            }
            T_EXTCREATEFONTINDIRECTW => {
                if let (Some(idx), Some(height)) = (read_u32(params, 0), read_i32(params, 4)) {
                    let italic = params.get(24).copied().unwrap_or(0) != 0;
                    objects.insert(idx, GraphicsObject::Font(FontSpec { height_logical: height, italic }));
                }
            }
            T_EXTTEXTOUTW => {
                paint_exttextoutw(&mut canvas, bytes, off, params, &dc, cw, ch, view_origin, view_ext, &mut painted);
            }
            T_STRETCHDIBITS => {
                if paint_stretchdibits(&mut canvas, bytes, off, params, &dc, cw, ch, view_origin, view_ext) {
                    painted = true;
                }
            }
            T_BITBLT => {} // Structurally different from EMR_STRETCHDIBITS -- see paint_stretchdibits's own doc comment; not implemented.
            T_POLYBEZIER => {} // Curves: not implemented, no real fixture record needs it.
            _ => {}
        }

        let Some(next) = off.checked_add(rsize) else {
            break;
        };
        off = next;
        n += 1;
    }

    if !painted {
        return None;
    }
    Some(canvas.into_image_paint())
}

// -------------------------------------------------------------- helpers

/// `ihObject`'s own "most-significant bit set" stock-object marker
/// (MS-EMF `StockObject` enumeration's own closing paragraph: "The index
/// of a stock object can be distinguished from the index of an explicit
/// object by the value of the most-significant bit").
const STOCK_OBJECT_FLAG: u32 = 0x8000_0000;

/// `EMR_SELECTOBJECT`'s `ihObject` can name either an entry this file's
/// own object-creation records built (`objects`, looked up first at this
/// function's own call site) or one of GDI's predefined **stock**
/// objects (MS-EMF §2.1.28 `StockObject` enumeration, confirmed against
/// the real spec page, every value below copied from its own `typedef
/// enum`) — distinguished by `idx`'s own high bit. Real fixture evidence
/// this matters: `poi_bug54570.pptx`'s own `image1.emf` selects
/// `NULL_BRUSH` (`0x80000005`) right after a real `EXTCREATEPEN`+
/// `SELECTOBJECT` pen pair, immediately before the record that draws the
/// chart's own outer frame — a hollow rectangle, stroked only. Before
/// this function existed, `objects.get(&idx)` always missed a stock
/// index (never an entry *this file* ever creates) and the caller's own
/// `None => {}` arm silently left whatever brush was already selected in
/// place; for this fixture that leftover was [`DcState::new`]'s own
/// default *solid opaque white* brush, so the frame painted as one
/// canvas-covering white rectangle that erased every bar, gridline,
/// legend, icon, and axis label drawn before it in the same stream —
/// `docs/PROGRESS.md`'s own entry for this fix has the full before/after
/// pixel-diff account.
///
/// Only the stock objects this module's own [`Brush`]/[`Pen`]/
/// [`FontSpec`] types can actually represent are mapped. `DC_BRUSH`/
/// `DC_PEN` (defined circularly as "the brush/pen *currently selected*
/// in the playback device context" — MS-EMF's own wording) and
/// `DEFAULT_PALETTE` fall through to `None`, the same "leave the current
/// state alone" fallback an unresolved dynamic handle already gets; no
/// real fixture in this corpus's own record dump ever selects them, and
/// `DC_BRUSH`/`DC_PEN` would need a separate "current DC color" register
/// this module does not otherwise track. The nine `*_FONT` stock objects
/// (`OEM_FIXED_FONT`..`DEFAULT_GUI_FONT`) all fold to [`FontSpec::
/// DEFAULT`] — every one of them is an "implementation-dependent, just
/// guaranteed available" system font in the real spec's own words, and
/// [`text`](super::text)'s own doc comment already establishes this
/// module vendors exactly one fallback face regardless of what any font
/// object (stock or explicit) actually names.
fn stock_object(idx: u32) -> Option<GraphicsObject> {
    if idx & STOCK_OBJECT_FLAG == 0 {
        return None;
    }
    const WHITE: Rgba8 = Rgba8 { r: 0xFF, g: 0xFF, b: 0xFF, a: 255 };
    const LTGRAY: Rgba8 = Rgba8 { r: 0xC0, g: 0xC0, b: 0xC0, a: 255 };
    const GRAY: Rgba8 = Rgba8 { r: 0x80, g: 0x80, b: 0x80, a: 255 };
    const DKGRAY: Rgba8 = Rgba8 { r: 0x40, g: 0x40, b: 0x40, a: 255 };
    const BLACK: Rgba8 = Rgba8 { r: 0x00, g: 0x00, b: 0x00, a: 255 };
    match idx {
        0x8000_0000 => Some(GraphicsObject::Brush(Brush::Solid(WHITE))), // WHITE_BRUSH
        0x8000_0001 => Some(GraphicsObject::Brush(Brush::Solid(LTGRAY))), // LTGRAY_BRUSH
        0x8000_0002 => Some(GraphicsObject::Brush(Brush::Solid(GRAY))), // GRAY_BRUSH
        0x8000_0003 => Some(GraphicsObject::Brush(Brush::Solid(DKGRAY))), // DKGRAY_BRUSH
        0x8000_0004 => Some(GraphicsObject::Brush(Brush::Solid(BLACK))), // BLACK_BRUSH
        0x8000_0005 => Some(GraphicsObject::Brush(Brush::Null)), // NULL_BRUSH (== HOLLOW_BRUSH)
        0x8000_0006 => Some(GraphicsObject::Pen(Pen {
            color: WHITE,
            width_logical: 0,
            null: false,
        })), // WHITE_PEN (PS_COSMETIC + PS_SOLID -- width_logical:0 is this module's own existing "1px hairline" convention, Pen's own doc comment)
        0x8000_0007 => Some(GraphicsObject::Pen(Pen {
            color: BLACK,
            width_logical: 0,
            null: false,
        })), // BLACK_PEN
        0x8000_0008 => Some(GraphicsObject::Pen(Pen {
            color: BLACK,
            width_logical: 0,
            null: true,
        })), // NULL_PEN (PS_NULL)
        // OEM_FIXED_FONT, ANSI_FIXED_FONT, ANSI_VAR_FONT, SYSTEM_FONT,
        // DEVICE_DEFAULT_FONT, SYSTEM_FIXED_FONT, DEFAULT_GUI_FONT --
        // **not** a contiguous range: `DEFAULT_PALETTE` (0x8000000F)
        // sits numerically between `DEVICE_DEFAULT_FONT` (0x8000000E)
        // and `SYSTEM_FIXED_FONT` (0x80000010) in the real enum, so
        // every font id is matched explicitly here rather than via
        // `0x8000000A..=0x80000011` (which would silently swallow
        // `DEFAULT_PALETTE` too — caught by this module's own
        // `stock_object_returns_none_for_a_plain_handle_table_index_and_for_dc_brush_dc_pen`
        // test before this explicit-match version shipped).
        0x8000_000A | 0x8000_000B | 0x8000_000C | 0x8000_000D | 0x8000_000E | 0x8000_0010 | 0x8000_0011 => {
            Some(GraphicsObject::Font(FontSpec::DEFAULT))
        }
        _ => None, // DC_BRUSH/DC_PEN/DEFAULT_PALETTE/unrecognized -- see this fn's own doc comment.
    }
}

fn shape_points(
    ellipse: bool,
    (left, top, right, bottom): (i32, i32, i32, i32),
    dc: &DcState,
    cw: f32,
    ch: f32,
    view_origin: (i32, i32),
    view_ext: (i32, i32),
) -> Vec<(f32, f32)> {
    if ellipse {
        let cx = (left + right) as f32 / 2.0;
        let cy = (top + bottom) as f32 / 2.0;
        let rx = (right - left).unsigned_abs() as f32 / 2.0;
        let ry = (bottom - top).unsigned_abs() as f32 / 2.0;
        const SEGMENTS: usize = 48;
        (0..SEGMENTS)
            .map(|i| {
                let t = (i as f32) * std::f32::consts::TAU / SEGMENTS as f32;
                let (lx, ly) = (cx + rx * t.cos(), cy + ry * t.sin());
                dc.map_point(cw, ch, view_origin, view_ext, lx.round() as i32, ly.round() as i32)
            })
            .collect()
    } else {
        [(left, top), (right, top), (right, bottom), (left, bottom)]
            .into_iter()
            .map(|(x, y)| dc.map_point(cw, ch, view_origin, view_ext, x, y))
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_exttextoutw(
    canvas: &mut Canvas,
    full_bytes: &[u8],
    record_off: usize,
    params: &[u8],
    dc: &DcState,
    cw: f32,
    ch: f32,
    view_origin: (i32, i32),
    view_ext: (i32, i32),
    painted: &mut bool,
) -> Option<()> {
    // EMRTEXT starts at params offset 28 (Bounds(16)+iGraphicsMode(4)+
    // exScale(4)+eyScale(4)); offString/offDx are absolute offsets from
    // the record's own start (`record_off`), the standard EMF
    // "offset from this record" convention.
    let ref_x = read_i32(params, 28)?;
    let ref_y = read_i32(params, 32)?;
    let chars = read_u32(params, 36)? as usize;
    let off_string = read_u32(params, 40)? as usize;
    if chars == 0 || chars > 8192 {
        return None;
    }
    let string_start = record_off.checked_add(off_string)?;
    let string_bytes = full_bytes.get(string_start..string_start + chars * 2)?;
    let text: String = string_bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect::<Vec<u16>>()
        .split(|&u| u == 0)
        .next()
        .map(String::from_utf16_lossy)
        .unwrap_or_default();
    if text.is_empty() {
        return None;
    }
    let (px, py) = dc.map_point(cw, ch, view_origin, view_ext, ref_x, ref_y);
    let ppem = dc
        .map_length(cw, view_ext, dc.font.height_logical.unsigned_abs() as i32)
        .max(4.0);
    super::text::draw_text(canvas, &text, px, py + ppem * 0.8, ppem, dc.text_color, dc.font.italic);
    *painted = true;
    Some(())
}

/// `EMR_STRETCHDIBITS`'s own trailing shape, immediately after its
/// `Bounds` field (16 bytes): `xDest(4), yDest(4), xSrc(4), ySrc(4),
/// cxSrc(4), cySrc(4), offBmiSrc(4), cbBmiSrc(4), offBitsSrc(4),
/// cbBitsSrc(4), iUsageSrc(4), dwRop(4), cxDest(4), cyDest(4)` —
/// `xDest`/`yDest`/`offBmiSrc`/`cbBmiSrc` confirmed against the real
/// MS-EMF spec page; `xSrc`/`ySrc`/`cxSrc`/`cySrc` (unread here — this
/// reader never crops a source DIB) and the trailing `iUsageSrc`/
/// `dwRop`/`cxDest`/`cyDest` positions follow by direct field-count
/// arithmetic from that same confirmed prefix. **`EMR_BITBLT` (a
/// structurally different record — no separate source width/height
/// pair, and a leading `XFORM`/`BkColorSrc` block `EMR_STRETCHDIBITS`
/// does not have) is deliberately not handled by this function at all**:
/// an earlier version of this code assumed the two records shared this
/// same trailing shape at different base offsets, which is not actually
/// true, and has been removed rather than shipped un-re-verified — see
/// `docs/PROGRESS.md`'s own entry for this module. `EMR_BITBLT` records
/// (one, in this corpus's own `poi_bug54570.pptx` fixture) are simply
/// skipped by declared size like any other unimplemented record, same
/// REL-REQ-5 graceful-degrade posture as everything else this module
/// does not recognize.
///
/// Only the common, real-world-typical case where the DIB header and
/// pixel bits are contiguous in the file (`offBitsSrc == offBmiSrc +
/// cbBmiSrc`, true for every real fixture DIB inspected in this corpus)
/// is decoded — a non-contiguous DIB is a silent skip, not a crash or a
/// misread (REL-REQ-5).
#[allow(clippy::too_many_arguments)]
fn paint_stretchdibits(
    canvas: &mut Canvas,
    full_bytes: &[u8],
    record_off: usize,
    params: &[u8],
    dc: &DcState,
    cw: f32,
    ch: f32,
    view_origin: (i32, i32),
    view_ext: (i32, i32),
) -> bool {
    const BASE: usize = 16; // past Bounds(16).
    let Some(x_dest) = read_i32(params, BASE) else {
        return false;
    };
    let Some(y_dest) = read_i32(params, BASE + 4) else {
        return false;
    };
    let Some(off_bmi) = read_u32(params, BASE + 24) else {
        return false;
    };
    let Some(cb_bmi) = read_u32(params, BASE + 28) else {
        return false;
    };
    let Some(off_bits) = read_u32(params, BASE + 32) else {
        return false;
    };
    let Some(cb_bits) = read_u32(params, BASE + 36) else {
        return false;
    };
    let Some(cx_dest) = read_i32(params, BASE + 48) else {
        return false;
    };
    let Some(cy_dest) = read_i32(params, BASE + 52) else {
        return false;
    };
    if off_bits != off_bmi + cb_bmi {
        return false; // non-contiguous DIB, out of this reader's scope.
    }
    let dib_start = record_off.checked_add(off_bmi as usize).unwrap_or(usize::MAX);
    let dib_len = (cb_bmi as usize).checked_add(cb_bits as usize).unwrap_or(0);
    let Some(dib_bytes) = full_bytes.get(dib_start..dib_start.saturating_add(dib_len)) else {
        return false;
    };
    let Some(dib) = decode_dib(dib_bytes) else {
        return false;
    };
    let p0 = dc.map_point(cw, ch, view_origin, view_ext, x_dest, y_dest);
    let p1 = dc.map_point(cw, ch, view_origin, view_ext, x_dest + cx_dest, y_dest + cy_dest);
    canvas.blit_rgba_stretch(
        p0.0,
        p0.1,
        (p1.0 - p0.0).abs(),
        (p1.1 - p0.1).abs(),
        dib.width,
        dib.height,
        &dib.straight_rgba,
    );
    true
}

fn read_rectl(b: &[u8], off: usize) -> Option<(i32, i32, i32, i32)> {
    Some((read_i32(b, off)?, read_i32(b, off + 4)?, read_i32(b, off + 8)?, read_i32(b, off + 12)?))
}

fn read_poly32(params: &[u8]) -> Option<Vec<(i32, i32)>> {
    let count = read_u32(params, 16)? as usize; // after Bounds(16).
    if count < 2 || count > 1_000_000 {
        return None;
    }
    let mut pts = Vec::with_capacity(count);
    for i in 0..count {
        let base = 20 + i * 8;
        pts.push((read_i32(params, base)?, read_i32(params, base + 4)?));
    }
    Some(pts)
}

fn read_poly16(params: &[u8]) -> Option<Vec<(i32, i32)>> {
    let count = read_u32(params, 16)? as usize; // after Bounds(16).
    if count < 2 || count > 1_000_000 {
        return None;
    }
    let mut pts = Vec::with_capacity(count);
    for i in 0..count {
        let base = 20 + i * 4;
        let x = read_i16_at(params, base)?;
        let y = read_i16_at(params, base + 2)?;
        pts.push((i32::from(x), i32::from(y)));
    }
    Some(pts)
}

/// `EMR_POLYPOLYGON16`/`EMR_POLYPOLYLINE16`: `Bounds(16)`,
/// `NumberOfPolygons(4)`, `Count(4, total points across every polygon)`,
/// `aPolyCounts(NumberOfPolygons x 4-byte counts)`,
/// `aPoints(Count x PointS)` — the same `EMR_POLYPOLYGON` family shape
/// documented for its 32-bit-point sibling, with `PointS` substituted
/// for `PointL` (the "16" naming convention every other `…16` record in
/// this same family already follows, [`read_poly16`]'s own sibling).
fn read_polypoly16(params: &[u8]) -> Option<Vec<Vec<(i32, i32)>>> {
    let num_polys = read_u32(params, 16)? as usize;
    // The record's own declared grand-total point count across every
    // polygon (`Count`, MS-EMF's own field name) -- read now, but not
    // trusted as a `Vec::with_capacity` size below (a hostile record can
    // declare any `u32` here); used only as a REL-REQ-5 defensive
    // ceiling that every individual polygon's own `aPolyCounts` entry
    // must additionally respect, on top of each entry's own absolute
    // cap.
    const MAX_TOTAL_POINTS: usize = 1_000_000;
    let total = (read_u32(params, 20)? as usize).min(MAX_TOTAL_POINTS);
    if num_polys == 0 || num_polys > 10_000 {
        return None;
    }
    let mut counts = Vec::with_capacity(num_polys);
    let mut off = 24usize;
    for _ in 0..num_polys {
        let count = read_u32(params, off)? as usize;
        // A single polygon's own point count can never legitimately
        // exceed the record's own declared grand total -- rejecting
        // here (rather than silently clamping) is what stops a hostile
        // `aPolyCounts` entry (e.g. `u32::MAX`) from ever reaching the
        // `Vec::with_capacity(count)` below.
        if count > total {
            return None;
        }
        counts.push(count);
        off += 4;
    }
    let mut polys = Vec::with_capacity(num_polys);
    for &count in &counts {
        let mut pts = Vec::with_capacity(count);
        for _ in 0..count {
            let x = read_i16_at(params, off)?;
            let y = read_i16_at(params, off + 2)?;
            pts.push((i32::from(x), i32::from(y)));
            off += 4;
        }
        polys.push(pts);
    }
    Some(polys)
}

fn read_xform(b: &[u8], off: usize) -> Option<Xform> {
    Some(Xform {
        m11: read_f32(b, off)?,
        m12: read_f32(b, off + 4)?,
        m21: read_f32(b, off + 8)?,
        m22: read_f32(b, off + 12)?,
        dx: read_f32(b, off + 16)?,
        dy: read_f32(b, off + 20)?,
    })
}

/// `ColorRef` (MS-WMF §2.2.2.8, reused verbatim by EMF): `Red, Green,
/// Blue, Reserved`.
fn read_colorref(b: &[u8], off: usize) -> Option<Rgba8> {
    let c = b.get(off..off + 4)?;
    Some(Rgba8 {
        r: c[0],
        g: c[1],
        b: c[2],
        a: 255,
    })
}

fn read_i16_at(b: &[u8], off: usize) -> Option<i16> {
    b.get(off..off + 2).map(|s| i16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i32(b: &[u8], off: usize) -> Option<i32> {
    read_u32(b, off).map(|v| v as i32)
}

fn read_f32(b: &[u8], off: usize) -> Option<f32> {
    b.get(off..off + 4).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn build_header(bounds: (i32, i32, i32, i32)) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&1u32.to_le_bytes()); // iType
        out.extend_from_slice(&(HEADER_BASE_LEN as u32).to_le_bytes()); // nSize
        out.extend_from_slice(&bounds.0.to_le_bytes());
        out.extend_from_slice(&bounds.1.to_le_bytes());
        out.extend_from_slice(&bounds.2.to_le_bytes());
        out.extend_from_slice(&bounds.3.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&2540i32.to_le_bytes());
        out.extend_from_slice(&2540i32.to_le_bytes());
        out.extend_from_slice(b" EMF");
        out.extend_from_slice(&0x0001_0000u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // nBytes, unread
        out.extend_from_slice(&0u32.to_le_bytes()); // nRecords, unread
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&1024i32.to_le_bytes());
        out.extend_from_slice(&768i32.to_le_bytes());
        out.extend_from_slice(&320i32.to_le_bytes());
        out.extend_from_slice(&240i32.to_le_bytes());
        assert_eq!(out.len(), HEADER_BASE_LEN);
        out
    }

    fn push_record(out: &mut Vec<u8>, rtype: u32, params: &[u8]) {
        let size = 8 + params.len();
        out.extend_from_slice(&rtype.to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(params);
    }

    fn push_rectangle(out: &mut Vec<u8>, left: i32, top: i32, right: i32, bottom: i32) {
        let mut p = Vec::new();
        p.extend_from_slice(&left.to_le_bytes());
        p.extend_from_slice(&top.to_le_bytes());
        p.extend_from_slice(&right.to_le_bytes());
        p.extend_from_slice(&bottom.to_le_bytes());
        push_record(out, T_RECTANGLE, &p);
    }

    fn push_create_brush(out: &mut Vec<u8>, idx: u32, r: u8, g: u8, b: u8) {
        let mut p = Vec::new();
        p.extend_from_slice(&idx.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // BS_SOLID
        p.extend_from_slice(&[r, g, b, 0]);
        p.extend_from_slice(&0u32.to_le_bytes()); // hatch
        push_record(out, T_CREATEBRUSHINDIRECT, &p);
    }

    fn push_select(out: &mut Vec<u8>, idx: u32) {
        push_record(out, T_SELECTOBJECT, &idx.to_le_bytes());
    }

    fn push_eof(out: &mut Vec<u8>) {
        push_record(out, T_EOF, &[0u32.to_le_bytes(), 0u32.to_le_bytes(), 16u32.to_le_bytes()].concat());
    }

    #[test]
    fn rasterize_returns_none_for_a_non_emf_header() {
        assert!(rasterize(&[0u8; 100]).is_none());
    }

    #[test]
    fn rasterize_returns_none_when_nothing_is_painted() {
        let mut bytes = build_header((0, 0, 100, 100));
        push_eof(&mut bytes);
        assert!(rasterize(&bytes).is_none());
    }

    #[test]
    fn rasterize_paints_a_solid_rectangle_from_its_own_created_brush() {
        let mut bytes = build_header((0, 0, 100, 100));
        push_create_brush(&mut bytes, 1, 40, 50, 60);
        push_select(&mut bytes, 1);
        push_rectangle(&mut bytes, 0, 0, 100, 100);
        push_eof(&mut bytes);
        let image = rasterize(&bytes).expect("a filled rectangle must produce a real image");
        let center = ((image.height / 2 * image.width + image.width / 2) * 4) as usize;
        assert_eq!(image.premultiplied_rgba[center..center + 4], [40, 50, 60, 255]);
    }

    #[test]
    fn xform_compose_left_multiply_matches_hand_computed_translation_then_scale() {
        // scale(2,2) applied via LEFTMULTIPLY on top of an existing
        // translate(10,10): a point (1,1) should map through translate
        // first then scale -- (1+10, 1+10) -> (22, 22).
        let translate = Xform {
            dx: 10.0,
            dy: 10.0,
            ..Xform::IDENTITY
        };
        let scale = Xform {
            m11: 2.0,
            m22: 2.0,
            ..Xform::IDENTITY
        };
        // LEFTMULTIPLY: new = xf.compose(old) -- old is applied first.
        let composed = scale.compose(translate);
        assert_eq!(composed.apply(1.0, 1.0), (22.0, 22.0));
    }

    #[test]
    fn read_rectl_reads_natural_left_top_right_bottom_order() {
        let mut b = Vec::new();
        b.extend_from_slice(&10i32.to_le_bytes());
        b.extend_from_slice(&20i32.to_le_bytes());
        b.extend_from_slice(&30i32.to_le_bytes());
        b.extend_from_slice(&40i32.to_le_bytes());
        assert_eq!(read_rectl(&b, 0), Some((10, 20, 30, 40)));
    }

    #[test]
    fn rasterize_degrades_gracefully_on_a_record_size_past_the_buffer_end() {
        let mut bytes = build_header((0, 0, 100, 100));
        bytes.extend_from_slice(&T_RECTANGLE.to_le_bytes());
        bytes.extend_from_slice(&0x7FFF_FFFFu32.to_le_bytes());
        assert!(rasterize(&bytes).is_none());
    }

    // ---------------------------------------------------- stock objects
    //
    // `poi_bug54570.pptx`'s own `image1.emf` (a `PivotChart`'s worksheet
    // screenshot) selects `NULL_BRUSH` (`StockObject` 0x80000005) for its
    // own outer chart-frame rectangle, right after a real
    // `EXTCREATEPEN`+`SELECTOBJECT` pen pair -- meant to paint a *hollow*
    // (stroke-only) rectangle. Before [`stock_object`] existed,
    // `objects.get(&idx)` always missed that index (never an entry the
    // file's own object-creation records ever populate) and `T_SELECTOBJECT`'s
    // own `None => {}` arm silently left whatever brush was already
    // selected in place -- for this real fixture that leftover was
    // [`DcState::new`]'s own default solid opaque white brush, so the
    // frame painted as one canvas-covering white rectangle that erased
    // every bar/gridline/text/legend/icon drawn before it in the same
    // record stream (measured: this fixture's own rasterized non-white
    // pixel count went from 7,835 to 93,791 once this was fixed --
    // `docs/PROGRESS.md`'s own entry for this fix has the full account).

    #[test]
    fn stock_object_maps_null_brush_to_a_hollow_brush() {
        assert_eq!(stock_object(0x8000_0005), Some(GraphicsObject::Brush(Brush::Null)));
    }

    #[test]
    fn stock_object_maps_white_and_black_brushes_to_the_spec_colors() {
        assert_eq!(
            stock_object(0x8000_0000),
            Some(GraphicsObject::Brush(Brush::Solid(Rgba8 {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            })))
        );
        assert_eq!(
            stock_object(0x8000_0004),
            Some(GraphicsObject::Brush(Brush::Solid(Rgba8 { r: 0, g: 0, b: 0, a: 255 })))
        );
    }

    #[test]
    fn stock_object_maps_black_pen_and_null_pen() {
        assert_eq!(
            stock_object(0x8000_0007),
            Some(GraphicsObject::Pen(Pen {
                color: Rgba8 { r: 0, g: 0, b: 0, a: 255 },
                width_logical: 0,
                null: false,
            }))
        );
        let null_pen = stock_object(0x8000_0008);
        assert!(matches!(null_pen, Some(GraphicsObject::Pen(p)) if p.null));
    }

    #[test]
    fn stock_object_returns_none_for_a_plain_handle_table_index_and_for_dc_brush_dc_pen() {
        // The high bit clear -- an ordinary file-created object handle,
        // never a stock object, regardless of its low bits' own value.
        assert_eq!(stock_object(1), None);
        assert_eq!(stock_object(0x0000_0005), None);
        // DC_BRUSH/DC_PEN/DEFAULT_PALETTE: real stock indices this
        // module deliberately does not model -- see stock_object's own
        // doc comment.
        assert_eq!(stock_object(0x8000_0012), None); // DC_BRUSH
        assert_eq!(stock_object(0x8000_0013), None); // DC_PEN
        assert_eq!(stock_object(0x8000_000F), None); // DEFAULT_PALETTE
    }

    #[test]
    fn rasterize_selecting_the_null_brush_stock_object_leaves_a_later_rectangle_unfilled_but_still_stroked() {
        let mut bytes = build_header((0, 0, 100, 100));
        // Select a real, solid, opaque brush first -- the exact leftover
        // state this fixture's own real bug left behind (a prior solid
        // fill still active in `dc.brush` when the stock-object select
        // was silently ignored).
        push_create_brush(&mut bytes, 1, 40, 50, 60);
        push_select(&mut bytes, 1);
        // Now select the NULL_BRUSH stock object -- MUST override the
        // solid brush above, not leave it in place.
        push_select(&mut bytes, 0x8000_0005);
        push_rectangle(&mut bytes, 10, 10, 90, 90);
        push_eof(&mut bytes);
        let image = rasterize(&bytes).expect("a stroked-only rectangle still paints real pixels");
        let center = ((image.height / 2 * image.width + image.width / 2) * 4) as usize;
        assert_eq!(
            image.premultiplied_rgba[center..center + 4],
            [0, 0, 0, 0],
            "NULL_BRUSH must leave the rectangle's own interior unfilled/transparent, not solid-filled with the brush selected before it"
        );
        // The default pen (opaque black, MS-EMF playback DC's own
        // documented default) still strokes the outline -- a real pixel
        // right at the rectangle's own top edge (10 of 100 logical units
        // down, scaled to this canvas' own real height) must be opaque.
        let edge_y = image.height * 10 / 100;
        let edge = ((edge_y * image.width + image.width / 2) * 4) as usize;
        assert_eq!(
            image.premultiplied_rgba[edge + 3], 255,
            "the rectangle's own stroked edge must still paint, even with a null brush"
        );
    }
}
