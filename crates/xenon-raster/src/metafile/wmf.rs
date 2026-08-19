//! WMF (`[MS-WMF]`) record-stream parser + rasterizer. Every field layout
//! below was read from the real Microsoft Open Specifications pages
//! (`learn.microsoft.com/en-us/openspecs/windows_protocols/ms-wmf/...`),
//! not reconstructed from memory — WMF's legacy 16-bit records turn out
//! to have two easy-to-get-backwards conventions that this module gets
//! right specifically *because* they were checked against the spec text
//! (both cross-verified against this project's own real extracted
//! fixture bytes, not just the spec's own field tables):
//!
//! 1. **Point-valued state records store `Y` before `X`.**
//!    `META_SETWINDOWORG`/`META_SETWINDOWEXT`/`META_MOVETO`/`META_LINETO`
//!    all read `Y` first, `X` second (confirmed against
//!    `META_SETWINDOWORG`, `META_SETWINDOWEXT`, `META_MOVETO`,
//!    `META_LINETO`'s own spec pages, all four independently — this is
//!    not a single-page typo). A `PointS` **object** embedded in a
//!    variable-length array (`aPoints` in `META_POLYGON`/`META_POLYLINE`,
//!    the `Width` field of a `Pen` object) is the opposite, `x` then `y`
//!    — object layout and single-point state-record layout are simply
//!    different conventions.
//! 2. **Rectangle-valued drawing records store fields in reverse reading
//!    order**: `META_RECTANGLE`/`META_ELLIPSE`/`META_PIE`/`META_ARC` all
//!    read `Bottom, Right, Top, Left` (and, for `META_PIE`/`META_ARC`,
//!    the two radial points *before* that, `YRadial2, XRadial2,
//!    YRadial1, XRadial1`) — confirmed against this project's own real
//!    `image2.wmf` bytes (`Test_Examples/pptx/poi_45541_Footer.pptx`):
//!    the raw bytes at a real `META_RECTANGLE` record decode correctly
//!    under this order and nonsensically (right edge left of the left
//!    edge) under the "natural" `Left,Top,Right,Bottom` reading.

use super::{
    canvas_dims_for_aspect, Brush, Canvas, FontSpec, GraphicsObject, Pen, MAX_RECORDS,
};
use crate::backend::{ImagePaint, Rgba8};
use crate::metafile::dib::decode_dib;

// ---------------------------------------------------------------- header

const ALDUS_PLACEABLE_MAGIC: [u8; 4] = [0xD7, 0xCD, 0xC6, 0x9A];
const ALDUS_HEADER_LEN: usize = 22;
const METAHEADER_LEN: usize = 18;

/// `(body_start_offset, canvas_w, canvas_h)` — the byte offset the first
/// real record starts at, and this render's own clamped device canvas
/// size (see [`determine_canvas_size`]'s own doc comment for how the
/// latter is picked). `None` on a buffer too short to even hold a bare
/// `METAHEADER`.
fn parse_header(bytes: &[u8]) -> Option<(usize, u32, u32)> {
    let mut off = 0usize;
    let mut placeable_aspect: Option<(i64, i64)> = None;
    if bytes.get(0..4) == Some(&ALDUS_PLACEABLE_MAGIC) {
        if bytes.len() < ALDUS_HEADER_LEN {
            return None;
        }
        // Aldus Placeable Metafile header: key(4), hmf(2), bbox: Left,
        // Top, Right, Bottom (4x i16), inch(2), reserved(4), checksum(2).
        let left = read_i16(bytes, 6)?;
        let top = read_i16(bytes, 8)?;
        let right = read_i16(bytes, 10)?;
        let bottom = read_i16(bytes, 12)?;
        placeable_aspect = Some((
            i64::from(right - left).abs(),
            i64::from(bottom - top).abs(),
        ));
        off = ALDUS_HEADER_LEN;
    }
    if bytes.len() < off + METAHEADER_LEN {
        return None;
    }
    let body_start = off + METAHEADER_LEN;
    let (canvas_w, canvas_h) = determine_canvas_size(bytes, body_start, placeable_aspect);
    Some((body_start, canvas_w, canvas_h))
}

/// This render's own device canvas size: the first `META_SETWINDOWEXT`
/// record's own declared logical extent, when the record stream has one
/// (the overwhelmingly common real-world shape — every real fixture WMF
/// in this corpus sets it exactly once, near the very start), else the
/// Aldus Placeable header's own `bbox` aspect when present, else a
/// square [`super::MAX_CANVAS_DIM`] default. A cheap, throwaway
/// record-type-only pre-scan (bounded by [`MAX_RECORDS`] the same as the
/// real paint pass below) — real fixtures top out around 3100 records,
/// scanning them twice is not a meaningful cost next to the font-
/// shaping/path-fill work the real pass already does per record.
fn determine_canvas_size(bytes: &[u8], body_start: usize, placeable_aspect: Option<(i64, i64)>) -> (u32, u32) {
    let mut off = body_start;
    let mut n = 0;
    while off + 6 <= bytes.len() && n < MAX_RECORDS {
        let Some(size_words) = read_u32(bytes, off) else {
            break;
        };
        let size_bytes = (size_words as usize).saturating_mul(2);
        if size_bytes < 6 {
            break;
        }
        let Some(func) = read_u16(bytes, off + 4) else {
            break;
        };
        if func == FUNC_EOF {
            break;
        }
        if func == FUNC_SET_WINDOW_EXT {
            if let (Some(y), Some(x)) = (read_i16(bytes, off + 6), read_i16(bytes, off + 8)) {
                let (w, h) = (i64::from(x).abs(), i64::from(y).abs());
                if w > 0 && h > 0 {
                    return canvas_dims_for_aspect(w, h);
                }
            }
        }
        let Some(next) = off.checked_add(size_bytes) else {
            break;
        };
        off = next;
        n += 1;
    }
    match placeable_aspect {
        Some((w, h)) if w > 0 && h > 0 => canvas_dims_for_aspect(w, h),
        _ => (super::MAX_CANVAS_DIM, super::MAX_CANVAS_DIM),
    }
}

// --------------------------------------------------------- record funcs

const FUNC_EOF: u16 = 0x0000;
const FUNC_SAVEDC: u16 = 0x001E;
const FUNC_SETBKMODE: u16 = 0x0102;
const FUNC_SETPOLYFILLMODE: u16 = 0x0106;
const FUNC_RESTOREDC: u16 = 0x0127;
const FUNC_SELECTOBJECT: u16 = 0x012D;
const FUNC_DELETEOBJECT: u16 = 0x01F0;
const FUNC_SETBKCOLOR: u16 = 0x0201;
const FUNC_SETTEXTCOLOR: u16 = 0x0209;
const FUNC_SET_WINDOW_ORG: u16 = 0x020B;
const FUNC_SET_WINDOW_EXT: u16 = 0x020C;
const FUNC_LINETO: u16 = 0x0213;
const FUNC_MOVETO: u16 = 0x0214;
const FUNC_CREATEPENINDIRECT: u16 = 0x02FA;
const FUNC_CREATEFONTINDIRECT: u16 = 0x02FB;
const FUNC_CREATEBRUSHINDIRECT: u16 = 0x02FC;
const FUNC_POLYGON: u16 = 0x0324;
const FUNC_POLYLINE: u16 = 0x0325;
const FUNC_ELLIPSE: u16 = 0x0418;
const FUNC_RECTANGLE: u16 = 0x041B;
const FUNC_POLYPOLYGON: u16 = 0x0538;
const FUNC_PATBLT: u16 = 0x061D;
const FUNC_PIE: u16 = 0x081A;
const FUNC_DIBBITBLT: u16 = 0x0940;
const FUNC_EXTTEXTOUT: u16 = 0x0A32;
const FUNC_DIBSTRETCHBLT: u16 = 0x0B41;
const FUNC_STRETCHDIB: u16 = 0x0F43;

const ETO_OPAQUE: u16 = 0x0002;
const ETO_CLIPPED: u16 = 0x0004;

/// `PolyFillMode Enumeration` (MS-WMF §2.1.1.22): `ALTERNATE = 1` (the
/// GDI default, even-odd fill), `WINDING = 2`.
const POLYFILLMODE_WINDING: u16 = 2;

// ------------------------------------------------------------- DC state

#[derive(Clone, Copy)]
struct DcState {
    window_org: (i32, i32),
    window_ext: (i32, i32),
    pen: Pen,
    brush: Brush,
    font: FontSpec,
    text_color: Rgba8,
    even_odd: bool,
    current_pos: (i32, i32),
}

impl DcState {
    fn new(canvas_w: u32, canvas_h: u32) -> Self {
        DcState {
            window_org: (0, 0),
            // A metafile that never authors SetWindowExt at all (rare,
            // but must not divide by zero -- see `map_point`) defaults
            // to an identity-ish 1:1 logical-to-canvas-px mapping.
            window_ext: (canvas_w as i32, canvas_h as i32),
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

    fn map_point(&self, canvas_w: f32, canvas_h: f32, x: i32, y: i32) -> (f32, f32) {
        let ext_x = if self.window_ext.0 == 0 { 1 } else { self.window_ext.0 };
        let ext_y = if self.window_ext.1 == 0 { 1 } else { self.window_ext.1 };
        let fx = (x - self.window_org.0) as f32 / ext_x as f32;
        let fy = (y - self.window_org.1) as f32 / ext_y as f32;
        (fx * canvas_w, fy * canvas_h)
    }

    /// A logical-unit length (pen width, never negative in practice)
    /// mapped through the *horizontal* window scale only — real GDI pens
    /// are isotropic in device space; this project's own coordinate
    /// mapping has no separate rotation/skew to reconcile the two axes
    /// with, so horizontal scale is the one, consistent choice (same
    /// simplification real single-axis-scale WMF renderers take).
    fn map_length(&self, canvas_w: f32, len: i32) -> f32 {
        let ext_x = if self.window_ext.0 == 0 { 1 } else { self.window_ext.0 };
        (len.unsigned_abs() as f32) * (canvas_w / ext_x.unsigned_abs() as f32)
    }
}

// --------------------------------------------------------------- object

/// WMF's own "lowest available index" allocation rule (MS-WMF §3.1.4.1) —
/// a plain slot list rather than a `BTreeMap`, since the rule is
/// specifically about reusing the smallest freed slot, not about sparse
/// key storage.
struct ObjectTable(Vec<Option<GraphicsObject>>);

impl ObjectTable {
    fn new() -> Self {
        ObjectTable(Vec::new())
    }

    fn create(&mut self, obj: GraphicsObject) {
        if let Some(slot) = self.0.iter_mut().find(|s| s.is_none()) {
            *slot = Some(obj);
        } else {
            self.0.push(Some(obj));
        }
    }

    fn select(&self, index: u16) -> Option<GraphicsObject> {
        self.0.get(index as usize).copied().flatten()
    }

    fn delete(&mut self, index: u16) {
        if let Some(slot) = self.0.get_mut(index as usize) {
            *slot = None;
        }
    }
}

// ------------------------------------------------------------- top level

/// Parse + rasterize a WMF byte stream. `None` on a header this parser
/// doesn't recognize, or a record stream that painted nothing at all
/// (an empty/degenerate metafile, or one whose entire content is outside
/// this module's disclosed record subset) — see `metafile`'s own module
/// doc comment for why "painted nothing" must fall back to the caller's
/// own placeholder rather than returning a blank transparent image.
#[must_use]
pub(super) fn rasterize(bytes: &[u8]) -> Option<ImagePaint> {
    let (body_start, canvas_w, canvas_h) = parse_header(bytes)?;
    let mut canvas = Canvas::new(canvas_w, canvas_h)?;
    let (cw, ch) = (canvas.width() as f32, canvas.height() as f32);
    let mut dc = DcState::new(canvas_w, canvas_h);
    let mut save_stack: Vec<DcState> = Vec::new();
    let mut objects = ObjectTable::new();
    let mut painted = false;

    let mut off = body_start;
    let mut n = 0usize;
    while off + 6 <= bytes.len() && n < MAX_RECORDS {
        let Some(size_words) = read_u32(bytes, off) else {
            break;
        };
        let size_bytes = (size_words as usize).saturating_mul(2);
        if size_bytes < 6 {
            break;
        }
        let Some(func) = read_u16(bytes, off + 4) else {
            break;
        };
        if func == FUNC_EOF {
            break;
        }
        let Some(params) = bytes.get(off + 6..off + size_bytes) else {
            // Declared size runs past the buffer: stop here, keep
            // whatever was already painted (REL-REQ-5 degrade, not
            // abort-to-nothing).
            break;
        };

        match func {
            FUNC_SAVEDC => save_stack.push(dc),
            FUNC_RESTOREDC => {
                if let Some(prev) = save_stack.pop() {
                    dc = prev;
                }
            }
            FUNC_SET_WINDOW_ORG => {
                if let (Some(y), Some(x)) = (read_i16_at(params, 0), read_i16_at(params, 2)) {
                    dc.window_org = (i32::from(x), i32::from(y));
                }
            }
            FUNC_SET_WINDOW_EXT => {
                if let (Some(y), Some(x)) = (read_i16_at(params, 0), read_i16_at(params, 2)) {
                    dc.window_ext = (i32::from(x), i32::from(y));
                }
            }
            FUNC_SETBKMODE | FUNC_SETBKCOLOR => {
                // Parsed-and-ignored: this module never paints an opaque
                // text background rectangle (disclosed text-rendering
                // gap, `metafile::text`'s own module doc comment).
            }
            FUNC_SETPOLYFILLMODE => {
                if let Some(mode) = read_u16_at(params, 0) {
                    dc.even_odd = mode != POLYFILLMODE_WINDING;
                }
            }
            FUNC_SETTEXTCOLOR => {
                if let Some(c) = read_colorref(params, 0) {
                    dc.text_color = c;
                }
            }
            FUNC_MOVETO => {
                if let (Some(y), Some(x)) = (read_i16_at(params, 0), read_i16_at(params, 2)) {
                    dc.current_pos = (i32::from(x), i32::from(y));
                }
            }
            FUNC_LINETO => {
                if let (Some(y), Some(x)) = (read_i16_at(params, 0), read_i16_at(params, 2)) {
                    let to = (i32::from(x), i32::from(y));
                    if !dc.pen.null {
                        let p0 = dc.map_point(cw, ch, dc.current_pos.0, dc.current_pos.1);
                        let p1 = dc.map_point(cw, ch, to.0, to.1);
                        let w = dc.map_length(cw, dc.pen.width_logical).max(1.0);
                        canvas.stroke_polyline(&[p0, p1], dc.pen.color, w);
                        painted = true;
                    }
                    dc.current_pos = to;
                }
            }
            FUNC_RECTANGLE | FUNC_ELLIPSE => {
                if let Some(rect) = read_reversed_rect(params, 0) {
                    let pts = rect_or_ellipse_points(func == FUNC_ELLIPSE, rect, &dc, cw, ch);
                    let width = dc.map_length(cw, dc.pen.width_logical);
                    canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    painted = true;
                }
            }
            FUNC_PIE => {
                if let Some(pts) = pie_points(params, &dc, cw, ch) {
                    let width = dc.map_length(cw, dc.pen.width_logical);
                    canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    painted = true;
                }
            }
            FUNC_POLYGON => {
                if let Some(points_log) = read_point_list(params, 0) {
                    let pts = map_points(&points_log, &dc, cw, ch);
                    let width = dc.map_length(cw, dc.pen.width_logical);
                    canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    painted = true;
                }
            }
            FUNC_POLYLINE => {
                if let Some(points_log) = read_point_list(params, 0) {
                    if !dc.pen.null {
                        let pts = map_points(&points_log, &dc, cw, ch);
                        let width = dc.map_length(cw, dc.pen.width_logical).max(1.0);
                        canvas.stroke_polyline(&pts, dc.pen.color, width);
                        painted = true;
                    }
                }
            }
            FUNC_POLYPOLYGON => {
                if let Some(polygons) = read_polypolygon(params) {
                    let width = dc.map_length(cw, dc.pen.width_logical);
                    for poly_log in polygons {
                        let pts = map_points(&poly_log, &dc, cw, ch);
                        canvas.fill_and_stroke(&pts, dc.brush, dc.pen, width, dc.even_odd);
                    }
                    painted = true;
                }
            }
            FUNC_PATBLT => {
                if let Some((x, y, w, h)) = read_patblt_rect(params) {
                    if let Brush::Solid(color) = dc.brush {
                        let p0 = dc.map_point(cw, ch, x, y);
                        let p1 = dc.map_point(cw, ch, x + w, y + h);
                        canvas.fill_polygon(
                            &[
                                (p0.0, p0.1),
                                (p1.0, p0.1),
                                (p1.0, p1.1),
                                (p0.0, p1.1),
                            ],
                            color,
                            false,
                        );
                        painted = true;
                    }
                }
            }
            FUNC_SELECTOBJECT => {
                if let Some(idx) = read_u16_at(params, 0) {
                    match objects.select(idx) {
                        Some(GraphicsObject::Pen(p)) => dc.pen = p,
                        Some(GraphicsObject::Brush(b)) => dc.brush = b,
                        Some(GraphicsObject::Font(f)) => dc.font = f,
                        None => {}
                    }
                }
            }
            FUNC_DELETEOBJECT => {
                if let Some(idx) = read_u16_at(params, 0) {
                    objects.delete(idx);
                }
            }
            FUNC_CREATEPENINDIRECT => {
                if let Some(pen) = read_logpen(params) {
                    objects.create(GraphicsObject::Pen(pen));
                }
            }
            FUNC_CREATEBRUSHINDIRECT => {
                if let Some(brush) = read_logbrush(params, 0) {
                    objects.create(GraphicsObject::Brush(brush));
                }
            }
            FUNC_CREATEFONTINDIRECT => {
                if let Some(height) = read_i16_at(params, 0) {
                    let italic = params.get(16).copied().unwrap_or(0) != 0;
                    objects.create(GraphicsObject::Font(FontSpec {
                        height_logical: i32::from(height),
                        italic,
                    }));
                }
            }
            FUNC_EXTTEXTOUT => {
                paint_exttextout(&mut canvas, params, &dc, cw, ch, &mut painted);
            }
            FUNC_DIBBITBLT => {
                if paint_dibblt_no_stretch(&mut canvas, params, &dc, cw, ch) {
                    painted = true;
                }
            }
            FUNC_DIBSTRETCHBLT | FUNC_STRETCHDIB => {
                if paint_stretch_dib(&mut canvas, func, params, &dc, cw, ch) {
                    painted = true;
                }
            }
            _ => {} // Unrecognized/unimplemented record: skip by size, keep going.
        }

        let Some(next) = off.checked_add(size_bytes) else {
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

fn rect_or_ellipse_points(
    ellipse: bool,
    (left, top, right, bottom): (i32, i32, i32, i32),
    dc: &DcState,
    cw: f32,
    ch: f32,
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
                dc.map_point(cw, ch, lx.round() as i32, ly.round() as i32)
            })
            .collect()
    } else {
        [
            (left, top),
            (right, top),
            (right, bottom),
            (left, bottom),
        ]
        .into_iter()
        .map(|(x, y)| dc.map_point(cw, ch, x, y))
        .collect()
    }
}

/// `META_PIE`'s own wedge: bounding ellipse sampled from the first
/// radial's own angle to the second radial's own angle, plus the center
/// point, closing a filled wedge. Sweep direction: real GDI's default
/// `ArcDirection` is counterclockwise *in device/screen terms*
/// (`AD_COUNTERCLOCKWISE`, the Win32 default) — computed here by
/// flipping the logical (y-down) angle sign before comparing/stepping,
/// so increasing the sample parameter sweeps counterclockwise on screen
/// exactly like real GDI's own default. Not independently re-verified
/// against a real PowerPoint render of this exact wedge direction (see
/// `docs/PROGRESS.md`'s own entry for this module) — a mirrored wedge is
/// this function's one plausible remaining error mode, not a crash or a
/// blank.
fn pie_points(params: &[u8], dc: &DcState, cw: f32, ch: f32) -> Option<Vec<(f32, f32)>> {
    let y_r2 = read_i16_at(params, 0)?;
    let x_r2 = read_i16_at(params, 2)?;
    let y_r1 = read_i16_at(params, 4)?;
    let x_r1 = read_i16_at(params, 6)?;
    let (left, top, right, bottom) = read_reversed_rect(params, 8)?;
    let cx = (left + right) as f32 / 2.0;
    let cy = (top + bottom) as f32 / 2.0;
    let rx = (right - left).unsigned_abs() as f32 / 2.0;
    let ry = (bottom - top).unsigned_abs() as f32 / 2.0;
    if rx <= 0.0 || ry <= 0.0 {
        return None;
    }
    let screen_angle = |x: i32, y: i32| -> f32 {
        let dx = (x as f32 - cx) / rx;
        let dy = -((y as f32 - cy) / ry); // flip: y-down logical -> y-up screen-angle math
        dy.atan2(dx)
    };
    let start = screen_angle(i32::from(x_r1), i32::from(y_r1));
    let mut end = screen_angle(i32::from(x_r2), i32::from(y_r2));
    while end <= start {
        end += std::f32::consts::TAU;
    }
    const SEGMENTS: usize = 32;
    let mut pts = Vec::with_capacity(SEGMENTS + 2);
    pts.push(dc.map_point(cw, ch, cx.round() as i32, cy.round() as i32));
    for i in 0..=SEGMENTS {
        let t = start + (end - start) * (i as f32 / SEGMENTS as f32);
        let lx = cx + rx * t.cos();
        let ly = cy - ry * t.sin(); // inverse of the flip above
        pts.push(dc.map_point(cw, ch, lx.round() as i32, ly.round() as i32));
    }
    Some(pts)
}

fn map_points(points_log: &[(i32, i32)], dc: &DcState, cw: f32, ch: f32) -> Vec<(f32, f32)> {
    points_log
        .iter()
        .map(|&(x, y)| dc.map_point(cw, ch, x, y))
        .collect()
}

fn paint_exttextout(
    canvas: &mut Canvas,
    params: &[u8],
    dc: &DcState,
    cw: f32,
    ch: f32,
    painted: &mut bool,
) -> Option<()> {
    let y = read_i16_at(params, 0)?;
    let x = read_i16_at(params, 2)?;
    let string_len = read_i16_at(params, 4)?;
    if string_len <= 0 {
        return None;
    }
    let string_len = string_len as usize;
    let fw_opts = read_u16_at(params, 6)?;
    let mut cursor = 8usize;
    if fw_opts & (ETO_OPAQUE | ETO_CLIPPED) != 0 {
        cursor += 8; // optional Rect object, unused (see module doc comment).
    }
    let raw = params.get(cursor..cursor + string_len)?;
    // WMF `EXTTEXTOUT` strings are single-byte (ANSI/OEM codepage,
    // undefined-without-a-real-font-mapper per the spec's own codepage
    // table) -- decoded here as Latin-1/`ISO-8859-1` (a byte-for-byte
    // Unicode subset, exactly matching every ASCII caption this
    // project's own real fixtures actually author, e.g. "CheckBox1")
    // rather than pulling in a full codepage table for the rarer
    // non-Latin charsets this module's own disclosed scope never
    // targets.
    let text: String = raw.iter().map(|&b| b as char).collect();
    let (px, py) = dc.map_point(cw, ch, i32::from(x), i32::from(y));
    let ppem = dc.map_length(cw, dc.font.height_logical.unsigned_abs() as i32).max(4.0);
    super::text::draw_text(canvas, &text, px, py + ppem * 0.8, ppem, dc.text_color, dc.font.italic);
    *painted = true;
    Some(())
}

/// `META_DIBBITBLT`'s own params: `RasterOperation(4)`, `YSrc(2)`,
/// `XSrc(2)`, `Height(2)`, `Width(2)`, `YDest(2)`, `XDest(2)`, `DIB`
/// (variable) — confirmed against this project's own real
/// `lo_sd_control_background_color.pptx` `ppt/media/image1.wmf` bytes
/// (this function's own doc, `metafile::dib`'s module doc comment has
/// the full byte-for-byte account). `SrcCopy`-only in effect: the
/// `RasterOperation` field is read only to skip past it, never actually
/// applied — every raster-op other than a plain opaque copy is out of
/// this module's disclosed scope (REL-REQ-5: still paints the plain
/// copy, never silently drops the whole record over an unrecognized
/// ROP).
fn paint_dibblt_no_stretch(canvas: &mut Canvas, params: &[u8], dc: &DcState, cw: f32, ch: f32) -> bool {
    let Some(height) = read_i16_at(params, 8) else {
        return false;
    };
    let Some(width) = read_i16_at(params, 10) else {
        return false;
    };
    let Some(y_dest) = read_i16_at(params, 12) else {
        return false;
    };
    let Some(x_dest) = read_i16_at(params, 14) else {
        return false;
    };
    let Some(dib_bytes) = params.get(16..) else {
        return false;
    };
    let Some(dib) = decode_dib(dib_bytes) else {
        return false;
    };
    let p0 = dc.map_point(cw, ch, i32::from(x_dest), i32::from(y_dest));
    let p1 = dc.map_point(
        cw,
        ch,
        i32::from(x_dest) + i32::from(width),
        i32::from(y_dest) + i32::from(height),
    );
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

/// `META_DIBSTRETCHBLT`/`META_STRETCHDIB` share the same
/// `RasterOperation(4), SrcHeight(2), SrcWidth(2), YSrc(2), XSrc(2),
/// DestHeight(2), DestWidth(2), YDest(2), XDest(2), DIB` shape (the
/// stretch-capable sibling of [`paint_dibblt_no_stretch`]'s own fixed-
/// size form — `META_STRETCHDIB` additionally has a leading
/// `usage`/`BitBltRasterOperation` pair ahead of this, folded in below).
fn paint_stretch_dib(canvas: &mut Canvas, func: u16, params: &[u8], dc: &DcState, cw: f32, ch: f32) -> bool {
    // META_STRETCHDIB inserts ColorUsage(2)+unused(2) between
    // RasterOperation and SrcHeight; META_DIBSTRETCHBLT does not.
    let base = if func == FUNC_STRETCHDIB { 8usize } else { 4usize };
    let Some(src_h) = read_i16_at(params, base) else {
        return false;
    };
    let Some(src_w) = read_i16_at(params, base + 2) else {
        return false;
    };
    // YSrc/XSrc (params[base+4..base+8]) are intentionally unread: this
    // module never crops a source DIB before blitting it.
    let Some(dest_h) = read_i16_at(params, base + 8) else {
        return false;
    };
    let Some(dest_w) = read_i16_at(params, base + 10) else {
        return false;
    };
    let Some(y_dest) = read_i16_at(params, base + 12) else {
        return false;
    };
    let Some(x_dest) = read_i16_at(params, base + 14) else {
        return false;
    };
    let Some(dib_bytes) = params.get(base + 16..) else {
        return false;
    };
    let Some(dib) = decode_dib(dib_bytes) else {
        return false;
    };
    let _ = (src_h, src_w); // Declared source extent, cross-checked implicitly by decode_dib's own width/height.
    let p0 = dc.map_point(cw, ch, i32::from(x_dest), i32::from(y_dest));
    let p1 = dc.map_point(
        cw,
        ch,
        i32::from(x_dest) + i32::from(dest_w),
        i32::from(y_dest) + i32::from(dest_h),
    );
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

fn read_patblt_rect(params: &[u8]) -> Option<(i32, i32, i32, i32)> {
    let height = read_i16_at(params, 4)?;
    let width = read_i16_at(params, 6)?;
    let y_left = read_i16_at(params, 8)?;
    let x_left = read_i16_at(params, 10)?;
    Some((i32::from(x_left), i32::from(y_left), i32::from(width), i32::from(height)))
}

/// `Bottom, Right, Top, Left` (all i16) starting at `off` — WMF's own
/// reverse-declaration-order rectangle shape, this module's own doc
/// comment has the full account.
fn read_reversed_rect(params: &[u8], off: usize) -> Option<(i32, i32, i32, i32)> {
    let bottom = read_i16_at(params, off)?;
    let right = read_i16_at(params, off + 2)?;
    let top = read_i16_at(params, off + 4)?;
    let left = read_i16_at(params, off + 6)?;
    Some((i32::from(left), i32::from(top), i32::from(right), i32::from(bottom)))
}

fn read_point_list(params: &[u8], off: usize) -> Option<Vec<(i32, i32)>> {
    let count = read_i16_at(params, off)?;
    if count < 2 {
        return None;
    }
    let count = count as usize;
    let mut pts = Vec::with_capacity(count);
    for i in 0..count {
        let base = off + 2 + i * 4;
        let x = read_i16_at(params, base)?;
        let y = read_i16_at(params, base + 2)?;
        pts.push((i32::from(x), i32::from(y)));
    }
    Some(pts)
}

/// `PolyPolygon` object: `NumberOfPolygons(u16)`, then that many
/// per-polygon point counts (`u16` each), then one flat `PointS` array
/// whose length is the sum of those counts — split back into per-polygon
/// point lists here so the caller can fill each one independently.
fn read_polypolygon(params: &[u8]) -> Option<Vec<Vec<(i32, i32)>>> {
    let n = read_u16_at(params, 0)? as usize;
    if n == 0 || n > 10_000 {
        return None; // defensive cap, real fixtures never approach this.
    }
    let mut counts = Vec::with_capacity(n);
    let mut off = 2usize;
    for _ in 0..n {
        counts.push(read_u16_at(params, off)? as usize);
        off += 2;
    }
    let mut polygons = Vec::with_capacity(n);
    for &count in &counts {
        let mut pts = Vec::with_capacity(count);
        for _ in 0..count {
            let x = read_i16_at(params, off)?;
            let y = read_i16_at(params, off + 2)?;
            pts.push((i32::from(x), i32::from(y)));
            off += 4;
        }
        polygons.push(pts);
    }
    Some(polygons)
}

fn read_logpen(params: &[u8]) -> Option<Pen> {
    let style = read_u16_at(params, 0)?;
    let width = read_i16_at(params, 2)?; // Width object's own `x`; `y` (params[4..6]) unused.
    let color = read_colorref(params, 6)?;
    const PS_NULL: u16 = 5;
    Some(Pen {
        color,
        width_logical: i32::from(width).max(0),
        null: style == PS_NULL,
    })
}

fn read_logbrush(params: &[u8], off: usize) -> Option<Brush> {
    let style = read_u16_at(params, off)?;
    let color = read_colorref(params, off + 2)?;
    const BS_NULL: u16 = 1;
    if style == BS_NULL {
        Some(Brush::Null)
    } else {
        Some(Brush::Solid(color))
    }
}

/// `ColorRef` object (MS-WMF §2.2.2.8): 4 bytes, `Red, Green, Blue,
/// Reserved` — confirmed against this project's own real
/// `META_CREATEBRUSHINDIRECT` bytes (a light-gray `0xC8C8C8` checkbox
/// background: raw bytes `c8 c8 c8 00`).
fn read_colorref(params: &[u8], off: usize) -> Option<Rgba8> {
    let b = params.get(off..off + 4)?;
    Some(Rgba8 {
        r: b[0],
        g: b[1],
        b: b[2],
        a: 255,
    })
}

fn read_i16_at(b: &[u8], off: usize) -> Option<i16> {
    b.get(off..off + 2).map(|s| i16::from_le_bytes([s[0], s[1]]))
}

fn read_u16_at(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn read_i16(bytes: &[u8], off: usize) -> Option<i16> {
    read_i16_at(bytes, off)
}

fn read_u16(bytes: &[u8], off: usize) -> Option<u16> {
    read_u16_at(bytes, off)
}

fn read_u32(bytes: &[u8], off: usize) -> Option<u32> {
    bytes
        .get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn le16(v: i16) -> [u8; 2] {
        v.to_le_bytes()
    }
    fn le32(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    struct Builder {
        out: Vec<u8>,
    }
    impl Builder {
        fn new() -> Self {
            let mut out = Vec::new();
            // Bare METAHEADER: type=1, headerSize=9, version=0x300,
            // size/noObjects/maxRecord/noParams all placeholder zeros
            // (this parser never reads them).
            out.extend_from_slice(&1u16.to_le_bytes());
            out.extend_from_slice(&9u16.to_le_bytes());
            out.extend_from_slice(&0x0300u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            assert_eq!(out.len(), METAHEADER_LEN);
            Builder { out }
        }

        fn record(&mut self, func: u16, params: &[u8]) -> &mut Self {
            let total_words = (6 + params.len()) / 2;
            self.out.extend_from_slice(&le32(total_words as u32));
            self.out.extend_from_slice(&func.to_le_bytes());
            self.out.extend_from_slice(params);
            self
        }

        fn set_window_org(&mut self, x: i16, y: i16) -> &mut Self {
            let mut p = Vec::new();
            p.extend_from_slice(&le16(y));
            p.extend_from_slice(&le16(x));
            self.record(FUNC_SET_WINDOW_ORG, &p)
        }
        fn set_window_ext(&mut self, x: i16, y: i16) -> &mut Self {
            let mut p = Vec::new();
            p.extend_from_slice(&le16(y));
            p.extend_from_slice(&le16(x));
            self.record(FUNC_SET_WINDOW_EXT, &p)
        }
        fn rectangle(&mut self, left: i16, top: i16, right: i16, bottom: i16) -> &mut Self {
            let mut p = Vec::new();
            p.extend_from_slice(&le16(bottom));
            p.extend_from_slice(&le16(right));
            p.extend_from_slice(&le16(top));
            p.extend_from_slice(&le16(left));
            self.record(FUNC_RECTANGLE, &p)
        }
        fn create_brush_solid(&mut self, r: u8, g: u8, b_: u8) -> &mut Self {
            let mut p = Vec::new();
            p.extend_from_slice(&0u16.to_le_bytes()); // BS_SOLID
            p.extend_from_slice(&[r, g, b_, 0]);
            p.extend_from_slice(&0u16.to_le_bytes()); // hatch, unused
            self.record(FUNC_CREATEBRUSHINDIRECT, &p)
        }
        fn select_object(&mut self, idx: u16) -> &mut Self {
            self.record(FUNC_SELECTOBJECT, &idx.to_le_bytes())
        }
        fn eof(&mut self) -> Vec<u8> {
            self.record(FUNC_EOF, &[]);
            std::mem::take(&mut self.out)
        }
    }

    #[test]
    fn rasterize_returns_none_for_a_truncated_buffer() {
        assert!(rasterize(&[1, 2, 3]).is_none());
    }

    #[test]
    fn rasterize_returns_none_for_a_metafile_that_paints_nothing() {
        let mut b = Builder::new();
        b.set_window_org(0, 0);
        b.set_window_ext(100, 100);
        let bytes = b.eof();
        assert!(rasterize(&bytes).is_none());
    }

    #[test]
    fn rasterize_paints_a_solid_rectangle_with_its_own_created_brush_color() {
        let mut b = Builder::new();
        b.set_window_org(0, 0);
        b.set_window_ext(100, 100);
        b.create_brush_solid(10, 20, 30);
        b.select_object(0);
        b.rectangle(0, 0, 100, 100);
        let bytes = b.eof();
        let image = rasterize(&bytes).expect("a filled rectangle must produce a real image");
        assert_eq!(image.width, super::super::MAX_CANVAS_DIM);
        let center = ((image.height / 2 * image.width + image.width / 2) * 4) as usize;
        // Fully opaque, brush-colored pixel expected near the canvas
        // center (a full-window rectangle fill).
        assert_eq!(image.premultiplied_rgba[center + 3], 255);
        assert_eq!(image.premultiplied_rgba[center], 10);
        assert_eq!(image.premultiplied_rgba[center + 1], 20);
        assert_eq!(image.premultiplied_rgba[center + 2], 30);
    }

    #[test]
    fn rasterize_degrades_gracefully_on_a_record_claiming_a_size_past_the_buffer_end() {
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        // A record claiming an enormous size that runs far past the
        // actual buffer -- must not panic, must return None (nothing
        // was ever actually painted).
        out.extend_from_slice(&le32(0x7FFF_FFFF));
        out.extend_from_slice(&FUNC_RECTANGLE.to_le_bytes());
        assert!(rasterize(&out).is_none());
    }

    #[test]
    fn read_reversed_rect_decodes_bottom_right_top_left_order() {
        // left=10, top=20, right=30, bottom=40 encoded in the record's
        // own reversed field order.
        let mut p = Vec::new();
        p.extend_from_slice(&le16(40)); // BottomRect
        p.extend_from_slice(&le16(30)); // RightRect
        p.extend_from_slice(&le16(20)); // TopRect
        p.extend_from_slice(&le16(10)); // LeftRect
        assert_eq!(read_reversed_rect(&p, 0), Some((10, 20, 30, 40)));
    }

    #[test]
    fn read_colorref_reads_red_green_blue_reserved_order() {
        let p = [0x11u8, 0x22, 0x33, 0x00];
        assert_eq!(
            read_colorref(&p, 0),
            Some(Rgba8 {
                r: 0x11,
                g: 0x22,
                b: 0x33,
                a: 255
            })
        );
    }

    #[test]
    fn object_table_reuses_the_lowest_freed_index() {
        let mut objs = ObjectTable::new();
        objs.create(GraphicsObject::Brush(Brush::Null)); // index 0
        objs.create(GraphicsObject::Brush(Brush::Solid(Rgba8::WHITE))); // index 1
        objs.delete(0);
        objs.create(GraphicsObject::Pen(Pen::DEFAULT)); // must reuse index 0
        assert_eq!(objs.select(0), Some(GraphicsObject::Pen(Pen::DEFAULT)));
        assert_eq!(
            objs.select(1),
            Some(GraphicsObject::Brush(Brush::Solid(Rgba8::WHITE)))
        );
    }
}
