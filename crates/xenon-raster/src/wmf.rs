//! A narrow, disclosed-subset **real decoder** for WMF (Windows Metafile,
//! MS-WMF), promoting WMF specifically -- never EMF, see this module's own
//! "Scope" section -- past SPEC-17 MEDIA-REQ-1's "not decoded, hatch
//! placeholder" posture ([`crate::placeholder::sniff_metafile`]/
//! [`crate::placeholder::metafile_placeholder`], MEDIA-REQ-3's "poster
//! honesty" hatch) toward MEDIA-REQ-5's "subset-rasterization of the actual
//! metafile record stream" for a bounded, real GDI record-opcode subset.
//! `docs/decisions/media-intake-005-wmf-vector-decode.md` records the full
//! promotion decision (dependency-vs-hand-rolled audit, corpus survey,
//! before/after evidence); this module's own doc comments summarize the
//! design.
//!
//! # Scope, stated plainly (REL-REQ-5: disclose exactly, never imply more)
//!
//! [`decode_wmf`] interprets a **fixed allowlist** of WMF record opcodes.
//! The moment it meets *any* record type, parameter value, or malformed
//! byte layout outside that allowlist, it abandons the whole decode and
//! returns `None` -- **never a partial canvas**. There is no "best effort"
//! mode: either this module fully understood every single record from the
//! metafile header through `META_EOF`, in which case the returned
//! [`ImagePaint`] is a complete, correct rendering of that file's own
//! record stream (within the geometric/color model below), or it
//! understood none of it and the caller's own existing hatch-placeholder
//! fallback paints instead. This is a stronger, more conservative contract
//! than [`crate::image::decode_gif`]'s own "reject the whole frame on any
//! unsupported feature" posture applied to a much larger opcode space, and
//! is the direct answer to the ticket's own instruction: "never partially
//! render then crash or silently produce garbage."
//!
//! **Implemented / understood records** (anything else bails):
//!
//! | Record | Role |
//! |---|---|
//! | `META_EOF` | terminates a successful decode |
//! | `META_SAVEDC` / `META_RESTOREDC` | DC state stack (`RESTOREDC` only for the (very common) `-1` "most recent" form -- MS-WMF's positive/relative forms bail) |
//! | `META_SETWINDOWORG` / `META_SETWINDOWEXT` | the device-independent logical-to-raster mapping (nonzero extent required) |
//! | `META_SETMAPMODE` | parsed, value ignored (the mapping is driven entirely by window org/ext, not by the mode enum -- see "Coordinate mapping" below) |
//! | `META_SETPOLYFILLMODE` | `ALTERNATE`(1)/`WINDING`(2) only |
//! | `META_SETROP2` | `R2_COPYPEN`(13, GDI's own default) only -- anything else bails rather than silently painting as if it were a plain copy |
//! | `META_MOVETO` / `META_LINETO` | current position + a stroked line segment |
//! | `META_RECTANGLE` / `META_ELLIPSE` | axis-aligned bounding-box fill+stroke |
//! | `META_POLYGON` / `META_POLYLINE` / `META_POLYPOLYGON` | closed fill+stroke / open stroke-only / multi-contour fill+stroke |
//! | `META_CREATEPENINDIRECT` | `PS_SOLID`(0) or `PS_NULL`(5) only -- dashed/dotted styles bail |
//! | `META_CREATEBRUSHINDIRECT` | `BS_SOLID`(0) or `BS_NULL`(1) only -- hatch/pattern/DIB-pattern brushes bail (the ticket's own "solid-color brush fills only -- no hatch/pattern brushes") |
//! | `META_SELECTOBJECT` / `META_DELETEOBJECT` | the GDI object table (pens/brushes only; index reuse follows GDI's documented "smallest free slot" rule) |
//! | `META_ESCAPE` | parsed and unconditionally ignored -- MS-WMF's own documented behavior for an escape function a playback device does not recognize, not a guess |
//!
//! **Explicitly out of scope, bails on sight**: any text record
//! (`META_TEXTOUT`/`META_EXTTEXTOUT`, and everything that only exists to
//! feed them -- `META_CREATEFONTINDIRECT`, `META_SETTEXTCOLOR`,
//! `META_SETTEXTALIGN`, ...), every raster/DIB record
//! (`META_DIBBITBLT`/`META_STRETCHDIB`/`META_DIBSTRETCHBLT`/
//! `META_BITBLT`/`META_STRETCHBLT`/`META_SETDIBTODEV`/
//! `META_DIBCREATEPATTERNBRUSH`/`META_PATBLT`), every clip-region record
//! (`META_SELECTCLIPREGION`/`META_INTERSECTCLIPRECT`/
//! `META_EXCLUDECLIPRECT`/`META_OFFSETCLIPRGN`/`META_CREATEREGION`), the
//! whole palette family, arcs/pies/chords/round-rects/flood-fills/
//! set-pixel, viewport records (`META_SETVIEWPORTORG`/`EXT`,
//! `META_OFFSETWINDOWORG`/`VIEWPORTORG`, `META_SCALEWINDOWEXT`/
//! `VIEWPORTEXT`), and any WMF opcode this module does not name above at
//! all. `docs/decisions/media-intake-005-wmf-vector-decode.md`'s own
//! corpus survey found real fixtures whose record streams are dominated by
//! several of these (`META_DIBSTRETCHBLT` + `META_EXTTEXTOUT` "OLE package
//! icon" previews; `META_EXTTEXTOUT`-only text renders) -- those correctly
//! bail to the existing hatch placeholder, not a guess.
//!
//! A palette-relative `COLORREF` (MS-WMF: any value whose top byte is
//! nonzero -- `0x01` = `PALETTEINDEX`, `0x02` = `PALETTERGB`) also bails at
//! the `META_CREATE{PEN,BRUSH}INDIRECT` record that carries it: this
//! module has no palette table to resolve it against (`META_CREATEPALETTE`
//! is itself unimplemented), so treating the raw bytes as if they were a
//! plain `0x00BBGGRR` triple would silently paint the wrong color -- the
//! exact "confidently wrong, worse than the honest hatch" failure mode the
//! ticket warns against, not merely "an unimplemented feature."
//!
//! # Coordinate mapping (LR-INV-2 determinism)
//!
//! WMF's own coordinate system is already integer logical units; the only
//! mapping this module ever performs is the affine map `META_SETWINDOWORG`/
//! `META_SETWINDOWEXT` establish: `raster = (logical - window_org) *
//! canvas_size / window_ext`, evaluated per axis. A negative `window_ext`
//! component is not an error -- it is GDI's own well-defined mechanism for
//! a metafile to author in a "Y increases upward" logical space (common
//! from CAD/illustration tools) while GDI's device space stays Y-down; the
//! plain signed-integer formula above already produces the correct flip
//! with no special-casing, confirmed against a real corpus fixture (see
//! the design decision doc's own worked example:
//! `poi_customGeo/ppt/media/image6.wmf`'s window extent is `(871, -1004)`
//! and the formula reproduces its own Aldus Placeable Header bounding box
//! exactly on both axes).
//!
//! [`decode_wmf`] allocates its output raster **once**, sized (aspect-
//! ratio-preserving, longest side [`MAX_CANVAS_SIDE`]) from whichever
//! `window_ext` is active at the *first* drawing record it meets -- not
//! recomputed if a later `META_SETWINDOWEXT`/`META_RESTOREDC` changes the
//! extent again. Every individual draw call still maps through *its own*
//! current window org/ext against that fixed-size canvas, so this is a
//! resolution choice, not a coordinate-system assumption: content is not
//! silently misplaced if the window changes mid-stream, only the pixel
//! density of the one shared canvas was chosen from the first draw's own
//! scale.
//!
//! The canvas-size choice itself is the one place this module performs a
//! rounding decision on an output-affecting integer value, and it goes
//! through [`round_ratio`] (a sign-normalizing wrapper that then defers to
//! [`xenon_layout::math::round_emu`], ARCH-REQ-18's single rounding site --
//! `round_emu` itself requires a positive denominator, which a raw,
//! possibly-negative `window_ext` does not satisfy, hence the wrapper
//! rather than calling it directly). Per-vertex logical-to-raster mapping
//! ([`map_point`]) is a plain `f64` affine evaluation cast to `f32` at the
//! `tiny-skia` call boundary -- the same "integer decision once, `f32` only
//! at the pinned-rasterizer boundary" posture every other path in this
//! crate already takes (`tiny-skia` itself is `=0.12.0`,
//! `default-features = false, features = ["std"]`, scalar `highp`, already
//! the whole raster backend's determinism foundation -- not a new
//! invariant this module introduces). [`tests::decoding_the_same_bytes_
//! three_times_is_byte_identical`] and the design decision doc's own
//! whole-corpus hash proof both pin this empirically, not just by
//! construction.
//!
//! # What this module does not attempt
//!
//! No text is ever rendered (any `TEXTOUT`/`EXTTEXTOUT` record bails the
//! whole file). No embedded raster content (`DIBBITBLT` and siblings)
//! is ever composited. No clipping. No dash patterns, hatch/pattern
//! brushes, or non-`COPYPEN` raster ops. **EMF is not this module's
//! concern at all** -- `crate::placeholder::sniff_metafile`'s
//! [`crate::placeholder::MetafileKind::Emf`] arm is untouched, and stays on
//! the hatch placeholder; EMF is a materially larger, GDI+-layered format
//! this ticket explicitly does not attempt (see the design decision doc's
//! own "Not adopted this round" section).

use crate::backend::{ImageCrop, ImagePaint};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Longest raster side [`decode_wmf`] ever allocates, aspect-ratio
/// preserving -- the same "small and fixed, the caller stretches it onto
/// the shape's own resolved quad regardless of intrinsic size" posture
/// [`crate::placeholder::PLACEHOLDER_TILE_PX`]'s own doc comment
/// establishes, just larger: real vector content (a logo, a diagram)
/// needs enough resolution to read as real content rather than a blur once
/// stretched across a typical picture-sized shape, where a 32px hatch tile
/// does not need to (a repeating pattern hides its own low resolution;
/// real linework does not).
pub const MAX_CANVAS_SIDE: u32 = 512;

/// Aldus Placeable Metafile header magic (`0x9AC6CDD7` little-endian) --
/// the same constant [`crate::placeholder::sniff_metafile`] already
/// recognizes by name; duplicated here (not imported) because that
/// module's constant is private and the two recognition sites have
/// deliberately different jobs (sniff vs. actually skip the 22-byte
/// header this module has no other use for).
const WMF_PLACEABLE_MAGIC_LE: [u8; 4] = [0xD7, 0xCD, 0xC6, 0x9A];

/// Aldus Placeable Header length in bytes (key 4 + hmf 2 + bbox 8 + inch 2
/// + reserved 4 + checksum 2 = 22) -- skipped whole, never read: the
/// header's own bounding box uses a *separate* coordinate system from the
/// metafile body's own `META_SETWINDOWORG`/`META_SETWINDOWEXT` (this
/// module's own "Coordinate mapping" doc section), so nothing in it is
/// load-bearing for this module.
const PLACEABLE_HEADER_LEN: usize = 22;

/// `METAHEADER.mtHeaderSize`: always `9` (WORDs) for a conformant WMF.
const META_HEADER_SIZE_WORDS: u16 = 9;

const R2_COPYPEN: u16 = 13;
const POLYFILLMODE_ALTERNATE: u16 = 1;
const POLYFILLMODE_WINDING: u16 = 2;
const PS_SOLID: u16 = 0;
const PS_NULL: u16 = 5;
const BS_SOLID: u16 = 0;
const BS_NULL: u16 = 1;
const META_EOF: u16 = 0x0000;

/// Bounds-checked, panic-free forward-only byte cursor -- the same
/// discipline [`crate::image::GifCursor`] already establishes for this
/// crate's other from-scratch binary-format readers, reused in shape (not
/// literally shared: this one adds signed 16/32-bit little-endian reads
/// WMF's own record fields need that GIF's byte-oriented format never
/// does).
struct WmfCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> WmfCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn u8(&mut self) -> Option<u8> {
        let byte = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(byte)
    }

    fn u16_le(&mut self) -> Option<u16> {
        let lo = self.u8()?;
        let hi = self.u8()?;
        Some(u16::from_le_bytes([lo, hi]))
    }

    fn i16_le(&mut self) -> Option<i16> {
        Some(self.u16_le()? as i16)
    }

    fn u32_le(&mut self) -> Option<u32> {
        let a = self.u8()?;
        let b = self.u8()?;
        let c = self.u8()?;
        let d = self.u8()?;
        Some(u32::from_le_bytes([a, b, c, d]))
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }
}

/// A selected pen's resolved paint state -- copied out of the object table
/// at `META_SELECTOBJECT` time (not a live reference into it), so a later
/// `META_DELETEOBJECT` on the now-unselected table slot can never
/// retroactively affect an already-selected pen, matching real GDI (which
/// never permits deleting a currently-selected object) either way.
#[derive(Clone, Copy)]
enum PenState {
    /// `PS_NULL` -- selected, but strokes nothing.
    Null,
    /// `PS_SOLID`. `hairline` is GDI's own "pen width 0 means exactly one
    /// device pixel, regardless of any logical-to-device scale" rule
    /// (`LOGPEN.lopnWidth.x == 0`); a nonzero `width_logical` is scaled by
    /// the same logical-to-raster factor [`map_point`] uses for
    /// coordinates.
    Solid {
        hairline: bool,
        width_logical: i32,
        rgb: [u8; 3],
    },
}

/// A selected brush's resolved paint state, [`PenState`]'s fill-side
/// sibling.
#[derive(Clone, Copy)]
enum BrushState {
    /// `BS_NULL` -- selected, but fills nothing.
    Null,
    /// `BS_SOLID` only (the ticket's own "solid-color brush fills only --
    /// no hatch/pattern brushes"); any other `LOGBRUSH.lbStyle` bails at
    /// `META_CREATEBRUSHINDIRECT` itself, so this variant is the only one
    /// that ever exists.
    Solid { rgb: [u8; 3] },
}

/// One MS-WMF Metafile Object Table entry this module tracks. Every
/// `META_CREATE*INDIRECT` record this module does not recognize
/// (`META_CREATEFONTINDIRECT`, `META_CREATEPALETTE`, ...) bails the whole
/// decode outright (this module's own "all-or-nothing" doc-comment
/// section) rather than occupying a placeholder table slot, so this enum
/// only ever needs the two variants a supported `META_SELECTOBJECT` can
/// reach.
#[derive(Clone, Copy)]
enum GdiObject {
    Pen(PenState),
    Brush(BrushState),
}

/// The subset of a WMF playback device context this module's own record
/// allowlist can ever change. `Copy` on purpose: `META_SAVEDC` pushes a
/// plain field-for-field copy, `META_RESTOREDC` pops one back -- GDI's own
/// documented DC-stack semantics, not a re-derived approximation.
#[derive(Clone, Copy)]
struct DcState {
    window_org: (i32, i32),
    window_ext: (i32, i32),
    has_window: bool,
    current_pos: (i32, i32),
    pen: PenState,
    brush: BrushState,
    poly_fill_mode: u16,
    rop2: u16,
}

impl Default for DcState {
    /// GDI's own documented stock defaults for a fresh device context:
    /// `BLACK_PEN` (solid, hairline, black), `WHITE_BRUSH` (solid white),
    /// `ALTERNATE` poly-fill mode, `R2_COPYPEN` raster op.
    fn default() -> Self {
        Self {
            window_org: (0, 0),
            window_ext: (0, 0),
            has_window: false,
            current_pos: (0, 0),
            pen: PenState::Solid {
                hairline: true,
                width_logical: 0,
                rgb: [0, 0, 0],
            },
            brush: BrushState::Solid { rgb: [255, 255, 255] },
            poly_fill_mode: POLYFILLMODE_ALTERNATE,
            rop2: R2_COPYPEN,
        }
    }
}

/// `num / den` rounded half-away-from-zero via
/// [`xenon_layout::math::round_emu`] (ARCH-REQ-18's single rounding site)
/// -- normalizing `den`'s sign first, since `round_emu` itself requires a
/// positive denominator (`debug_assert!(den > 0)`) and this module's own
/// `window_ext` values are signed and legitimately negative (see the
/// module doc comment's "Coordinate mapping" section). Negating both
/// operands when `den < 0` does not change the rational value `num/den`,
/// only which operand carries the sign, so this is not a second rounding
/// rule -- it is exactly `round_emu`'s own rule, applied to an
/// equivalent, sign-normalized fraction.
fn round_ratio(num: i128, den: i128) -> i64 {
    if den < 0 {
        xenon_layout::math::round_emu(-num, -den)
    } else {
        xenon_layout::math::round_emu(num, den)
    }
}

/// Chooses [`decode_wmf`]'s one raster canvas size from a `window_ext`,
/// aspect-ratio preserving, longest side [`MAX_CANVAS_SIDE`]. `None` if
/// either axis is zero (a degenerate extent [`decode_wmf`]'s own
/// `META_SETWINDOWEXT` handling already rejects before this is ever
/// called, defensive here too).
fn canvas_dims(window_ext: (i32, i32)) -> Option<(u32, u32)> {
    let ext_x = i128::from(window_ext.0.unsigned_abs());
    let ext_y = i128::from(window_ext.1.unsigned_abs());
    if ext_x == 0 || ext_y == 0 {
        return None;
    }
    let long = ext_x.max(ext_y);
    let side = i128::from(MAX_CANVAS_SIDE);
    let w = round_ratio(ext_x * side, long).clamp(1, i64::from(MAX_CANVAS_SIDE));
    let h = round_ratio(ext_y * side, long).clamp(1, i64::from(MAX_CANVAS_SIDE));
    Some((w as u32, h as u32))
}

/// Maps one logical-unit point to a raster-space `(x, y)` in pixels, via
/// the current `dc`'s own `window_org`/`window_ext` (this module's own
/// "Coordinate mapping" doc section) against the already-fixed
/// `canvas_w`/`canvas_h`. `f64` intermediate precision, `f32` only at the
/// return (the `tiny-skia` call boundary) -- see the module doc comment.
fn map_point(dc: &DcState, canvas_w: u32, canvas_h: u32, x: i32, y: i32) -> (f32, f32) {
    let px = (f64::from(x - dc.window_org.0) * f64::from(canvas_w)) / f64::from(dc.window_ext.0);
    let py = (f64::from(y - dc.window_org.1) * f64::from(canvas_h)) / f64::from(dc.window_ext.1);
    (px as f32, py as f32)
}

fn pen_rgb(dc: &DcState) -> Option<[u8; 3]> {
    match dc.pen {
        PenState::Null => None,
        PenState::Solid { rgb, .. } => Some(rgb),
    }
}

fn brush_rgb(dc: &DcState) -> Option<[u8; 3]> {
    match dc.brush {
        BrushState::Null => None,
        BrushState::Solid { rgb } => Some(rgb),
    }
}

/// The current pen's stroke width in raster pixels, or `None` for
/// `PS_NULL` (nothing to stroke). Anisotropic `window_ext` (different x
/// and y scale factors) has no single correct pen-width scale; this
/// module uses the x-axis factor uniformly (a disclosed simplification --
/// real-world corpus pens are overwhelmingly hairline (`width_logical ==
/// 0`), for which this choice is moot).
fn pen_width_px(dc: &DcState, canvas_w: u32) -> Option<f32> {
    match dc.pen {
        PenState::Null => None,
        PenState::Solid { hairline: true, .. } => Some(1.0),
        PenState::Solid {
            hairline: false,
            width_logical,
            ..
        } => {
            let scale = f64::from(canvas_w) / f64::from(dc.window_ext.0.abs());
            Some(((f64::from(width_logical) * scale) as f32).max(1.0))
        }
    }
}

fn solid_paint(rgb: [u8; 3]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
    paint.anti_alias = true;
    paint
}

fn fill_rule_for(poly_fill_mode: u16) -> FillRule {
    if poly_fill_mode == POLYFILLMODE_WINDING {
        FillRule::Winding
    } else {
        FillRule::EvenOdd
    }
}

/// `META_RECTANGLE`/`META_ELLIPSE`'s shared fill-then-stroke body --
/// `ellipse` selects [`PathBuilder::push_oval`] over [`PathBuilder::
/// push_rect`], everything else (brush fill, then pen stroke, current DC
/// state) is identical, matching MS-WMF's own "the ellipse is outlined by
/// using the pen and is filled using using the brush... defined in the
/// playback device context" wording for both records essentially
/// verbatim.
fn paint_box(pm: &mut Pixmap, cw: u32, dc: &DcState, rect: Rect, ellipse: bool) {
    if let Some(rgb) = brush_rgb(dc) {
        let paint = solid_paint(rgb);
        let mut pb = PathBuilder::new();
        if ellipse {
            pb.push_oval(rect);
        } else {
            pb.push_rect(rect);
        }
        if let Some(path) = pb.finish() {
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    if let (Some(rgb), Some(width)) = (pen_rgb(dc), pen_width_px(dc, cw)) {
        let paint = solid_paint(rgb);
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        let mut pb = PathBuilder::new();
        if ellipse {
            pb.push_oval(rect);
        } else {
            pb.push_rect(rect);
        }
        if let Some(path) = pb.finish() {
            pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
}

fn box_rect(dc: &DcState, cw: u32, ch: u32, left: i32, top: i32, right: i32, bottom: i32) -> Option<Rect> {
    let (x0, y0) = map_point(dc, cw, ch, left, top);
    let (x1, y1) = map_point(dc, cw, ch, right, bottom);
    Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
}

/// `META_POLYGON`/`META_POLYPOLYGON`'s shared body: one `tiny-skia` path
/// with one closed contour per entry in `subpaths`, filled **once** across
/// every contour together (so overlapping contours interact per
/// `dc.poly_fill_mode` exactly as GDI's own `PolyPolygon` defines --
/// e.g. an inner contour subtracting a hole under `EvenOdd`), then each
/// contour's own outline stroked with the current pen. `META_POLYGON`
/// calls this with a single-element `subpaths`.
fn paint_polygon(pm: &mut Pixmap, cw: u32, ch: u32, dc: &DcState, subpaths: &[Vec<(i32, i32)>]) {
    if let Some(rgb) = brush_rgb(dc) {
        let mut pb = PathBuilder::new();
        for pts in subpaths {
            add_closed_contour(&mut pb, dc, cw, ch, pts);
        }
        if let Some(path) = pb.finish() {
            let paint = solid_paint(rgb);
            pm.fill_path(
                &path,
                &paint,
                fill_rule_for(dc.poly_fill_mode),
                Transform::identity(),
                None,
            );
        }
    }
    if let (Some(rgb), Some(width)) = (pen_rgb(dc), pen_width_px(dc, cw)) {
        let paint = solid_paint(rgb);
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        let mut pb = PathBuilder::new();
        for pts in subpaths {
            add_closed_contour(&mut pb, dc, cw, ch, pts);
        }
        if let Some(path) = pb.finish() {
            pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
}

fn add_closed_contour(pb: &mut PathBuilder, dc: &DcState, cw: u32, ch: u32, pts: &[(i32, i32)]) {
    let Some(&(fx, fy)) = pts.first() else {
        return;
    };
    let (x0, y0) = map_point(dc, cw, ch, fx, fy);
    pb.move_to(x0, y0);
    for &(x, y) in &pts[1..] {
        let (px, py) = map_point(dc, cw, ch, x, y);
        pb.line_to(px, py);
    }
    pb.close();
}

/// `META_POLYLINE`: pen-only, open (never closed/filled).
fn stroke_polyline(pm: &mut Pixmap, cw: u32, ch: u32, dc: &DcState, pts: &[(i32, i32)]) {
    let (Some(rgb), Some(width)) = (pen_rgb(dc), pen_width_px(dc, cw)) else {
        return;
    };
    let Some(&(fx, fy)) = pts.first() else {
        return;
    };
    let mut pb = PathBuilder::new();
    let (x0, y0) = map_point(dc, cw, ch, fx, fy);
    pb.move_to(x0, y0);
    for &(x, y) in &pts[1..] {
        let (px, py) = map_point(dc, cw, ch, x, y);
        pb.line_to(px, py);
    }
    if let Some(path) = pb.finish() {
        let paint = solid_paint(rgb);
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

/// `META_LINETO`: a single open segment from the DC's current position.
fn stroke_line(pm: &mut Pixmap, cw: u32, ch: u32, dc: &DcState, from: (i32, i32), to: (i32, i32)) {
    stroke_polyline(pm, cw, ch, dc, &[from, to]);
}

fn push_object(objects: &mut Vec<Option<GdiObject>>, obj: GdiObject) {
    if let Some(slot) = objects.iter_mut().find(|s| s.is_none()) {
        *slot = Some(obj);
    } else {
        objects.push(Some(obj));
    }
}

/// A palette-relative `COLORREF` (top byte nonzero: `0x01` =
/// `PALETTEINDEX`, `0x02` = `PALETTERGB`) returns `None` -- this module's
/// own doc comment explains why that bails rather than approximates. A
/// plain `0x00BBGGRR` triple returns its `(R, G, B)` bytes.
fn colorref_to_rgb(v: u32) -> Option<[u8; 3]> {
    if v >> 24 != 0 {
        return None;
    }
    Some([(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8])
}

/// Lazily allocates [`decode_wmf`]'s one output canvas on the first
/// drawing record, sized from whichever `window_ext` is active at that
/// moment (module doc comment's own "Coordinate mapping" section);
/// returns the existing canvas unchanged on every later call regardless of
/// its argument. `None` if no window extent has ever been established
/// (`dc.has_window`, checked by the caller before this is reached) or the
/// extent is degenerate.
fn ensure_canvas<'a>(
    canvas: &'a mut Option<Pixmap>,
    canvas_w: &mut u32,
    canvas_h: &mut u32,
    window_ext: (i32, i32),
) -> Option<&'a mut Pixmap> {
    if canvas.is_none() {
        let (w, h) = canvas_dims(window_ext)?;
        *canvas = Some(Pixmap::new(w, h)?);
        *canvas_w = w;
        *canvas_h = h;
    }
    canvas.as_mut()
}

/// Decode a WMF byte stream into a fully-rasterized [`ImagePaint`], per
/// this module's own record-opcode allowlist -- `None` on anything that
/// allowlist does not cover (REL-REQ-5: never a partial result, never a
/// guess). See the module doc comment for the full allowlist, the
/// coordinate-mapping account, and the explicit list of what this
/// function never attempts.
///
/// Independently re-validates the container signature (the Aldus
/// Placeable magic, or a bare `METAHEADER` with `mtType` 1/2 and
/// `mtHeaderSize` 9) rather than trusting a prior
/// [`crate::placeholder::sniff_metafile`] call -- the same "each decoder
/// is independently callable, no shared pre-sniff" posture
/// [`crate::image::decode_png`]/[`decode_jpeg`](crate::image::decode_jpeg)/
/// [`decode_gif`](crate::image::decode_gif) already establish.
#[must_use]
pub fn decode_wmf(bytes: &[u8]) -> Option<ImagePaint> {
    let mut cur = WmfCursor::new(bytes);
    if bytes.len() >= 4 && bytes[0..4] == WMF_PLACEABLE_MAGIC_LE {
        cur.take(PLACEABLE_HEADER_LEN)?;
    }
    let mt_type = cur.u16_le()?;
    let mt_header_size = cur.u16_le()?;
    let _mt_version = cur.u16_le()?;
    let _mt_size = cur.u32_le()?;
    let _mt_no_objects = cur.u16_le()?;
    let _mt_max_record = cur.u32_le()?;
    let _mt_no_parameters = cur.u16_le()?;
    if mt_header_size != META_HEADER_SIZE_WORDS || (mt_type != 1 && mt_type != 2) {
        return None;
    }

    let mut dc = DcState::default();
    let mut dc_stack: Vec<DcState> = Vec::new();
    let mut objects: Vec<Option<GdiObject>> = Vec::new();
    let mut canvas: Option<Pixmap> = None;
    let mut canvas_w = 0u32;
    let mut canvas_h = 0u32;

    loop {
        let record_start = cur.pos;
        let rd_size = cur.u32_le()?;
        if rd_size < 3 {
            return None;
        }
        let rd_function = cur.u16_le()?;
        let record_len = (rd_size as usize).checked_mul(2)?;
        let record_end = record_start.checked_add(record_len)?;
        if record_end > bytes.len() || cur.pos > record_end {
            return None;
        }
        let params = &bytes[cur.pos..record_end];

        match rd_function {
            META_EOF => break,
            0x001E => dc_stack.push(dc), // META_SAVEDC
            0x0127 => {
                // META_RESTOREDC: only the "-1, most recent" form.
                let n = WmfCursor::new(params).i16_le()?;
                if n != -1 {
                    return None;
                }
                dc = dc_stack.pop()?;
            }
            0x020B => {
                // META_SETWINDOWORG: params are (Y, X), MS-WMF's own
                // documented order for this record (reversed relative to
                // the natural x,y reading -- verified against the spec,
                // not assumed; see the module doc comment).
                let mut pc = WmfCursor::new(params);
                let y = pc.i16_le()?;
                let x = pc.i16_le()?;
                dc.window_org = (i32::from(x), i32::from(y));
            }
            0x020C => {
                // META_SETWINDOWEXT: same (Y, X) order as SETWINDOWORG.
                let mut pc = WmfCursor::new(params);
                let y = pc.i16_le()?;
                let x = pc.i16_le()?;
                if x == 0 || y == 0 {
                    return None;
                }
                dc.window_ext = (i32::from(x), i32::from(y));
                dc.has_window = true;
            }
            0x0103 => {
                // META_SETMAPMODE: parsed, value intentionally unused --
                // see the module doc comment.
                WmfCursor::new(params).u16_le()?;
            }
            0x0106 => {
                // META_SETPOLYFILLMODE
                let mode = WmfCursor::new(params).u16_le()?;
                if mode != POLYFILLMODE_ALTERNATE && mode != POLYFILLMODE_WINDING {
                    return None;
                }
                dc.poly_fill_mode = mode;
            }
            0x0104 => {
                // META_SETROP2
                let rop2 = WmfCursor::new(params).u16_le()?;
                if rop2 != R2_COPYPEN {
                    return None;
                }
                dc.rop2 = rop2;
            }
            0x0626 => {} // META_ESCAPE: unconditionally ignored.
            0x0214 => {
                // META_MOVETO: (Y, X) order, same as the window setters.
                let mut pc = WmfCursor::new(params);
                let y = pc.i16_le()?;
                let x = pc.i16_le()?;
                dc.current_pos = (i32::from(x), i32::from(y));
            }
            0x0213 => {
                // META_LINETO: (Y, X) order.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let y = pc.i16_le()?;
                let x = pc.i16_le()?;
                let to = (i32::from(x), i32::from(y));
                let pm = ensure_canvas(&mut canvas, &mut canvas_w, &mut canvas_h, dc.window_ext)?;
                stroke_line(pm, canvas_w, canvas_h, &dc, dc.current_pos, to);
                dc.current_pos = to;
            }
            0x041B | 0x0418 => {
                // META_RECTANGLE / META_ELLIPSE: both (Bottom, Right, Top,
                // Left) order -- verified against the spec, see the
                // module doc comment.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let bottom = pc.i16_le()?;
                let right = pc.i16_le()?;
                let top = pc.i16_le()?;
                let left = pc.i16_le()?;
                let ellipse = rd_function == 0x0418;
                let pm = ensure_canvas(&mut canvas, &mut canvas_w, &mut canvas_h, dc.window_ext)?;
                if let Some(rect) = box_rect(
                    &dc,
                    canvas_w,
                    canvas_h,
                    i32::from(left),
                    i32::from(top),
                    i32::from(right),
                    i32::from(bottom),
                ) {
                    paint_box(pm, canvas_w, &dc, rect, ellipse);
                }
            }
            0x0324 => {
                // META_POLYGON
                if !dc.has_window {
                    return None;
                }
                let pts = read_point_list(params)?;
                if pts.len() < 2 {
                    return None;
                }
                let pm = ensure_canvas(&mut canvas, &mut canvas_w, &mut canvas_h, dc.window_ext)?;
                paint_polygon(pm, canvas_w, canvas_h, &dc, std::slice::from_ref(&pts));
            }
            0x0325 => {
                // META_POLYLINE
                if !dc.has_window {
                    return None;
                }
                let pts = read_point_list(params)?;
                if pts.len() < 2 {
                    return None;
                }
                let pm = ensure_canvas(&mut canvas, &mut canvas_w, &mut canvas_h, dc.window_ext)?;
                stroke_polyline(pm, canvas_w, canvas_h, &dc, &pts);
            }
            0x0538 => {
                // META_POLYPOLYGON.
                //
                // **Corrected opcode.** This arm previously matched
                // `0x0521`, which is `META_TEXTOUT`, not
                // `META_POLYPOLYGON` (MS-WMF 2.3.3: `META_TEXTOUT =
                // 0x0521`, `META_POLYPOLYGON = 0x0538`). The effect was
                // that a real `META_TEXTOUT` had its parameters --
                // `StringLength: i16`, the string bytes, then `YStart`,
                // `XStart` -- fed to `read_poly_polygon` as a polygon
                // count and point list. Usually that fails to validate
                // and the file declines, which is correct by accident;
                // but a string whose bytes happen to validate as a point
                // list would have painted **garbage polygons**, which is
                // exactly the confidently-wrong output this module's
                // all-or-nothing contract exists to prevent.
                //
                // It also contradicted this module's own documented
                // contract, which states that any `TEXTOUT`/`EXTTEXTOUT`
                // record bails. With the opcode corrected, `0x0521` now
                // falls through to the `_ => return None` arm and does
                // exactly that.
                //
                // Latent, not observed: scanned every `.wmf` in
                // `Test_Examples` -- `0x0521` occurs 0 times and `0x0538`
                // 0 times -- which is why it survived. Pinned by
                // `text_out_declines_and_is_not_parsed_as_polypolygon`.
                if !dc.has_window {
                    return None;
                }
                let subpaths = read_poly_polygon(params)?;
                let pm = ensure_canvas(&mut canvas, &mut canvas_w, &mut canvas_h, dc.window_ext)?;
                paint_polygon(pm, canvas_w, canvas_h, &dc, &subpaths);
            }
            0x02FA => {
                // META_CREATEPENINDIRECT
                let mut pc = WmfCursor::new(params);
                let style = pc.u16_le()?;
                let width_x = pc.i16_le()?;
                let _width_y = pc.i16_le()?;
                let colorref = pc.u32_le()?;
                let pen = if style == PS_SOLID {
                    let rgb = colorref_to_rgb(colorref)?;
                    PenState::Solid {
                        hairline: width_x == 0,
                        width_logical: i32::from(width_x).abs(),
                        rgb,
                    }
                } else if style == PS_NULL {
                    PenState::Null
                } else {
                    return None;
                };
                push_object(&mut objects, GdiObject::Pen(pen));
            }
            0x02FC => {
                // META_CREATEBRUSHINDIRECT
                let mut pc = WmfCursor::new(params);
                let style = pc.u16_le()?;
                let colorref = pc.u32_le()?;
                let _hatch = pc.u16_le()?;
                let brush = if style == BS_SOLID {
                    let rgb = colorref_to_rgb(colorref)?;
                    BrushState::Solid { rgb }
                } else if style == BS_NULL {
                    BrushState::Null
                } else {
                    return None;
                };
                push_object(&mut objects, GdiObject::Brush(brush));
            }
            0x012D => {
                // META_SELECTOBJECT
                let idx = usize::from(WmfCursor::new(params).u16_le()?);
                match objects.get(idx) {
                    Some(Some(GdiObject::Pen(p))) => dc.pen = *p,
                    Some(Some(GdiObject::Brush(b))) => dc.brush = *b,
                    _ => return None,
                }
            }
            0x01F0 => {
                // META_DELETEOBJECT
                let idx = usize::from(WmfCursor::new(params).u16_le()?);
                let slot = objects.get_mut(idx)?;
                if slot.is_none() {
                    return None;
                }
                *slot = None;
            }
            _ => return None,
        }

        cur.pos = record_end;
    }

    let pixmap = canvas?;
    Some(ImagePaint {
        width: canvas_w,
        height: canvas_h,
        premultiplied_rgba: pixmap.data().to_vec(),
        crop: ImageCrop::NONE,
        tile_px: None,
    })
}

/// Reads a `NumberOfPoints: i16` count followed by that many `PointS`
/// (x, y) pairs, **normal** field order (unlike the scalar window/move/
/// line setters above -- MS-WMF's own `PointS` object is a plain
/// `{x: i16, y: i16}` struct, verified against the spec; see the module
/// doc comment). Shared by `META_POLYGON`/`META_POLYLINE`.
///
/// **MEDIA-REQ-4(e) resource ceiling**: `n`'s own declared byte cost is
/// checked against `params.len()` (the record's own already-bounded
/// length, itself checked against the real remaining file bytes by
/// [`decode_wmf`]'s own record-framing loop before this function is ever
/// called) *before* `Vec::with_capacity` -- a malformed record cannot
/// claim a point count its own bytes do not actually back, so this can
/// never be tricked into a large upfront allocation that the subsequent
/// per-point reads would then immediately fail out of anyway (the same
/// "check the header before allocating the expensive buffer" discipline
/// [`crate::image::decode_png`]/[`decode_gif`](crate::image::decode_gif)
/// already establish for their own formats).
fn read_point_list(params: &[u8]) -> Option<Vec<(i32, i32)>> {
    let mut pc = WmfCursor::new(params);
    let n = pc.i16_le()?;
    if n < 0 {
        return None;
    }
    let n = n as usize;
    if 2 + n.checked_mul(4)? > params.len() {
        return None;
    }
    let mut pts = Vec::with_capacity(n);
    for _ in 0..n {
        let x = pc.i16_le()?;
        let y = pc.i16_le()?;
        pts.push((i32::from(x), i32::from(y)));
    }
    Some(pts)
}

/// `META_POLYPOLYGON`: `NumberOfPolygons: u16`, then that many `i16`
/// per-polygon point counts, then each polygon's own `PointS` array in
/// turn (MS-WMF 2.3.3.16) -- every sub-polygon must have at least 2
/// points, matching [`META_POLYGON`]'s own floor. Same upfront byte-cost
/// validation as [`read_point_list`], applied twice (once for the count
/// array, once for the total point payload) -- see that function's own
/// doc comment for why this ordering matters: `n_polys` alone bounds a
/// `Vec<usize>` of counts trivially (max 65,535 entries), but the *total*
/// declared point payload across every sub-polygon is what could
/// otherwise be driven arbitrarily large by a hostile file before any
/// individual per-point read had a chance to fail.
fn read_poly_polygon(params: &[u8]) -> Option<Vec<Vec<(i32, i32)>>> {
    let mut pc = WmfCursor::new(params);
    let n_polys = pc.u16_le()?;
    if n_polys == 0 {
        return None;
    }
    if 2 + usize::from(n_polys).checked_mul(2)? > params.len() {
        return None;
    }
    let mut counts = Vec::with_capacity(usize::from(n_polys));
    let mut total_points: usize = 0;
    for _ in 0..n_polys {
        let c = pc.i16_le()?;
        if c < 2 {
            return None;
        }
        total_points = total_points.checked_add(c as usize)?;
        counts.push(c as usize);
    }
    let counts_bytes = 2 + usize::from(n_polys) * 2;
    if counts_bytes + total_points.checked_mul(4)? > params.len() {
        return None;
    }
    let mut subpaths = Vec::with_capacity(usize::from(n_polys));
    for c in counts {
        let mut pts = Vec::with_capacity(c);
        for _ in 0..c {
            let x = pc.i16_le()?;
            let y = pc.i16_le()?;
            pts.push((i32::from(x), i32::from(y)));
        }
        subpaths.push(pts);
    }
    Some(subpaths)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Builds a minimal, hand-shaped **bare** (non-placeable) WMF: a
    /// `METAHEADER` + `SETWINDOWORG`(0,0) + `SETWINDOWEXT`(100,100) +
    /// `CREATEBRUSHINDIRECT`(solid, given RGB) + `SELECTOBJECT` +
    /// `CREATEPENINDIRECT`(`PS_NULL`) + `SELECTOBJECT` +
    /// `META_RECTANGLE`(10,10,90,90) + `META_EOF`. `mtSize`/`mtNoObjects`/
    /// `mtMaxRecord` are filled with real, self-consistent values (not
    /// placeholder zeros), matching this crate's own established
    /// `build_minimal_emf` precedent in `crate::placeholder`'s test
    /// module.
    fn build_solid_rect_wmf(rgb: [u8; 3]) -> Vec<u8> {
        let mut recs: Vec<Vec<u8>> = Vec::new();
        recs.push(record(0x020B, &pack_i16_pair(0, 0))); // SETWINDOWORG (Y,X)
        recs.push(record(0x020C, &pack_i16_pair(100, 100))); // SETWINDOWEXT (Y,X)
        recs.push(record(0x02FC, &pack_brush(0, rgb, 0))); // CREATEBRUSHINDIRECT solid
        recs.push(record(0x012D, &(0u16).to_le_bytes())); // SELECTOBJECT idx 0 (brush)
        recs.push(record(0x02FA, &pack_pen(5, 0, [0, 0, 0]))); // CREATEPENINDIRECT PS_NULL
        recs.push(record(0x012D, &(1u16).to_le_bytes())); // SELECTOBJECT idx 1 (pen)
        recs.push(record(
            0x041B,
            &pack_i16_quad(90, 90, 10, 10), // Bottom,Right,Top,Left
        ));
        recs.push(record(0x0000, &[])); // META_EOF

        let mut body = Vec::new();
        for r in &recs {
            body.extend_from_slice(r);
        }
        let mt_size_words = (18 + body.len()) / 2;

        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes()); // mtType = memory metafile
        out.extend_from_slice(&9u16.to_le_bytes()); // mtHeaderSize
        out.extend_from_slice(&0x0300u16.to_le_bytes()); // mtVersion
        out.extend_from_slice(&(mt_size_words as u32).to_le_bytes()); // mtSize
        out.extend_from_slice(&2u16.to_le_bytes()); // mtNoObjects
        out.extend_from_slice(&8u32.to_le_bytes()); // mtMaxRecord (words, largest single record)
        out.extend_from_slice(&0u16.to_le_bytes()); // mtNoParameters
        out.extend_from_slice(&body);
        out
    }

    fn record(function: u16, params: &[u8]) -> Vec<u8> {
        let size_words = (6 + params.len()) / 2;
        let mut out = Vec::new();
        out.extend_from_slice(&(size_words as u32).to_le_bytes());
        out.extend_from_slice(&function.to_le_bytes());
        out.extend_from_slice(params);
        out
    }

    fn pack_i16_pair(a: i16, b: i16) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&a.to_le_bytes());
        v.extend_from_slice(&b.to_le_bytes());
        v
    }

    fn pack_i16_quad(a: i16, b: i16, c: i16, d: i16) -> Vec<u8> {
        let mut v = Vec::new();
        for x in [a, b, c, d] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    fn pack_brush(style: u16, rgb: [u8; 3], hatch: u16) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&style.to_le_bytes());
        let colorref = u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16);
        v.extend_from_slice(&colorref.to_le_bytes());
        v.extend_from_slice(&hatch.to_le_bytes());
        v
    }

    fn pack_pen(style: u16, width_x: i16, rgb: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&style.to_le_bytes());
        v.extend_from_slice(&width_x.to_le_bytes());
        v.extend_from_slice(&0i16.to_le_bytes()); // width_y, unused
        let colorref = u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16);
        v.extend_from_slice(&colorref.to_le_bytes());
        v
    }

    #[test]
    fn decodes_a_solid_rectangle_and_paints_its_own_brush_color_in_the_interior() {
        let wmf = build_solid_rect_wmf([200, 40, 40]);
        let img = decode_wmf(&wmf).expect("a well-formed rect WMF must decode");
        assert!(img.width > 0 && img.height > 0);
        let cx = (img.width / 2) as usize;
        let cy = (img.height / 2) as usize;
        let i = (cy * img.width as usize + cx) * 4;
        // Center of the rectangle: opaque, and recognizably the brush's
        // own red-dominant color (premultiplied at alpha 255 == straight).
        assert_eq!(img.premultiplied_rgba[i + 3], 255, "must be fully opaque");
        assert!(
            img.premultiplied_rgba[i] > img.premultiplied_rgba[i + 1] + 50,
            "red channel must dominate green at the rectangle's own center: got {:?}",
            &img.premultiplied_rgba[i..i + 4]
        );
    }

    #[test]
    fn a_corner_outside_the_rectangle_stays_transparent() {
        let wmf = build_solid_rect_wmf([200, 40, 40]);
        let img = decode_wmf(&wmf).expect("must decode");
        // (0,0) in raster space is logical (0,0), outside the rect's own
        // logical [10,90] box on both axes -- never painted.
        assert_eq!(img.premultiplied_rgba[3], 0, "top-left corner must stay transparent");
    }

    #[test]
    fn decoding_the_same_bytes_three_times_is_byte_identical() {
        let wmf = build_solid_rect_wmf([10, 200, 90]);
        let a = decode_wmf(&wmf).unwrap();
        let b = decode_wmf(&wmf).unwrap();
        let c = decode_wmf(&wmf).unwrap();
        assert_eq!(a.premultiplied_rgba, b.premultiplied_rgba);
        assert_eq!(b.premultiplied_rgba, c.premultiplied_rgba);
        assert_eq!(a.width, b.width);
        assert_eq!(a.height, b.height);
    }

    #[test]
    fn bails_on_a_hatched_brush_style_rather_than_guessing() {
        let mut recs: Vec<Vec<u8>> = Vec::new();
        recs.push(record(0x020B, &pack_i16_pair(0, 0)));
        recs.push(record(0x020C, &pack_i16_pair(100, 100)));
        recs.push(record(0x02FC, &pack_brush(2, [0, 0, 0], 0))); // BS_HATCHED
        recs.push(record(0x0000, &[]));
        let mut body = Vec::new();
        for r in &recs {
            body.extend_from_slice(r);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&(((18 + body.len()) / 2) as u32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&body);
        assert_eq!(decode_wmf(&out), None, "a hatch brush style must bail, not approximate");
    }

    /// `META_TEXTOUT` (`0x0521`) must **decline**, which this module's
    /// own contract has always claimed and the dispatch table did not
    /// deliver: that opcode was matched as `META_POLYPOLYGON` (really
    /// `0x0538`) and its parameters fed to `read_poly_polygon`.
    ///
    /// The payload here is chosen so the misparse would have *succeeded*
    /// rather than failed safely — `StringLength = 2` reads as "2
    /// polygons", followed by bytes that form a valid per-polygon count
    /// list and point list. Under the old dispatch this painted real
    /// polygons from string bytes; it must now return `None`.
    #[test]
    fn text_out_declines_and_is_not_parsed_as_polypolygon() {
        let mut params = Vec::new();
        params.extend_from_slice(&2i16.to_le_bytes()); // StringLength / "polygon count"
        params.extend_from_slice(&3i16.to_le_bytes()); // would-be points in poly 1
        params.extend_from_slice(&3i16.to_le_bytes()); // would-be points in poly 2
        for v in [10i16, 10, 80, 10, 80, 80, 20, 20, 60, 20, 60, 60] {
            params.extend_from_slice(&v.to_le_bytes());
        }
        let mut recs: Vec<Vec<u8>> = Vec::new();
        recs.push(record(0x020B, &pack_i16_pair(0, 0)));
        recs.push(record(0x020C, &pack_i16_pair(100, 100)));
        recs.push(record(0x02FC, &pack_brush(0, [10, 10, 10], 0)));
        recs.push(record(0x012D, &(0u16).to_le_bytes()));
        recs.push(record(0x0521, &params)); // META_TEXTOUT
        recs.push(record(0x0000, &[]));
        let mut body = Vec::new();
        for r in &recs {
            body.extend_from_slice(r);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&(((18 + body.len()) / 2) as u32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&body);
        assert!(
            decode_wmf(&out).is_none(),
            "META_TEXTOUT must decline, not be misparsed as META_POLYPOLYGON"
        );
    }

    #[test]
    fn bails_on_a_text_record_rather_than_rendering_a_partial_canvas() {
        let mut recs: Vec<Vec<u8>> = Vec::new();
        recs.push(record(0x020B, &pack_i16_pair(0, 0)));
        recs.push(record(0x020C, &pack_i16_pair(100, 100)));
        recs.push(record(0x02FC, &pack_brush(0, [10, 10, 10], 0)));
        recs.push(record(0x012D, &(0u16).to_le_bytes()));
        recs.push(record(0x041B, &pack_i16_quad(90, 90, 10, 10))); // a real rect first
        recs.push(record(0x0A32, &[0u8; 8])); // META_EXTTEXTOUT, unsupported
        recs.push(record(0x0000, &[]));
        let mut body = Vec::new();
        for r in &recs {
            body.extend_from_slice(r);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&(((18 + body.len()) / 2) as u32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&body);
        assert_eq!(
            decode_wmf(&out),
            None,
            "even though a real rectangle was already painted, a later unsupported record \
             must still discard the whole decode -- never a partial canvas"
        );
    }

    #[test]
    fn object_table_reuses_the_lowest_freed_index_per_gdi_semantics() {
        // Create pen(0), brush(1); delete pen(0); create a second brush,
        // which per GDI's documented "smallest free index" rule must land
        // back at index 0, not index 2.
        let mut recs: Vec<Vec<u8>> = Vec::new();
        recs.push(record(0x020B, &pack_i16_pair(0, 0)));
        recs.push(record(0x020C, &pack_i16_pair(100, 100)));
        recs.push(record(0x02FA, &pack_pen(5, 0, [0, 0, 0]))); // idx 0: pen
        recs.push(record(0x02FC, &pack_brush(0, [1, 2, 3], 0))); // idx 1: brush A
        recs.push(record(0x01F0, &(0u16).to_le_bytes())); // delete idx 0
        recs.push(record(0x02FC, &pack_brush(0, [200, 100, 50], 0))); // must land at idx 0
        recs.push(record(0x012D, &(0u16).to_le_bytes())); // select idx 0 -- must be the NEW brush
        recs.push(record(0x041B, &pack_i16_quad(90, 90, 10, 10)));
        recs.push(record(0x0000, &[]));
        let mut body = Vec::new();
        for r in &recs {
            body.extend_from_slice(r);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&(((18 + body.len()) / 2) as u32).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&body);
        let img = decode_wmf(&out).expect("must decode");
        let cx = (img.width / 2) as usize;
        let cy = (img.height / 2) as usize;
        let i = (cy * img.width as usize + cx) * 4;
        // The reused-slot brush is (200,100,50) -- red channel clearly
        // dominant, distinguishing it from brush A's (1,2,3).
        assert!(img.premultiplied_rgba[i] > 150, "must have painted the reused-index brush");
    }

    #[test]
    fn negative_window_extent_flips_the_y_axis_without_special_casing() {
        // Same rectangle, but window_ext.y authored negative (a Y-up
        // logical space) -- the rectangle's logical y in [10,90] must
        // still land inside the raster canvas, not vanish or invert into
        // an empty region, per the module doc comment's own affine-
        // formula account (no special-casing needed).
        let mut recs: Vec<Vec<u8>> = Vec::new();
        recs.push(record(0x020B, &pack_i16_pair(100, 0))); // org: Y=100,X=0 -> org=(0,100)
        recs.push(record(0x020C, &pack_i16_pair(-100, 100))); // ext: Y=-100,X=100 -> ext=(100,-100)
        recs.push(record(0x02FC, &pack_brush(0, [30, 30, 220], 0)));
        recs.push(record(0x012D, &(0u16).to_le_bytes()));
        recs.push(record(0x041B, &pack_i16_quad(90, 90, 10, 10)));
        recs.push(record(0x0000, &[]));
        let mut body = Vec::new();
        for r in &recs {
            body.extend_from_slice(r);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&(((18 + body.len()) / 2) as u32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&body);
        let img = decode_wmf(&out).expect("a negative window extent must still decode");
        let cx = (img.width / 2) as usize;
        let cy = (img.height / 2) as usize;
        let i = (cy * img.width as usize + cx) * 4;
        assert_eq!(img.premultiplied_rgba[i + 3], 255, "center must be painted, not empty");
        assert!(img.premultiplied_rgba[i + 2] > 150, "must be the blue brush, not transparent");
    }

    #[test]
    fn rejects_a_real_png_signature() {
        let png_sig: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(decode_wmf(png_sig), None);
    }

    #[test]
    fn rejects_empty_and_truncated_input() {
        assert_eq!(decode_wmf(&[]), None);
        assert_eq!(decode_wmf(&[1, 0, 9, 0]), None);
    }
}
