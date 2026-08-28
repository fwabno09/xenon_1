//! A narrow, disclosed-subset **real decoder** for EMF (Enhanced
//! Metafile, MS-EMF), the sibling of [`crate::wmf::decode_wmf`] for the
//! other legacy Windows metafile container. It promotes EMF specifically
//! past SPEC-17 MEDIA-REQ-1's "not decoded, hatch placeholder" posture
//! ([`crate::placeholder::sniff_metafile`]/[`crate::placeholder::
//! metafile_placeholder`]) toward MEDIA-REQ-5's "subset-rasterization of
//! the actual metafile record stream", for a bounded, real GDI
//! record-opcode subset.
//!
//! # Why a second module rather than an arm of `wmf.rs`
//!
//! EMF is not "WMF with bigger integers". Its records are
//! `{Type: u32, Size: u32, ..}` rather than `{Size: u32, Function: u16,
//! ..}`, its opcode numbering is a completely different enumeration
//! (`EMR_POLYGON16` is 86 where `META_POLYGON` is `0x0324`), it has a
//! world transform WMF has no concept of, and its coordinate mapping runs
//! through a header rectangle pair (`rclFrame`/`rclBounds`) rather than
//! through `META_SETWINDOWORG`/`EXT` records. Sharing one dispatcher
//! between the two would mean a table of opcodes whose meaning depends on
//! which container it came from -- exactly the misreading that produced
//! `wmf.rs`'s own `0x0521` bug (dispatched as `META_POLYPOLYGON` where
//! MS-WMF defines `META_TEXTOUT`). The two modules deliberately stay
//! separate and each owns its own opcode table.
//!
//! # Scope, stated plainly (REL-REQ-5: disclose exactly, never imply more)
//!
//! [`decode_emf`] interprets a **fixed allowlist** of EMF record types.
//! On any record type, parameter value, or malformed byte layout outside
//! that allowlist it abandons the whole decode and returns `None` --
//! **never a partial canvas**. This is `wmf.rs`'s own all-or-nothing
//! contract, applied to a different opcode space, and for the same
//! reason: misreading a record produces convincing garbage rather than an
//! obvious failure.
//!
//! **Records that paint** (the ink-producing set):
//!
//! | Record | Role |
//! |---|---|
//! | `EMR_POLYGON16` (86) | one closed contour: brush fill, then pen outline |
//! | `EMR_POLYPOLYGON16` (91) | many closed contours filled as **one** path under the current poly-fill mode (GDI's own `PolyPolygon` semantics), then each contour outlined |
//! | `EMR_POLYLINE16` (87) | one open contour, pen only |
//! | `EMR_POLYPOLYLINE16` (90) | many open contours, pen only |
//! | `EMR_LINETO` (54) | one segment from the current position to the record's point, pen only, then the current position moves there |
//!
//! **Records that only change device-context state** the painting
//! records above consult:
//!
//! | Record | Role |
//! |---|---|
//! | `EMR_HEADER` (1) | `rclFrame` + `Device`/`Millimeters` -> the one raster canvas (see "Coordinate mapping") |
//! | `EMR_EOF` (14) | terminates a successful decode |
//! | `EMR_SAVEDC` (33) / `EMR_RESTOREDC` (34) | DC state stack. `RESTOREDC` only for the `-1` "most recent" form; positive/other relative forms bail |
//! | `EMR_SETWORLDTRANSFORM` (35) | replaces the world transform |
//! | `EMR_MODIFYWORLDTRANSFORM` (36) | `MWT_IDENTITY`/`LEFTMULTIPLY`/`RIGHTMULTIPLY`/`SET` |
//! | `EMR_SELECTOBJECT` (37) | object table, including the GDI stock-object handles (`0x8000_0000`+) |
//! | `EMR_DELETEOBJECT` (40) | frees an object-table slot |
//! | `EMR_CREATEBRUSHINDIRECT` (39) | `BS_SOLID`/`BS_NULL` only -- hatch/pattern/DIB brushes bail |
//! | `EMR_EXTCREATEPEN` (95) | `PS_SOLID`/`PS_NULL`, `BS_SOLID` pen brush, no style entries, no DIB payload. Dashed styles, pattern pens and DIB pens all bail |
//! | `EMR_CREATEPEN` (38) | the older `LogPen` pen: `PS_SOLID`/`PS_NULL` only, and every bit outside `PS_STYLE_MASK` must be clear (`CreatePen` has no cosmetic/geometric, end-cap or join bits to set). Width `0` is GDI's documented "one device pixel regardless of the transformation"; any other width is logical units and scales |
//! | `EMR_EXTCREATEFONTINDIRECTW` (82) | **occupies its object-table slot and nothing else** (see "Text", below) |
//! | `EMR_SETPOLYFILLMODE` (19) | `ALTERNATE`(1)/`WINDING`(2) |
//! | `EMR_MOVETOEX` (27) | current position |
//! | `EMR_EXTSELECTCLIPRGN` (75) | `RGN_COPY` of a region holding **zero or one** rectangle. Multi-rect regions and the combining modes (`AND`/`OR`/`XOR`/`DIFF`) bail |
//! | `EMR_INTERSECTCLIPRECT` (30) | intersects the clip with one rectangle. The rectangle is in **logical** units, so it maps through the world transform — and bails under a rotating or shearing one, whose image is not a rectangle this single-rect clip could represent |
//! | `EMR_SETMETARGN` (28) | folds the current clip into the meta region and clears the clip -- MS-EMF's own wording, not an approximation |
//!
//! **Parsed, validated, and painting nothing** -- state no painting
//! record here ever consults. Each is still *validated*, so "we ignored
//! it" never quietly becomes "we misread it":
//!
//! | Record | Why ignoring it is lossless |
//! |---|---|
//! | `EMR_SETBKMODE` (18) | `TRANSPARENT`/`OPAQUE` only. Background mode applies to text backgrounds and hatch-brush gaps; this module paints neither |
//! | `EMR_SETBKCOLOR` (25), `EMR_SETTEXTCOLOR` (24), `EMR_SETTEXTALIGN` (22) | text/hatch-only state, and no record here paints text |
//! | `EMR_SETROP2` (20) | `R2_COPYPEN`(13), GDI's own default, **only**. Every other binary raster op bails rather than silently painting as a plain copy |
//! | `EMR_SETSTRETCHBLTMODE` (21) | in-range enum only; consumed solely by the bitmap records this module does not paint |
//! | `EMR_SETLAYOUT` (115) | `LAYOUT_LTR`(0) only. `LAYOUT_RTL` mirrors the entire coordinate space -- honoring it silently is unthinkable, so it bails |
//! | `EMR_SETMITERLIMIT` (58) | miter limit; every pen this module accepts is stroked with `tiny-skia`'s own default limit, and no corpus pen uses a miter join at a sharp enough angle for the difference to be expressible |
//! | `EMR_SETICMMODE` (98) | colour-management mode; this module has no colour management to switch |
//! | `EMR_SETBRUSHORGEX` (13) | brush origin, which only affects pattern/hatch brushes -- and those bail at creation |
//! | `EMR_SETWINDOWEXTEX` (9) / `EMR_SETWINDOWORGEX` (10) | validated and ignored: with no `EMR_SETMAPMODE` in the stream the map mode stays `MM_TEXT`, in which GDI forces the window/viewport mapping to 1:1 and these values have no effect. **`EMR_SETMAPMODE` (17) is not in the allowlist and bails**, so this reasoning can never be silently invalidated by a later record |
//! | `EMR_COMMENT` (70) | application-private or public comment data. MS-EMF's own documented behavior for a playback device is to ignore it (see "Dual EMF/EMF+", below) |
//!
//! # Coordinate mapping
//!
//! The one raster canvas represents the header's **`rclFrame`**, its
//! `.01mm` extent converted to device units by the header's own
//! `Device`/`Millimeters` pixel-per-millimetre ratio. Logical coordinates
//! reach that canvas through the world transform alone: with the map mode
//! left at `MM_TEXT` (see the `EMR_SETMAPMODE` note above) page units and
//! device units coincide, so world-transformed logical units *are* canvas
//! pixels, one for one.
//!
//! `rclBounds` -- the tight device-unit bounding box of the ink -- is
//! deliberately **not** used for this. It describes where the ink landed,
//! not the picture rectangle a consumer stretches into a destination; a
//! metafile whose drawing does not reach its own frame edges would be
//! silently zoomed by mapping through `rclBounds`. This choice is
//! measured, not assumed: against PowerPoint's own COM-automation render
//! of `Test_Examples/pptx/poi_bug54570.pptx`, the frame mapping places
//! that chart's outer border box within one pixel on all four sides,
//! where the `rclBounds` mapping is off by three to four.
//!
//! # Text, and the bounded "omitted ink" exception
//!
//! Two record types here produce ink this module does not reproduce:
//! `EMR_EXTTEXTOUTW` (84) and `EMR_STRETCHDIBITS` (81). They may be
//! **skipped rather than drawn**, under the same two-sided gate
//! `crate::wmf` established, and never on a file where doing so could
//! turn "a picture is the whole content" into a blank canvas.
//!
//! `EMR_EXTTEXTOUTW` is not skipped because it is hard. Every one of its
//! inputs is present and unambiguous -- the record carries the baseline
//! origin, the UTF-16 string, and an explicit per-character advance
//! array, so no shaping or metric lookup is even required. It is skipped
//! because **this crate cannot reach a font**: ARCH-REQ-1 pins
//! `xenon-raster -> xenon-layout` as the whole outbound edge set, and the
//! bundled Carlito/Tinos/Cousine/Caladea bytes live in `xenon-core`,
//! which sits *above* this crate and depends on it. Painting text here
//! would mean either inverting that dependency or widening
//! [`decode_emf`]'s signature to carry font bytes down through
//! `crate::render`'s whole image-dispatch chain. That is a real,
//! separable follow-up, not a difficulty -- recorded here so the residual
//! is understood as an architectural boundary rather than an oversight.
//!
//! The gate, checked once at `EMR_EOF`, requires **both**:
//!
//! 1. something real was painted underneath, so a metafile whose only
//!    content is its text or its bitmaps still declines exactly as if
//!    the records had bailed on sight. **Either** of two measurements
//!    satisfies this:
//!    * some single **axis-aligned rectangular** brush fill covered at
//!      least [`MIN_PAINTED_COVERAGE`] of the frame — the full-frame
//!      white background a chart writer usually lays down first; or
//!    * the decode actually inked at least [`MIN_PAINTED_PIXELS`] of the
//!      canvas **and** inked more of it than the skipped records'
//!      declared area — the line-art case, where there is no background
//!      rectangle at all and the drawing *is* the strokes; and
//! 2. the skipped records' combined **self-declared** destination area is
//!    at most [`MAX_OMITTED_INK`] of the frame, so an EMF that is really
//!    just a wrapped bitmap declines rather than rendering as a bare
//!    coloured rectangle.
//!
//! The second satisfier in (1) counts **painted pixels**, never a
//! bounding box, for the reason
//! `a_thin_diagonal_sliver_does_not_count_as_a_painted_background`
//! pins: a single hairline whose bounding box spans the whole frame inks
//! 0.75% of it, and must not read as a background. The corpus fixture
//! that motivated the arm, `Test_Examples/pptx/
//! poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
//! slide 21's `ppt/media/image18.emf`, inks 7.06% — an MSGraph bar chart
//! drawn entirely as outlines, gridlines and bars over the consumer's own
//! background, with no filled rectangle anywhere near
//! [`MIN_PAINTED_COVERAGE`]. [`MIN_PAINTED_PIXELS`] sits between those
//! two measurements.
//!
//! Both bounds read each record's own declared `Bounds` rectangle, never
//! an estimate; a record whose `Bounds` is empty or inverted has no
//! self-declared extent to bound and **bails** rather than being guessed
//! at. `wmf.rs` credits only `META_PATBLT` toward (1); the axis-aligned
//! rectangle rule here is the same idea re-derived for a container that
//! has no `PATBLT` -- deliberately tighter than "any fill with a large
//! bounding box", which a single thin diagonal sliver would satisfy.
//!
//! Omission is always *subtractive*: it paints less, never a wrong
//! colour, so the residual is a missing label, never a fabricated one.
//!
//! # Dual EMF/EMF+ metafiles
//!
//! GDI+ writes "dual" metafiles: the drawing appears **twice**, once as
//! EMF+ records packed inside `EMR_COMMENT` payloads tagged `"EMF+"`, and
//! once as ordinary GDI records for downlevel consumers. This module is a
//! GDI-level player: it ignores the comment payloads and plays the GDI
//! stream, which is precisely the downlevel behavior that duplication
//! exists to serve. It does not parse, and makes no progress toward,
//! EMF+ itself. The corpus fixture that motivated this module
//! (`poi_bug54570.pptx`, 83 `"EMF+"` comments among 1247 records) is the
//! measured evidence that the GDI stream alone reproduces what PowerPoint
//! renders.
//!
//! # Explicitly out of scope, bails on sight
//!
//! Every record type not named above, including: all path-bracket
//! records (`BEGINPATH`/`ENDPATH`/`FILLPATH`/`STROKEPATH`/
//! `STROKEANDFILLPATH`/`SELECTCLIPPATH`/`FLATTENPATH`/`WIDENPATH`/
//! `ABORTPATH`/`CLOSEFIGURE`), every curve and arc record (`ARC`/`ARCTO`/
//! `CHORD`/`PIE`/`ELLIPSE`/`ROUNDRECT`/`ANGLEARC`/the whole `POLYBEZIER`
//! family), `EMR_RECTANGLE`, the 32-bit `POLYGON`/`POLYLINE`/
//! `POLYPOLYGON`/`POLYPOLYLINE` forms (the corpus uses only the `16`
//! variants; admitting the 32-bit forms untested would be guessing at a
//! layout nothing here exercises), every raster/DIB record other than the
//! bounded `EMR_STRETCHDIBITS` skip above (`BITBLT`/`STRETCHBLT`/
//! `MASKBLT`/`PLGBLT`/`SETDIBITSTODEVICE`/`ALPHABLEND`/`TRANSPARENTBLT`/
//! `GRADIENTFILL`), the remaining clip records (`EXCLUDECLIPRECT`/
//! `OFFSETCLIPRGN`), the region-paint records
//! (`FILLRGN`/`FRAMERGN`/`INVERTRGN`/`PAINTRGN`), `EMR_SETMAPMODE` and
//! every viewport record, the whole palette and colour-space family,
//! `EMR_CREATEMONOBRUSH`/`CREATEDIBPATTERNBRUSHPT`,
//! `EMR_EXTTEXTOUTA`, `EMR_SMALLTEXTOUT`, both `POLYTEXTOUT` forms, and
//! `EMR_SETPIXELV`.
//!
//! `EMR_BITBLT` (76) is the single, narrow exception in that list: it is
//! accepted **only** for the raster operation `0x00AA0029` -- ROP3 `D`,
//! "leave the destination alone" -- which real GDI+ writers emit as a
//! trailing no-op. Every other raster operation bails.

use crate::backend::{ImageCrop, ImagePaint};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

// ---------------------------------------------------------------------
// MS-EMF constants. Transcribed from the specification, each named at
// its use site so a wrong number is a visible wrong name rather than a
// silent magic constant.
// ---------------------------------------------------------------------

const EMR_HEADER: u32 = 1;
const EMR_SETWINDOWEXTEX: u32 = 9;
const EMR_SETWINDOWORGEX: u32 = 10;
const EMR_SETBRUSHORGEX: u32 = 13;
const EMR_EOF: u32 = 14;
const EMR_SETBKMODE: u32 = 18;
const EMR_SETPOLYFILLMODE: u32 = 19;
const EMR_SETROP2: u32 = 20;
const EMR_SETSTRETCHBLTMODE: u32 = 21;
const EMR_SETTEXTALIGN: u32 = 22;
const EMR_SETTEXTCOLOR: u32 = 24;
const EMR_SETBKCOLOR: u32 = 25;
const EMR_MOVETOEX: u32 = 27;
const EMR_SETMETARGN: u32 = 28;
const EMR_INTERSECTCLIPRECT: u32 = 30;
const EMR_SAVEDC: u32 = 33;
const EMR_RESTOREDC: u32 = 34;
const EMR_SETWORLDTRANSFORM: u32 = 35;
const EMR_MODIFYWORLDTRANSFORM: u32 = 36;
const EMR_SELECTOBJECT: u32 = 37;
const EMR_CREATEPEN: u32 = 38;
const EMR_CREATEBRUSHINDIRECT: u32 = 39;
const EMR_DELETEOBJECT: u32 = 40;
const EMR_LINETO: u32 = 54;
const EMR_SETMITERLIMIT: u32 = 58;
const EMR_COMMENT: u32 = 70;
const EMR_EXTSELECTCLIPRGN: u32 = 75;
const EMR_BITBLT: u32 = 76;
const EMR_STRETCHDIBITS: u32 = 81;
const EMR_EXTCREATEFONTINDIRECTW: u32 = 82;
const EMR_EXTTEXTOUTW: u32 = 84;
const EMR_POLYGON16: u32 = 86;
const EMR_POLYLINE16: u32 = 87;
const EMR_POLYPOLYLINE16: u32 = 90;
const EMR_POLYPOLYGON16: u32 = 91;
const EMR_EXTCREATEPEN: u32 = 95;
const EMR_SETICMMODE: u32 = 98;
const EMR_SETLAYOUT: u32 = 115;

/// `" EMF"`, the `EMR_HEADER.dSignature` field, little-endian.
const EMF_SIGNATURE: u32 = 0x464D_4520;

/// `EMR_HEADER` is at least this many bytes (through `szlMillimeters`),
/// which is the whole prefix this module reads.
const MIN_HEADER_SIZE: usize = 88;

const MWT_IDENTITY: u32 = 1;
const MWT_LEFTMULTIPLY: u32 = 2;
const MWT_RIGHTMULTIPLY: u32 = 3;
const MWT_SET: u32 = 4;

const RGN_COPY: u32 = 5;

const POLYFILL_ALTERNATE: u32 = 1;
const POLYFILL_WINDING: u32 = 2;

const R2_COPYPEN: u32 = 13;
const LAYOUT_LTR: u32 = 0;
const BKMODE_TRANSPARENT: u32 = 1;
const BKMODE_OPAQUE: u32 = 2;

/// ROP3 `0x00AA0029` is the boolean expression `D` -- "the destination
/// unchanged". The one raster operation [`decode_emf`] accepts on
/// `EMR_BITBLT`, because painting nothing is exactly right.
const ROP3_DEST_ONLY: u32 = 0x00AA_0029;

const BS_SOLID: u32 = 0;
const BS_NULL: u32 = 1;

const PS_STYLE_MASK: u32 = 0x0000_000F;
const PS_SOLID: u32 = 0;
const PS_NULL: u32 = 5;
const PS_ENDCAP_MASK: u32 = 0x0000_0F00;
const PS_ENDCAP_ROUND: u32 = 0x0000_0000;
const PS_ENDCAP_SQUARE: u32 = 0x0000_0100;
const PS_ENDCAP_FLAT: u32 = 0x0000_0200;
const PS_JOIN_MASK: u32 = 0x0000_F000;
const PS_JOIN_ROUND: u32 = 0x0000_0000;
const PS_JOIN_BEVEL: u32 = 0x0000_1000;
const PS_JOIN_MITER: u32 = 0x0000_2000;
const PS_TYPE_MASK: u32 = 0x000F_0000;
const PS_COSMETIC: u32 = 0x0000_0000;
const PS_GEOMETRIC: u32 = 0x0001_0000;

/// GDI stock-object handles carry this bit; the low bits are the stock
/// index rather than an object-table slot.
const STOCK_OBJECT_FLAG: u32 = 0x8000_0000;

/// Longest side, in pixels, of the one raster canvas [`decode_emf`]
/// builds. Bounds the worst-case allocation from an adversarial header at
/// `2048 * 2048 * 4` = 16 MiB.
///
/// Four times [`crate::wmf::MAX_CANVAS_SIDE`] deliberately. A WMF's
/// logical extent is an arbitrary author-chosen number that says nothing
/// about a pixel resolution, so clamping it hard costs nothing real. An
/// EMF header's frame *does* convert to a genuine device-pixel size
/// through its own `Device`/`Millimeters` ratio, and the corpus fixture's
/// is `1575x1012` -- clamping that to 512 would resample a chart whose
/// bars are nine device pixels wide down to three before the compositor
/// ever sees it, throwing away resolution the file actually carries.
pub const MAX_CANVAS_SIDE: u32 = 2048;

/// The omitted-ink gate's "something real was painted underneath" bound:
/// a single axis-aligned rectangular brush fill must have covered at
/// least this fraction of the frame before any ink may be skipped. See
/// the module doc comment.
const MIN_PAINTED_COVERAGE: f64 = 0.90;

/// The omitted-ink gate's upper bound on what may be skipped, as a
/// fraction of the frame.
const MAX_OMITTED_INK: f64 = 0.50;

/// The omitted-ink gate's line-art satisfier: the fraction of the canvas
/// a decode must actually put ink on before any ink may be skipped, when
/// no [`MIN_PAINTED_COVERAGE`]-sized background rectangle exists to
/// credit it. See the module doc comment for the two measurements this
/// sits between (0.75% for the hairline sliver that must be refused,
/// 7.06% for the corpus bar chart that must render).
///
/// Deliberately an absolute coverage fraction rather than a ratio
/// against the omitted area: the sliver omits almost nothing, so every
/// painted-versus-omitted ratio passes it. That ratio is still required
/// *as well* — this bound alone would let a mostly-text metafile through
/// on the strength of a decorative border.
const MIN_PAINTED_PIXELS: f64 = 0.03;

/// How close to a right angle a filled contour's corners must be for it
/// to count as "axis-aligned rectangular" toward [`MIN_PAINTED_COVERAGE`]
/// -- in device pixels, on the canvas the contour was just mapped onto.
/// Half a pixel: tight enough that a sliver cannot pass, loose enough
/// that a rectangle whose transform lands it on a half-pixel boundary
/// still counts.
const RECT_TOLERANCE_PX: f32 = 0.5;

/// Bounds-checked, panic-free forward-only byte cursor. Same discipline
/// as [`crate::wmf`]'s own `WmfCursor` and [`crate::image`]'s
/// `GifCursor`; reused in shape rather than literally, since EMF's fields
/// are 32-bit little-endian throughout where WMF's are 16-bit.
struct EmfCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> EmfCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn u32_le(&mut self) -> Option<u32> {
        let bytes = self.take(4)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn i32_le(&mut self) -> Option<i32> {
        Some(self.u32_le()? as i32)
    }

    fn i16_le(&mut self) -> Option<i16> {
        let bytes = self.take(2)?;
        Some(i16::from_le_bytes([bytes[0], bytes[1]]))
    }

    /// An IEEE-754 single, EMF's `FLOAT` -- the `XFORM` element type.
    fn f32_le(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32_le()?))
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn rect_l(&mut self) -> Option<(i32, i32, i32, i32)> {
        Some((self.i32_le()?, self.i32_le()?, self.i32_le()?, self.i32_le()?))
    }
}

/// A 2x3 affine world transform, MS-EMF's `XFORM` -- row-vector
/// convention throughout (`x' = x*m11 + y*m21 + dx`), which is GDI's own.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Xform {
    m11: f32,
    m12: f32,
    m21: f32,
    m22: f32,
    dx: f32,
    dy: f32,
}

impl Xform {
    const IDENTITY: Self = Self {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    fn read(cur: &mut EmfCursor<'_>) -> Option<Self> {
        let x = Self {
            m11: cur.f32_le()?,
            m12: cur.f32_le()?,
            m21: cur.f32_le()?,
            m22: cur.f32_le()?,
            dx: cur.f32_le()?,
            dy: cur.f32_le()?,
        };
        // A non-finite element would propagate NaN through every mapped
        // coordinate and silently produce an empty or garbage path.
        // Refuse the file instead (REL-REQ-5: never a guess).
        for v in [x.m11, x.m12, x.m21, x.m22, x.dx, x.dy] {
            if !v.is_finite() {
                return None;
            }
        }
        Some(x)
    }

    /// `self` applied first, then `outer` -- the row-vector product
    /// `self * outer`.
    fn then(self, outer: Self) -> Self {
        Self {
            m11: self.m11 * outer.m11 + self.m12 * outer.m21,
            m12: self.m11 * outer.m12 + self.m12 * outer.m22,
            m21: self.m21 * outer.m11 + self.m22 * outer.m21,
            m22: self.m21 * outer.m12 + self.m22 * outer.m22,
            dx: self.dx * outer.m11 + self.dy * outer.m21 + outer.dx,
            dy: self.dx * outer.m12 + self.dy * outer.m22 + outer.dy,
        }
    }

    fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            x * self.m11 + y * self.m21 + self.dx,
            x * self.m12 + y * self.m22 + self.dy,
        )
    }

    /// The isotropic scale factor a geometric pen's logical width is
    /// multiplied by: `sqrt(|det|)`, exact for the similarity transforms
    /// (uniform scale + rotation + translation) real metafile writers
    /// emit, and a disclosed simplification for a genuinely anisotropic
    /// one -- GDI's own rule there involves the pen's orientation
    /// relative to the transform's principal axes and has no single
    /// scalar answer.
    fn pen_scale(self) -> f32 {
        (self.m11 * self.m22 - self.m12 * self.m21).abs().sqrt()
    }
}

/// A selected pen's resolved paint state, copied out of the object table
/// at `EMR_SELECTOBJECT` time (not a live reference into it), so a later
/// `EMR_DELETEOBJECT` on the now-unselected slot can never retroactively
/// change an already-selected pen.
#[derive(Clone, Copy)]
enum PenState {
    /// `PS_NULL` -- selected, but strokes nothing.
    Null,
    Solid {
        /// `PS_COSMETIC`: exactly one device pixel regardless of the
        /// world transform. `PS_GEOMETRIC` widths scale by
        /// [`Xform::pen_scale`].
        cosmetic: bool,
        width_logical: u32,
        rgb: [u8; 3],
        cap: LineCap,
        join: LineJoin,
    },
}

/// A selected brush's resolved paint state.
#[derive(Clone, Copy)]
enum BrushState {
    /// `BS_NULL` -- selected, but fills nothing.
    Null,
    Solid { rgb: [u8; 3] },
}

/// One EMF object-table entry. Every `EMR_CREATE*` record this module
/// does not recognize bails the whole decode rather than occupying a
/// placeholder slot.
#[derive(Clone, Copy)]
enum GdiObject {
    Pen(PenState),
    Brush(BrushState),
    /// An `EMR_EXTCREATEFONTINDIRECTW` font. Deliberately carries **no
    /// state**: this module never paints text (see the module doc
    /// comment's "Text" section), so nothing about the `LogFont` is
    /// load-bearing. The variant exists purely to hold the object-table
    /// slot the font really occupies -- `EMR_SELECTOBJECT` indexes that
    /// shared table by handle, so omitting the entry would let a later
    /// select silently resolve to a stale pen or brush.
    Font,
}

/// The subset of an EMF playback device context this module's own record
/// allowlist can change. `Copy`: `EMR_SAVEDC` pushes a field-for-field
/// copy and `EMR_RESTOREDC` pops one back, GDI's own documented DC-stack
/// semantics.
#[derive(Clone, Copy)]
struct DcState {
    world: Xform,
    pen: PenState,
    brush: BrushState,
    poly_fill_mode: u32,
    current_pos: (i32, i32),
    /// The clip region set by `EMR_EXTSELECTCLIPRGN`, in device units.
    /// `None` is "no clip", not "an empty clip".
    clip: Option<(i32, i32, i32, i32)>,
    /// The meta region, which `EMR_SETMETARGN` folds the clip into. The
    /// effective clip is the intersection of the two.
    meta_clip: Option<(i32, i32, i32, i32)>,
}

impl Default for DcState {
    /// GDI's documented stock defaults for a fresh device context:
    /// `BLACK_PEN` (solid, cosmetic, black), `WHITE_BRUSH`, `ALTERNATE`
    /// poly-fill mode, identity world transform, no clip.
    fn default() -> Self {
        Self {
            world: Xform::IDENTITY,
            pen: PenState::Solid {
                cosmetic: true,
                width_logical: 0,
                rgb: [0, 0, 0],
                cap: LineCap::Round,
                join: LineJoin::Round,
            },
            brush: BrushState::Solid {
                rgb: [255, 255, 255],
            },
            poly_fill_mode: POLYFILL_ALTERNATE,
            current_pos: (0, 0),
            clip: None,
            meta_clip: None,
        }
    }
}

/// A GDI stock object handle -> the paint state selecting it installs.
/// `None` for a stock handle this module does not model (the palette and
/// font handles), which is a *successful* lookup meaning "selecting this
/// changes no paint state" for fonts, and a bail for anything else --
/// distinguished by the caller.
fn stock_object(handle: u32) -> Option<GdiObject> {
    let solid = |rgb: [u8; 3]| Some(GdiObject::Brush(BrushState::Solid { rgb }));
    let pen = |rgb: [u8; 3]| {
        Some(GdiObject::Pen(PenState::Solid {
            cosmetic: true,
            width_logical: 0,
            rgb,
            cap: LineCap::Round,
            join: LineJoin::Round,
        }))
    };
    match handle {
        0x8000_0000 => solid([255, 255, 255]), // WHITE_BRUSH
        0x8000_0001 => solid([192, 192, 192]), // LTGRAY_BRUSH
        0x8000_0002 => solid([128, 128, 128]), // GRAY_BRUSH
        0x8000_0003 => solid([64, 64, 64]),    // DKGRAY_BRUSH
        0x8000_0004 => solid([0, 0, 0]),       // BLACK_BRUSH
        0x8000_0005 => Some(GdiObject::Brush(BrushState::Null)), // NULL_BRUSH
        0x8000_0006 => pen([255, 255, 255]),   // WHITE_PEN
        0x8000_0007 => pen([0, 0, 0]),         // BLACK_PEN
        0x8000_0008 => Some(GdiObject::Pen(PenState::Null)), // NULL_PEN
        // OEM_FIXED / ANSI_FIXED / ANSI_VAR / SYSTEM / DEVICE_DEFAULT /
        // SYSTEM_FIXED / DEFAULT_GUI fonts. Selecting a font changes no
        // paint state here, exactly as selecting a created one does.
        0x8000_000A..=0x8000_000E | 0x8000_0010 | 0x8000_0011 => Some(GdiObject::Font),
        _ => None,
    }
}

/// A `COLORREF`'s RGB. The high byte is a type tag (`0x00` plain RGB,
/// `0x02` `PALETTERGB`); on a non-palette device both name the same
/// literal colour, so both are accepted. `0x01` (`PALETTEINDEX`) names a
/// palette slot this module has no palette for, and bails.
fn colorref(v: u32) -> Option<[u8; 3]> {
    match v >> 24 {
        0x00 | 0x02 => Some([(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]),
        _ => None,
    }
}

fn solid_paint(rgb: [u8; 3]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
    paint.anti_alias = true;
    paint
}

fn fill_rule_for(mode: u32) -> FillRule {
    if mode == POLYFILL_WINDING {
        FillRule::Winding
    } else {
        FillRule::EvenOdd
    }
}

/// Area of an inclusive-inclusive device rectangle, or `None` if it is
/// empty or inverted -- the "no self-declared extent to bound" case the
/// module doc comment's omitted-ink gate refuses rather than guesses at.
fn declared_area(r: (i32, i32, i32, i32)) -> Option<f64> {
    let w = i64::from(r.2).checked_sub(i64::from(r.0))?.checked_add(1)?;
    let h = i64::from(r.3).checked_sub(i64::from(r.1))?.checked_add(1)?;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(w as f64 * h as f64)
}

/// Whether a mapped contour is an axis-aligned rectangle, and if so its
/// device area -- the only shape that counts toward
/// [`MIN_PAINTED_COVERAGE`]. Accepts both the 4-point form and the
/// 5-point form whose last point repeats the first (real writers emit
/// both; the corpus fixture uses each once).
fn axis_aligned_rect_area(pts: &[(f32, f32)]) -> Option<f64> {
    let pts = match pts.len() {
        4 => pts,
        5 if (pts[0].0 - pts[4].0).abs() <= RECT_TOLERANCE_PX
            && (pts[0].1 - pts[4].1).abs() <= RECT_TOLERANCE_PX =>
        {
            &pts[..4]
        }
        _ => return None,
    };
    // Each of the four edges must be axis-parallel, and consecutive
    // edges must alternate between horizontal and vertical.
    for i in 0..4 {
        let a = pts[i];
        let b = pts[(i + 1) % 4];
        let horizontal = (a.1 - b.1).abs() <= RECT_TOLERANCE_PX;
        let vertical = (a.0 - b.0).abs() <= RECT_TOLERANCE_PX;
        if !(horizontal || vertical) {
            return None;
        }
        // Alternating: even edges one orientation, odd edges the other.
        let prev = pts[(i + 3) % 4];
        let prev_horizontal = (prev.1 - a.1).abs() <= RECT_TOLERANCE_PX;
        if horizontal && vertical {
            // A degenerate zero-length edge; not a rectangle.
            return None;
        }
        if horizontal == prev_horizontal {
            return None;
        }
    }
    let xs = [pts[0].0, pts[1].0, pts[2].0, pts[3].0];
    let ys = [pts[0].1, pts[1].1, pts[2].1, pts[3].1];
    let w = xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min);
    let h = ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some(f64::from(w) * f64::from(h))
}

/// The effective clip -- meta region intersected with the clip region --
/// as a `tiny-skia` [`Mask`], or `None` when nothing is clipped.
/// Rebuilt only when the effective rectangle changes (`cache`), since a
/// mask is a full-canvas alpha buffer and the corpus sets the same clip
/// dozens of times.
fn clip_mask<'a>(
    dc: &DcState,
    canvas_w: u32,
    canvas_h: u32,
    cache: &'a mut Option<((i32, i32, i32, i32), Mask)>,
) -> Option<&'a Mask> {
    let effective = match (dc.meta_clip, dc.clip) {
        (None, None) => return None,
        (Some(r), None) | (None, Some(r)) => r,
        (Some(a), Some(b)) => (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3)),
    };
    if cache.as_ref().map(|(r, _)| *r) != Some(effective) {
        let mut mask = Mask::new(canvas_w, canvas_h)?;
        // Inclusive-inclusive device units -> a half-open pixel rect.
        let x = effective.0 as f32;
        let y = effective.1 as f32;
        let w = (effective.2 - effective.0 + 1) as f32;
        let h = (effective.3 - effective.1 + 1) as f32;
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            let mut pb = PathBuilder::new();
            pb.push_rect(rect);
            if let Some(path) = pb.finish() {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
            }
        }
        // An empty or inverted effective clip leaves the mask all-zero,
        // which is exactly right: nothing paints.
        *cache = Some((effective, mask));
    }
    cache.as_ref().map(|(_, m)| m)
}

/// Reads the `aPoints` of a `*16` record as already-mapped device
/// coordinates. `counts` is one entry per contour.
fn read_contours16(
    cur: &mut EmfCursor<'_>,
    counts: &[u32],
    world: Xform,
) -> Option<Vec<Vec<(f32, f32)>>> {
    let mut out = Vec::with_capacity(counts.len());
    for &count in counts {
        let n = usize::try_from(count).ok()?;
        let mut contour = Vec::with_capacity(n.min(1024));
        for _ in 0..n {
            let x = cur.i16_le()?;
            let y = cur.i16_le()?;
            contour.push(world.apply(f32::from(x), f32::from(y)));
        }
        out.push(contour);
    }
    Some(out)
}

/// Fill (closed contours only) then outline, per GDI's own "outlined by
/// using the current pen and filled by using the current brush" wording
/// for the polygon records.
fn paint_contours(
    pm: &mut Pixmap,
    dc: &DcState,
    contours: &[Vec<(f32, f32)>],
    closed: bool,
    mask: Option<&Mask>,
) -> Option<f64> {
    let mut largest_rect_fill = 0f64;
    if closed {
        if let BrushState::Solid { rgb } = dc.brush {
            // All contours fill as ONE path under the current fill mode,
            // which is what makes `PolyPolygon`'s holes work.
            let mut pb = PathBuilder::new();
            for contour in contours {
                if contour.len() < 3 {
                    continue;
                }
                pb.move_to(contour[0].0, contour[0].1);
                for p in &contour[1..] {
                    pb.line_to(p.0, p.1);
                }
                pb.close();
                if let Some(area) = axis_aligned_rect_area(contour) {
                    largest_rect_fill = largest_rect_fill.max(area);
                }
            }
            if let Some(path) = pb.finish() {
                pm.fill_path(
                    &path,
                    &solid_paint(rgb),
                    fill_rule_for(dc.poly_fill_mode),
                    Transform::identity(),
                    mask,
                );
            }
        }
    }
    if let PenState::Solid {
        cosmetic,
        width_logical,
        rgb,
        cap,
        join,
    } = dc.pen
    {
        let width = if cosmetic {
            1.0
        } else {
            (width_logical as f32 * dc.world.pen_scale()).max(1.0)
        };
        let stroke = Stroke {
            width,
            line_cap: cap,
            line_join: join,
            ..Stroke::default()
        };
        let paint = solid_paint(rgb);
        for contour in contours {
            if contour.len() < 2 {
                continue;
            }
            let mut pb = PathBuilder::new();
            pb.move_to(contour[0].0, contour[0].1);
            for p in &contour[1..] {
                pb.line_to(p.0, p.1);
            }
            if closed {
                pb.close();
            }
            if let Some(path) = pb.finish() {
                pm.stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
            }
        }
    }
    Some(largest_rect_fill)
}

/// Decode an EMF byte stream into a fully-rasterized [`ImagePaint`], per
/// this module's own record-type allowlist -- `None` on anything that
/// allowlist does not cover (REL-REQ-5: never a partial result, never a
/// guess). See the module doc comment for the full allowlist, the
/// coordinate-mapping account, and the explicit list of what this
/// function never attempts.
///
/// Independently re-validates the container signature rather than
/// trusting a prior [`crate::placeholder::sniff_metafile`] call -- the
/// same "each decoder is independently callable, no shared pre-sniff"
/// posture every other decoder in this crate establishes.
#[must_use]
pub fn decode_emf(bytes: &[u8]) -> Option<ImagePaint> {
    // ---- EMR_HEADER -------------------------------------------------
    if bytes.len() < MIN_HEADER_SIZE {
        return None;
    }
    let mut cur = EmfCursor::new(bytes);
    if cur.u32_le()? != EMR_HEADER {
        return None;
    }
    let header_size = cur.u32_le()? as usize;
    if header_size < MIN_HEADER_SIZE || header_size % 4 != 0 || header_size > bytes.len() {
        return None;
    }
    let _bounds = cur.rect_l()?;
    let frame = cur.rect_l()?;
    if cur.u32_le()? != EMF_SIGNATURE {
        return None;
    }
    let _version = cur.u32_le()?;
    let _size = cur.u32_le()?;
    let _records = cur.u32_le()?;
    let _handles = cur.i16_le()?;
    let _reserved = cur.i16_le()?;
    let _n_description = cur.u32_le()?;
    let _off_description = cur.u32_le()?;
    let _n_pal_entries = cur.u32_le()?;
    let device_x = cur.i32_le()?;
    let device_y = cur.i32_le()?;
    let mm_x = cur.i32_le()?;
    let mm_y = cur.i32_le()?;

    // ---- rclFrame (.01mm) -> the one raster canvas, in device units --
    // The module doc comment's "Coordinate mapping" section records why
    // this is `rclFrame` and not `rclBounds`, and the measurement.
    if device_x <= 0 || device_y <= 0 || mm_x <= 0 || mm_y <= 0 {
        return None;
    }
    let frame_w = i64::from(frame.2).checked_sub(i64::from(frame.0))?;
    let frame_h = i64::from(frame.3).checked_sub(i64::from(frame.1))?;
    if frame_w <= 0 || frame_h <= 0 {
        return None;
    }
    let px_w = frame_w as f64 * f64::from(device_x) / (f64::from(mm_x) * 100.0);
    let px_h = frame_h as f64 * f64::from(device_y) / (f64::from(mm_y) * 100.0);
    if !px_w.is_finite() || !px_h.is_finite() || px_w < 1.0 || px_h < 1.0 {
        return None;
    }
    // Aspect-preserving clamp to `MAX_CANVAS_SIDE`, so an adversarial
    // header cannot ask for an unbounded allocation. The canvas then
    // carries a device-to-canvas scale rather than being 1:1.
    let long = px_w.max(px_h);
    let clamp = if long > f64::from(MAX_CANVAS_SIDE) {
        f64::from(MAX_CANVAS_SIDE) / long
    } else {
        1.0
    };
    let canvas_w = (px_w * clamp).round().max(1.0).min(f64::from(MAX_CANVAS_SIDE)) as u32;
    let canvas_h = (px_h * clamp).round().max(1.0).min(f64::from(MAX_CANVAS_SIDE)) as u32;
    let mut pixmap = Pixmap::new(canvas_w, canvas_h)?;
    let frame_area = f64::from(canvas_w) * f64::from(canvas_h);

    // Device units -> canvas pixels. Exactly identity unless the clamp
    // above fired; kept as an explicit transform composed into the world
    // transform at map time rather than a special case, so the clamped
    // and unclamped paths are the same code.
    let to_canvas = Xform {
        m11: clamp as f32,
        m12: 0.0,
        m21: 0.0,
        m22: clamp as f32,
        dx: -(frame.0 as f64 * f64::from(device_x) / (f64::from(mm_x) * 100.0) * clamp) as f32,
        dy: -(frame.1 as f64 * f64::from(device_y) / (f64::from(mm_y) * 100.0) * clamp) as f32,
    };

    let mut dc = DcState::default();
    let mut dc_stack: Vec<DcState> = Vec::new();
    let mut objects: std::collections::BTreeMap<u32, GdiObject> = std::collections::BTreeMap::new();
    let mut mask_cache: Option<((i32, i32, i32, i32), Mask)> = None;

    // The omitted-ink gate's two accumulators; see the module doc
    // comment. Both are device-unit areas, comparable against
    // `frame_area` because the canvas *is* the frame.
    let mut largest_rect_fill = 0f64;
    let mut omitted_ink = 0f64;

    // ---- record loop ------------------------------------------------
    let mut pos = header_size;
    let mut saw_eof = false;
    while pos + 8 <= bytes.len() {
        let record_type = u32::from_le_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]);
        let record_size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        if record_size < 8 || record_size % 4 != 0 {
            return None;
        }
        let record_end = pos.checked_add(record_size)?;
        if record_end > bytes.len() {
            return None;
        }
        // Every arm reads only from this slice, so no arm can walk past
        // its own record even if a length field inside it lies.
        let params = &bytes[pos + 8..record_end];
        let mut p = EmfCursor::new(params);

        match record_type {
            EMR_EOF => {
                saw_eof = true;
                break;
            }
            EMR_SAVEDC => dc_stack.push(dc),
            EMR_RESTOREDC => {
                // Only the "-1, most recent" form; the relative forms
                // pop N levels and no corpus file uses them.
                if p.i32_le()? != -1 {
                    return None;
                }
                dc = dc_stack.pop()?;
            }
            EMR_SETWORLDTRANSFORM => dc.world = Xform::read(&mut p)?,
            EMR_MODIFYWORLDTRANSFORM => {
                let x = Xform::read(&mut p)?;
                match p.u32_le()? {
                    MWT_IDENTITY => dc.world = Xform::IDENTITY,
                    MWT_LEFTMULTIPLY => dc.world = x.then(dc.world),
                    MWT_RIGHTMULTIPLY => dc.world = dc.world.then(x),
                    MWT_SET => dc.world = x,
                    _ => return None,
                }
            }
            EMR_SELECTOBJECT => {
                let handle = p.u32_le()?;
                let obj = if handle & STOCK_OBJECT_FLAG != 0 {
                    stock_object(handle)?
                } else {
                    // Selecting a handle that was never created is a
                    // malformed stream, not a no-op: continuing would
                    // paint with whatever was selected before, which is
                    // exactly the "convincing garbage" this module
                    // refuses.
                    *objects.get(&handle)?
                };
                match obj {
                    GdiObject::Pen(pen) => dc.pen = pen,
                    GdiObject::Brush(brush) => dc.brush = brush,
                    GdiObject::Font => {}
                }
            }
            EMR_DELETEOBJECT => {
                let handle = p.u32_le()?;
                if handle & STOCK_OBJECT_FLAG == 0 {
                    objects.remove(&handle);
                }
            }
            EMR_CREATEBRUSHINDIRECT => {
                let handle = p.u32_le()?;
                let style = p.u32_le()?;
                let color = p.u32_le()?;
                let _hatch = p.u32_le()?;
                let brush = match style {
                    BS_SOLID => BrushState::Solid {
                        rgb: colorref(color)?,
                    },
                    BS_NULL => BrushState::Null,
                    _ => return None,
                };
                objects.insert(handle, GdiObject::Brush(brush));
            }
            EMR_EXTCREATEPEN => {
                let handle = p.u32_le()?;
                let _off_bmi = p.u32_le()?;
                let cb_bmi = p.u32_le()?;
                let _off_bits = p.u32_le()?;
                let cb_bits = p.u32_le()?;
                // A DIB payload means a pattern pen; nothing here can
                // reproduce one.
                if cb_bmi != 0 || cb_bits != 0 {
                    return None;
                }
                let pen_style = p.u32_le()?;
                let width = p.u32_le()?;
                let brush_style = p.u32_le()?;
                let color = p.u32_le()?;
                let _hatch = p.u32_le()?;
                let num_style_entries = p.u32_le()?;
                if num_style_entries != 0 || brush_style != BS_SOLID {
                    return None;
                }
                let cosmetic = match pen_style & PS_TYPE_MASK {
                    PS_COSMETIC => true,
                    PS_GEOMETRIC => false,
                    _ => return None,
                };
                let cap = match pen_style & PS_ENDCAP_MASK {
                    PS_ENDCAP_ROUND => LineCap::Round,
                    PS_ENDCAP_SQUARE => LineCap::Square,
                    PS_ENDCAP_FLAT => LineCap::Butt,
                    _ => return None,
                };
                let join = match pen_style & PS_JOIN_MASK {
                    PS_JOIN_ROUND => LineJoin::Round,
                    PS_JOIN_BEVEL => LineJoin::Bevel,
                    PS_JOIN_MITER => LineJoin::Miter,
                    _ => return None,
                };
                let pen = match pen_style & PS_STYLE_MASK {
                    PS_SOLID => PenState::Solid {
                        cosmetic,
                        width_logical: width,
                        rgb: colorref(color)?,
                        cap,
                        join,
                    },
                    PS_NULL => PenState::Null,
                    _ => return None,
                };
                objects.insert(handle, GdiObject::Pen(pen));
            }
            EMR_CREATEPEN => {
                // The older `LogPen` pen: `{ PenStyle: u32, Width:
                // PointL, ColorRef: u32 }`. `Width.y` is unused by GDI
                // and read only to prove the record is not truncated.
                let handle = p.u32_le()?;
                let pen_style = p.u32_le()?;
                let width = p.i32_le()?;
                let _width_y = p.i32_le()?;
                let color = p.u32_le()?;
                // `CreatePen` has no cosmetic/geometric, end-cap or join
                // bits -- those belong to `ExtCreatePen` alone. A record
                // that sets any of them is not the record this arm
                // understands, so refuse rather than mask them off.
                if pen_style & !PS_STYLE_MASK != 0 {
                    return None;
                }
                if width < 0 {
                    return None;
                }
                let pen = match pen_style & PS_STYLE_MASK {
                    PS_SOLID => PenState::Solid {
                        // GDI's own documented rule: a zero width is one
                        // device pixel "regardless of the current
                        // transformation", which is exactly `cosmetic`.
                        // Any other width is in logical units and scales
                        // through `Xform::pen_scale`, like a geometric
                        // `ExtCreatePen` pen.
                        cosmetic: width == 0,
                        width_logical: width as u32,
                        rgb: colorref(color)?,
                        // A `LogPen` carries no cap or join field at all;
                        // GDI rounds both. Same values `DcState::default`
                        // already gives the stock `BLACK_PEN`.
                        cap: LineCap::Round,
                        join: LineJoin::Round,
                    },
                    PS_NULL => PenState::Null,
                    // PS_DASH/DOT/DASHDOT/DASHDOTDOT/INSIDEFRAME: real
                    // ink this module cannot reproduce faithfully.
                    _ => return None,
                };
                objects.insert(handle, GdiObject::Pen(pen));
            }
            EMR_EXTCREATEFONTINDIRECTW => {
                // Holds its object-table slot and nothing else; see
                // `GdiObject::Font`.
                let handle = p.u32_le()?;
                objects.insert(handle, GdiObject::Font);
            }
            EMR_SETPOLYFILLMODE => {
                let mode = p.u32_le()?;
                if mode != POLYFILL_ALTERNATE && mode != POLYFILL_WINDING {
                    return None;
                }
                dc.poly_fill_mode = mode;
            }
            EMR_MOVETOEX => {
                dc.current_pos = (p.i32_le()?, p.i32_le()?);
            }
            EMR_LINETO => {
                // One segment from the current position to this point,
                // stroked with the current pen and filled by nothing --
                // GDI's own `LineTo`, which then leaves the current
                // position at the far end.
                let to = (p.i32_le()?, p.i32_le()?);
                let world = dc.world.then(to_canvas);
                let from = world.apply(dc.current_pos.0 as f32, dc.current_pos.1 as f32);
                let end = world.apply(to.0 as f32, to.1 as f32);
                let mask = clip_mask(&dc, canvas_w, canvas_h, &mut mask_cache).cloned();
                // `closed` is false, so this fills nothing and credits
                // nothing toward the omitted-ink gate's rectangle arm.
                paint_contours(&mut pixmap, &dc, &[vec![from, end]], false, mask.as_ref())?;
                dc.current_pos = to;
            }
            EMR_EXTSELECTCLIPRGN => {
                let cb_rgn_data = p.u32_le()?;
                if p.u32_le()? != RGN_COPY {
                    return None;
                }
                if cb_rgn_data == 0 {
                    // A null region under RGN_COPY clears the clip.
                    dc.clip = None;
                } else {
                    let _rgn_size = p.u32_le()?;
                    let _rgn_type = p.u32_le()?;
                    let count_rects = p.u32_le()?;
                    let _rgn_data_size = p.u32_le()?;
                    let _rgn_bounds = p.rect_l()?;
                    match count_rects {
                        0 => dc.clip = None,
                        1 => {
                            // RegionData rectangles are RECTL, in device
                            // units and exclusive on the right/bottom.
                            let r = p.rect_l()?;
                            dc.clip = Some((r.0, r.1, r.2 - 1, r.3 - 1));
                        }
                        _ => return None,
                    }
                }
            }
            EMR_INTERSECTCLIPRECT => {
                // MS-EMF gives this rectangle in LOGICAL units (unlike
                // `EMR_EXTSELECTCLIPRGN`'s region rectangles, which are
                // already device units), so it maps through the world
                // transform. GDI's own `IntersectClipRect` excludes the
                // right and bottom edges, the same exclusive convention
                // that record converts from.
                let r = p.rect_l()?;
                let world = dc.world.then(to_canvas);
                // An axis-aligned rectangle survives as a rectangle only
                // under an axis-preserving transform. Under a rotation
                // or shear GDI clips to the rotated region, which a
                // single `(l, t, r, b)` cannot represent -- refuse
                // rather than clip to the wrong area.
                if world.m12 != 0.0 || world.m21 != 0.0 {
                    return None;
                }
                let (x0, y0) = world.apply(r.0 as f32, r.1 as f32);
                let (x1, y1) = world.apply(r.2 as f32, r.3 as f32);
                // A negative scale swaps which mapped corner is which,
                // so normalise rather than assuming `r.0 <= r.2`.
                let rect = (
                    x0.min(x1).round() as i32,
                    y0.min(y1).round() as i32,
                    x0.max(x1).round() as i32 - 1,
                    y0.max(y1).round() as i32 - 1,
                );
                dc.clip = Some(match dc.clip {
                    None => rect,
                    Some(a) => (
                        a.0.max(rect.0),
                        a.1.max(rect.1),
                        a.2.min(rect.2),
                        a.3.min(rect.3),
                    ),
                });
            }
            EMR_SETMETARGN => {
                // MS-EMF: intersect the meta region with the clip
                // region, make that the new meta region, and set the
                // clip region to null.
                dc.meta_clip = match (dc.meta_clip, dc.clip) {
                    (None, None) => None,
                    (Some(r), None) | (None, Some(r)) => Some(r),
                    (Some(a), Some(b)) => {
                        Some((a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3)))
                    }
                };
                dc.clip = None;
            }
            EMR_POLYGON16 | EMR_POLYLINE16 => {
                let _bounds = p.rect_l()?;
                let count = p.u32_le()?;
                let world = dc.world.then(to_canvas);
                let contours = read_contours16(&mut p, &[count], world)?;
                let mask = clip_mask(&dc, canvas_w, canvas_h, &mut mask_cache).cloned();
                let rect_fill = paint_contours(
                    &mut pixmap,
                    &dc,
                    &contours,
                    record_type == EMR_POLYGON16,
                    mask.as_ref(),
                )?;
                largest_rect_fill = largest_rect_fill.max(rect_fill);
            }
            EMR_POLYPOLYGON16 | EMR_POLYPOLYLINE16 => {
                let _bounds = p.rect_l()?;
                let number_of_polygons = p.u32_le()?;
                let _count = p.u32_le()?;
                let n = usize::try_from(number_of_polygons).ok()?;
                // Bound the allocation by what the record could possibly
                // contain: each contour costs at least one `u32` count.
                if n.checked_mul(4)? > params.len() {
                    return None;
                }
                let mut counts = Vec::with_capacity(n);
                for _ in 0..n {
                    counts.push(p.u32_le()?);
                }
                let world = dc.world.then(to_canvas);
                let contours = read_contours16(&mut p, &counts, world)?;
                let mask = clip_mask(&dc, canvas_w, canvas_h, &mut mask_cache).cloned();
                let rect_fill = paint_contours(
                    &mut pixmap,
                    &dc,
                    &contours,
                    record_type == EMR_POLYPOLYGON16,
                    mask.as_ref(),
                )?;
                largest_rect_fill = largest_rect_fill.max(rect_fill);
            }
            // ---- bounded omitted ink (module doc comment) ------------
            EMR_EXTTEXTOUTW | EMR_STRETCHDIBITS => {
                let bounds = p.rect_l()?;
                // Scaled by the same clamp the canvas was, so the
                // comparison against `frame_area` stays like-for-like.
                omitted_ink += declared_area(bounds)? * clamp * clamp;
            }
            EMR_BITBLT => {
                // Accepted only as the trailing no-op real writers emit.
                let _bounds = p.rect_l()?;
                let _x_dest = p.i32_le()?;
                let _y_dest = p.i32_le()?;
                let _cx_dest = p.i32_le()?;
                let _cy_dest = p.i32_le()?;
                if p.u32_le()? != ROP3_DEST_ONLY {
                    return None;
                }
            }
            // ---- validated, painting nothing ------------------------
            EMR_SETROP2 => {
                if p.u32_le()? != R2_COPYPEN {
                    return None;
                }
            }
            EMR_SETLAYOUT => {
                if p.u32_le()? != LAYOUT_LTR {
                    return None;
                }
            }
            EMR_SETBKMODE => {
                let mode = p.u32_le()?;
                if mode != BKMODE_TRANSPARENT && mode != BKMODE_OPAQUE {
                    return None;
                }
            }
            EMR_SETTEXTCOLOR | EMR_SETBKCOLOR => {
                colorref(p.u32_le()?)?;
            }
            EMR_SETSTRETCHBLTMODE => {
                // BLACKONWHITE(1)..HALFTONE(4); an out-of-range value is
                // a malformed stream, not a mode to ignore.
                let mode = p.u32_le()?;
                if !(1..=4).contains(&mode) {
                    return None;
                }
            }
            EMR_SETICMMODE => {
                // ICM_OFF(1)/ICM_ON(2)/ICM_QUERY(3)/ICM_DONE_OUTSIDEDC(4)
                let mode = p.u32_le()?;
                if !(1..=4).contains(&mode) {
                    return None;
                }
            }
            EMR_SETTEXTALIGN | EMR_SETMITERLIMIT | EMR_SETBRUSHORGEX | EMR_SETWINDOWEXTEX
            | EMR_SETWINDOWORGEX => {
                // Present, parsed for length, and lossless to ignore --
                // each for the reason its row in the module doc comment
                // gives. Reading one field proves the record is not
                // truncated.
                p.u32_le()?;
            }
            EMR_COMMENT => {
                // Application-private or public comment data, including
                // a dual metafile's EMF+ payload. MS-EMF's own documented
                // playback behavior is to ignore it.
            }
            _ => return None,
        }
        pos = record_end;
    }
    if !saw_eof {
        return None;
    }

    // Pixels this decode actually put ink on. One pass over the pixmap's
    // premultiplied RGBA buffer, where alpha is every fourth byte and an
    // alpha of zero means the other three are zero too -- so this is the
    // same measurement as the old all-bytes-zero scan, kept as a count
    // because the gate below needs the magnitude and not just "any".
    let painted_pixels = pixmap.data().chunks_exact(4).filter(|px| px[3] != 0).count() as f64;

    // A stream that parsed cleanly but painted nothing at all is not a
    // successful decode -- it is indistinguishable from the blank the
    // caller's placeholder exists to avoid.
    if painted_pixels == 0.0 {
        return None;
    }

    // The omitted-ink gate, checked once, here -- so a file that omits
    // ink and never painted a background declines rather than returning
    // a canvas that is missing its only content. See the module doc
    // comment for what each of the three bounds is protecting against.
    let painted_a_background = largest_rect_fill >= MIN_PAINTED_COVERAGE * frame_area;
    let painted_line_art =
        painted_pixels >= MIN_PAINTED_PIXELS * frame_area && painted_pixels > omitted_ink;
    if omitted_ink > 0.0
        && (!(painted_a_background || painted_line_art)
            || omitted_ink > MAX_OMITTED_INK * frame_area)
    {
        return None;
    }

    Some(ImagePaint {
        width: canvas_w,
        height: canvas_h,
        premultiplied_rgba: pixmap.data().to_vec(),
        crop: ImageCrop::NONE,
        tile_px: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------
    // Synthetic EMF construction, shaped exactly like the corpus
    // fixture's own record stream (`Test_Examples/pptx/
    // poi_bug54570.pptx`'s `ppt/media/image1.emf`): a `1575x1012` device
    // frame, a `1/16` world scale, a full-frame white background
    // rectangle, and coloured bars as `EMR_POLYPOLYGON16`.
    // -----------------------------------------------------------------

    /// The corpus fixture's own header numbers, so the coordinate model
    /// these tests pin is the one the real file exercises.
    const FRAME_W: i32 = 55_594; // .01mm
    const FRAME_H: i32 = 35_661;
    const DEVICE_X: i32 = 1680;
    const DEVICE_Y: i32 = 1050;
    const MM_X: i32 = 593;
    const MM_Y: i32 = 370;

    fn push_u32(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    fn push_i32(out: &mut Vec<u8>, v: i32) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    fn push_f32(out: &mut Vec<u8>, v: f32) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    fn header() -> Vec<u8> {
        let mut h = Vec::new();
        push_u32(&mut h, EMR_HEADER);
        push_u32(&mut h, 88); // nSize
        for v in [3, 3, 1570, 1007] {
            push_i32(&mut h, v); // rclBounds
        }
        for v in [0, 0, FRAME_W, FRAME_H] {
            push_i32(&mut h, v); // rclFrame
        }
        push_u32(&mut h, EMF_SIGNATURE);
        push_u32(&mut h, 0x0001_0000); // nVersion
        push_u32(&mut h, 0); // nBytes (unused here)
        push_u32(&mut h, 0); // nRecords (unused here)
        h.extend_from_slice(&3i16.to_le_bytes()); // nHandles
        h.extend_from_slice(&0i16.to_le_bytes()); // sReserved
        push_u32(&mut h, 0); // nDescription
        push_u32(&mut h, 0); // offDescription
        push_u32(&mut h, 0); // nPalEntries
        push_i32(&mut h, DEVICE_X);
        push_i32(&mut h, DEVICE_Y);
        push_i32(&mut h, MM_X);
        push_i32(&mut h, MM_Y);
        assert_eq!(h.len(), 88);
        h
    }

    fn record(record_type: u32, payload: &[u8]) -> Vec<u8> {
        let mut r = Vec::new();
        push_u32(&mut r, record_type);
        push_u32(&mut r, (8 + payload.len()) as u32);
        r.extend_from_slice(payload);
        assert_eq!(r.len() % 4, 0, "EMF records are 4-byte aligned");
        r
    }

    fn set_world_transform(scale: f32) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [scale, 0.0, 0.0, scale, 0.0, 0.0] {
            push_f32(&mut p, v);
        }
        record(EMR_SETWORLDTRANSFORM, &p)
    }

    fn create_brush(handle: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, handle);
        push_u32(&mut p, BS_SOLID);
        push_u32(
            &mut p,
            u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16),
        );
        push_u32(&mut p, 0); // BrushHatch
        record(EMR_CREATEBRUSHINDIRECT, &p)
    }

    fn select(handle: u32) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, handle);
        record(EMR_SELECTOBJECT, &p)
    }

    /// One `EMR_POLYGON16` rectangle, given in **logical** units.
    fn polygon16_rect(l: i16, t: i16, r: i16, b: i16) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [i32::from(l), i32::from(t), i32::from(r), i32::from(b)] {
            push_i32(&mut p, v); // Bounds (advisory; unread)
        }
        push_u32(&mut p, 5);
        for (x, y) in [(l, t), (l, b), (r, b), (r, t), (l, t)] {
            p.extend_from_slice(&x.to_le_bytes());
            p.extend_from_slice(&y.to_le_bytes());
        }
        record(EMR_POLYGON16, &p)
    }

    /// `EMR_POLYPOLYGON16` over N logical-unit rectangles.
    fn polypolygon16_rects(rects: &[(i16, i16, i16, i16)]) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [0, 0, 0, 0] {
            push_i32(&mut p, v); // Bounds
        }
        push_u32(&mut p, rects.len() as u32);
        push_u32(&mut p, (rects.len() * 5) as u32);
        for _ in rects {
            push_u32(&mut p, 5);
        }
        for &(l, t, r, b) in rects {
            for (x, y) in [(l, t), (l, b), (r, b), (r, t), (l, t)] {
                p.extend_from_slice(&x.to_le_bytes());
                p.extend_from_slice(&y.to_le_bytes());
            }
        }
        record(EMR_POLYPOLYGON16, &p)
    }

    fn eof() -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, 0); // nPalEntries
        push_u32(&mut p, 16); // offPalEntries
        push_u32(&mut p, 20); // nSizeLast
        record(EMR_EOF, &p)
    }

    /// The full-frame white background the corpus fixture opens with:
    /// logical `(104,104)-(25048,16040)` under a `1/16` world scale, i.e.
    /// device `(6.5,6.5)-(1565.5,1002.5)`.
    fn background() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&set_world_transform(0.0625));
        out.extend_from_slice(&create_brush(1, [255, 255, 255]));
        out.extend_from_slice(&select(1));
        out.extend_from_slice(&select(0x8000_0008)); // NULL_PEN
        out.extend_from_slice(&polygon16_rect(104, 104, 25_048, 16_040));
        out
    }

    fn build(body: &[u8]) -> Vec<u8> {
        let mut emf = header();
        emf.extend_from_slice(body);
        emf.extend_from_slice(&eof());
        emf
    }

    fn px(img: &ImagePaint, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        [
            img.premultiplied_rgba[i],
            img.premultiplied_rgba[i + 1],
            img.premultiplied_rgba[i + 2],
            img.premultiplied_rgba[i + 3],
        ]
    }

    // -----------------------------------------------------------------
    // The coordinate model, pinned against PowerPoint's own render
    // -----------------------------------------------------------------

    #[test]
    fn the_canvas_is_the_frame_converted_to_device_units_not_the_bounds_box() {
        // `rclFrame` is 55594 x 35661 (.01mm) and the header declares
        // 1680 px per 593 mm across, 1050 px per 370 mm down:
        //   55594 * 1680 / 59300 = 1574.99 -> 1575
        //   35661 * 1050 / 37000 = 1011.99 -> 1012
        // `rclBounds` (3,3)-(1570,1007) would give 1568 x 1005 instead.
        // The module doc comment records the measurement that separates
        // them: against PowerPoint's own render of poi_bug54570, the
        // frame mapping lands the chart border within a pixel and the
        // bounds mapping is three to four out.
        let img = decode_emf(&build(&background())).expect("decodes");
        assert_eq!(
            (img.width, img.height),
            (1575, 1012),
            "canvas must be rclFrame in device units, not rclBounds"
        );
    }

    #[test]
    fn a_world_transformed_polygon_lands_where_the_transform_says() {
        // The corpus fixture's background rectangle: logical
        // (104,104)-(25048,16040) under a 1/16 world scale is device
        // (6.5,6.5)-(1565.5,1002.5). So (3,3) is outside it and (100,100)
        // and (1500,900) are inside.
        let img = decode_emf(&build(&background())).expect("decodes");
        assert_eq!(px(&img, 3, 3), [0, 0, 0, 0], "outside the mapped rect");
        assert_eq!(px(&img, 100, 100), [255, 255, 255, 255], "inside");
        assert_eq!(px(&img, 1500, 900), [255, 255, 255, 255], "inside");
        assert_eq!(
            px(&img, 1572, 1009),
            [0, 0, 0, 0],
            "past the mapped rect's far corner"
        );
    }

    #[test]
    fn polypolygon16_bars_paint_the_colours_powerpoint_paints() {
        // These three RGB values are **PowerPoint's**, not ours: they are
        // the three most common non-white colours in the plot area of
        // PowerPoint 16.0's own COM-automation render of
        // Test_Examples/pptx/poi_bug54570.pptx, and they equal the
        // `EMR_CREATEBRUSHINDIRECT` COLORREFs the metafile declares.
        const PPT_BLUE: [u8; 3] = [91, 155, 213];
        const PPT_ORANGE: [u8; 3] = [237, 125, 49];
        const PPT_GREY: [u8; 3] = [165, 165, 165];

        let mut body = background();
        for (i, rgb) in [PPT_BLUE, PPT_ORANGE, PPT_GREY].into_iter().enumerate() {
            body.extend_from_slice(&create_brush(1, rgb));
            body.extend_from_slice(&select(1));
            // Three 160-logical-unit-wide bars, 10 device px apart.
            let x0 = 3200 + (i as i16) * 160;
            body.extend_from_slice(&polypolygon16_rects(&[
                (x0, 8000, x0 + 144, 11_216),
                (x0 + 480, 6000, x0 + 624, 11_216),
            ]));
        }
        let img = decode_emf(&build(&body)).expect("decodes");
        for (i, rgb) in [PPT_BLUE, PPT_ORANGE, PPT_GREY].into_iter().enumerate() {
            // Logical x0+72 (bar centre) / 16 = device x.
            let cx = ((3200 + (i as u32) * 160) + 72) / 16;
            let got = px(&img, cx, 600);
            assert_eq!(
                [got[0], got[1], got[2]],
                rgb,
                "bar {i} centre at device x={cx} must be PowerPoint's own bar colour"
            );
        }
    }

    #[test]
    fn a_null_brush_fills_nothing_and_a_null_pen_strokes_nothing() {
        let mut body = background();
        body.extend_from_slice(&select(0x8000_0005)); // NULL_BRUSH
        body.extend_from_slice(&select(0x8000_0008)); // NULL_PEN
        body.extend_from_slice(&polygon16_rect(4000, 4000, 8000, 8000));
        let img = decode_emf(&build(&body)).expect("decodes");
        // Still the background white, not a black outline or a fill.
        assert_eq!(px(&img, 375, 375), [255, 255, 255, 255]);
    }

    // -----------------------------------------------------------------
    // Refusal: the corpus does not contain these, so this module must
    // not pretend to understand them.
    // -----------------------------------------------------------------

    #[test]
    fn refuses_every_record_type_outside_the_disclosed_allowlist() {
        // Each of these really exists in MS-EMF and really produces ink
        // (or really changes the coordinate mapping). Misreading one
        // produces convincing garbage, so each must bail the whole
        // decode. The list is deliberately the ink-producing and
        // mapping-changing records nearest to what *is* implemented --
        // the ones a careless widening would reach for first.
        let cases: [(u32, &str); 16] = [
            (43, "EMR_RECTANGLE"),
            (42, "EMR_ELLIPSE"),
            (44, "EMR_ROUNDRECT"),
            (45, "EMR_ARC"),
            (55, "EMR_ARCTO"),
            (3, "EMR_POLYGON (32-bit)"),
            (8, "EMR_POLYPOLYGON (32-bit)"),
            (85, "EMR_POLYBEZIER16"),
            (17, "EMR_SETMAPMODE"),
            (11, "EMR_SETVIEWPORTEXTEX"),
            (59, "EMR_BEGINPATH"),
            (62, "EMR_FILLPATH"),
            (67, "EMR_SELECTCLIPPATH"),
            (29, "EMR_EXCLUDECLIPRECT"),
            (80, "EMR_SETDIBITSTODEVICE"),
            (83, "EMR_EXTTEXTOUTA"),
        ];
        for (record_type, name) in cases {
            let mut body = background();
            // A plausible, well-formed-looking payload -- the refusal
            // must come from the record *type*, not from a length check.
            body.extend_from_slice(&record(record_type, &[0u8; 40]));
            assert!(
                decode_emf(&build(&body)).is_none(),
                "{name} ({record_type}) is not in the allowlist and must bail the whole decode"
            );
        }
    }

    #[test]
    fn refuses_a_bitblt_that_is_not_the_no_op_raster_operation() {
        let mut p = Vec::new();
        for v in [0, 0, 10, 10] {
            push_i32(&mut p, v);
        }
        for v in [0, 0, 10, 10] {
            push_i32(&mut p, v);
        }
        push_u32(&mut p, 0x00CC_0020); // SRCCOPY -- real ink we cannot paint
        p.extend_from_slice(&[0u8; 40]);
        let mut body = background();
        body.extend_from_slice(&record(EMR_BITBLT, &p));
        assert!(
            decode_emf(&build(&body)).is_none(),
            "SRCCOPY paints real ink; only the ROP3 `D` no-op may be accepted"
        );
    }

    #[test]
    fn refuses_a_right_to_left_layout_rather_than_silently_mirroring() {
        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 1); // LAYOUT_RTL
        body.extend_from_slice(&record(EMR_SETLAYOUT, &p));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_non_copy_binary_raster_op() {
        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 7); // R2_XORPEN
        body.extend_from_slice(&record(EMR_SETROP2, &p));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_hatch_brush_and_a_dashed_pen() {
        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 1);
        push_u32(&mut p, 2); // BS_HATCHED
        push_u32(&mut p, 0);
        push_u32(&mut p, 0);
        body.extend_from_slice(&record(EMR_CREATEBRUSHINDIRECT, &p));
        assert!(decode_emf(&build(&body)).is_none(), "hatch brush must bail");

        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 2); // handle
        for _ in 0..4 {
            push_u32(&mut p, 0); // offBmi/cbBmi/offBits/cbBits
        }
        push_u32(&mut p, PS_GEOMETRIC | 2); // PS_DASH
        push_u32(&mut p, 16);
        push_u32(&mut p, BS_SOLID);
        push_u32(&mut p, 0);
        push_u32(&mut p, 0);
        push_u32(&mut p, 0);
        body.extend_from_slice(&record(EMR_EXTCREATEPEN, &p));
        assert!(decode_emf(&build(&body)).is_none(), "dashed pen must bail");
    }

    #[test]
    fn refuses_a_palette_relative_colorref() {
        // PALETTEINDEX names a palette slot this module has no palette
        // for; painting it as if the low bytes were an RGB would be a
        // fabricated colour.
        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 1);
        push_u32(&mut p, BS_SOLID);
        push_u32(&mut p, 0x0100_0007); // PALETTEINDEX(7)
        push_u32(&mut p, 0);
        body.extend_from_slice(&record(EMR_CREATEBRUSHINDIRECT, &p));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_selectobject_of_a_handle_that_was_never_created() {
        let mut body = background();
        body.extend_from_slice(&select(9)); // never created
        body.extend_from_slice(&polygon16_rect(4000, 4000, 8000, 8000));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_wmf_and_a_png_it_is_handed_by_mistake() {
        // Each decoder in this crate is independently callable and
        // re-validates its own container.
        assert!(decode_emf(&[0xD7, 0xCD, 0xC6, 0x9A, 0, 0, 0, 0]).is_none());
        assert!(decode_emf(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(decode_emf(&[]).is_none());
        assert!(decode_emf(&[0u8; 87]).is_none());
    }

    #[test]
    fn refuses_a_header_whose_signature_is_not_emf() {
        let mut h = header();
        h[40..44].copy_from_slice(b"WMF ");
        let mut emf = h;
        emf.extend_from_slice(&eof());
        assert!(decode_emf(&emf).is_none());
    }

    #[test]
    fn refuses_a_stream_that_never_reaches_eof() {
        let mut emf = header();
        emf.extend_from_slice(&background());
        // No EMR_EOF: a truncated file, which must not decode as if the
        // records it does have were the whole picture.
        assert!(decode_emf(&emf).is_none());
    }

    // -----------------------------------------------------------------
    // The bounded omitted-ink gate
    // -----------------------------------------------------------------

    fn ext_text_out_w(bounds: (i32, i32, i32, i32)) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [bounds.0, bounds.1, bounds.2, bounds.3] {
            push_i32(&mut p, v);
        }
        p.extend_from_slice(&[0u8; 60]);
        record(EMR_EXTTEXTOUTW, &p)
    }

    #[test]
    fn a_little_omitted_text_over_a_painted_background_still_decodes() {
        // The corpus fixture's own shape: a full-frame background, then
        // 56 small text records totalling well under a percent of it.
        let mut body = background();
        for i in 0..56 {
            let y = 100 + i * 10;
            body.extend_from_slice(&ext_text_out_w((130, y, 146, y + 17)));
        }
        assert!(
            decode_emf(&build(&body)).is_some(),
            "a chart whose only missing ink is its labels must still render"
        );
    }

    #[test]
    fn text_with_no_background_underneath_declines_rather_than_rendering_blank() {
        // A text-only metafile: the text *is* the content, so omitting
        // it would return an empty canvas dressed up as a success.
        let mut body = Vec::new();
        body.extend_from_slice(&set_world_transform(0.0625));
        body.extend_from_slice(&ext_text_out_w((130, 100, 400, 130)));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn a_full_frame_bitmap_declines_rather_than_rendering_as_a_bare_rectangle() {
        // An EMF that is really just a wrapped bitmap: the background
        // arm of the gate passes, but the omitted ink is the picture.
        let mut p = Vec::new();
        for v in [0, 0, 1574, 1011] {
            push_i32(&mut p, v);
        }
        p.extend_from_slice(&[0u8; 60]);
        let mut body = background();
        body.extend_from_slice(&record(EMR_STRETCHDIBITS, &p));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn an_omitted_record_with_no_declared_extent_bails_rather_than_being_guessed_at() {
        // An inverted `Bounds` has no area to bound the omission by.
        let mut body = background();
        body.extend_from_slice(&ext_text_out_w((0, 0, -1, -1)));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn a_thin_diagonal_sliver_does_not_count_as_a_painted_background() {
        // Its bounding box covers the frame; its shape does not. Only an
        // axis-aligned rectangle may credit the gate.
        let mut body = Vec::new();
        body.extend_from_slice(&set_world_transform(0.0625));
        body.extend_from_slice(&create_brush(1, [255, 255, 255]));
        body.extend_from_slice(&select(1));
        body.extend_from_slice(&select(0x8000_0008));
        let mut p = Vec::new();
        for v in [0, 0, 0, 0] {
            push_i32(&mut p, v);
        }
        push_u32(&mut p, 4);
        for (x, y) in [
            (104i16, 104i16),
            (25_048, 16_040),
            (25_048, 15_900),
            (104, 0),
        ] {
            p.extend_from_slice(&x.to_le_bytes());
            p.extend_from_slice(&y.to_le_bytes());
        }
        body.extend_from_slice(&record(EMR_POLYGON16, &p));
        body.extend_from_slice(&ext_text_out_w((130, 100, 146, 117)));
        assert!(decode_emf(&build(&body)).is_none());
    }

    // -----------------------------------------------------------------
    // EMR_LINETO / EMR_CREATEPEN / EMR_INTERSECTCLIPRECT
    //
    // The three records `Test_Examples/pptx/
    // poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
    // slide 21's MSGraph chart preview uses that nothing else here does.
    // -----------------------------------------------------------------

    fn create_pen(handle: u32, style: u32, width: i32, rgb: [u8; 3]) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, handle);
        push_u32(&mut p, style);
        push_i32(&mut p, width);
        push_i32(&mut p, 0); // Width.y, unused by GDI
        push_u32(
            &mut p,
            u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16),
        );
        record(EMR_CREATEPEN, &p)
    }

    fn move_to(x: i32, y: i32) -> Vec<u8> {
        let mut p = Vec::new();
        push_i32(&mut p, x);
        push_i32(&mut p, y);
        record(EMR_MOVETOEX, &p)
    }

    fn line_to(x: i32, y: i32) -> Vec<u8> {
        let mut p = Vec::new();
        push_i32(&mut p, x);
        push_i32(&mut p, y);
        record(EMR_LINETO, &p)
    }

    fn intersect_clip_rect(l: i32, t: i32, r: i32, b: i32) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [l, t, r, b] {
            push_i32(&mut p, v);
        }
        record(EMR_INTERSECTCLIPRECT, &p)
    }

    /// A pen six device pixels wide: `96` logical units at the tests'
    /// own `1/16` world scale. Wide deliberately -- a one-pixel cosmetic
    /// stroke lands half on each side of a pixel boundary, so every
    /// pixel it touches is an antialiased blend and no exact colour
    /// assertion is possible. Six pixels leaves a saturated interior.
    const WIDE_PEN_LOGICAL: i32 = 96;

    #[test]
    fn a_create_pen_line_to_run_strokes_the_segment_it_names() {
        // A red horizontal rule across the middle of the background, as
        // MOVETOEX + LINETO -- the shape every gridline in the corpus
        // chart has.
        let mut body = background();
        body.extend_from_slice(&create_pen(2, PS_SOLID, WIDE_PEN_LOGICAL, [255, 0, 0]));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&move_to(1600, 8000));
        body.extend_from_slice(&line_to(23_600, 8000));
        let img = decode_emf(&build(&body)).expect("decodes");
        // World scale is 1/16, so logical y=8000 is device y=500 and the
        // rule runs from device x=100 to x=1475.
        assert_eq!(px(&img, 787, 500), [255, 0, 0, 255], "the rule is painted");
        assert_eq!(
            px(&img, 787, 520),
            [255, 255, 255, 255],
            "and nothing clear of it is"
        );
        assert_eq!(
            px(&img, 50, 500),
            [255, 255, 255, 255],
            "the rule starts where MOVETOEX put the current position"
        );
    }

    #[test]
    fn line_to_leaves_the_current_position_at_the_far_end() {
        // Two chained LINETOs with no MOVETOEX between them: the second
        // must start where the first ended, not back at the origin.
        let mut body = background();
        body.extend_from_slice(&create_pen(2, PS_SOLID, WIDE_PEN_LOGICAL, [0, 0, 255]));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&move_to(1600, 3200));
        body.extend_from_slice(&line_to(1600, 12_800));
        body.extend_from_slice(&line_to(23_600, 12_800));
        let img = decode_emf(&build(&body)).expect("decodes");
        assert_eq!(px(&img, 100, 400), [0, 0, 255, 255], "the vertical leg");
        assert_eq!(px(&img, 787, 800), [0, 0, 255, 255], "the horizontal leg");
        assert_eq!(
            px(&img, 787, 400),
            [255, 255, 255, 255],
            "the second leg must start at the first one's end, not at its start"
        );
    }

    #[test]
    fn a_zero_width_create_pen_is_one_device_pixel_whatever_the_transform() {
        // GDI's documented rule for width 0. Under the 1/16 world scale
        // a *scaled* interpretation would be a sixteenth of a pixel and
        // would all but vanish; assert the row is inked instead.
        let mut body = background();
        body.extend_from_slice(&create_pen(2, PS_SOLID, 0, [255, 0, 0]));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&move_to(1600, 8000));
        body.extend_from_slice(&line_to(23_600, 8000));
        let img = decode_emf(&build(&body)).expect("decodes");
        let hit = px(&img, 787, 500);
        assert_eq!(hit[0], 255, "red over white leaves the red channel full");
        assert!(
            hit[1] < 200 && hit[2] < 200,
            "a zero-width pen must still ink the row it crosses, got {hit:?}"
        );
    }

    #[test]
    fn a_null_create_pen_strokes_nothing() {
        let mut body = background();
        body.extend_from_slice(&create_pen(2, PS_NULL, 0, [255, 0, 0]));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&move_to(1600, 8000));
        body.extend_from_slice(&line_to(23_600, 8000));
        let img = decode_emf(&build(&body)).expect("decodes");
        assert_eq!(px(&img, 787, 500), [255, 255, 255, 255]);
    }

    #[test]
    fn refuses_a_create_pen_this_module_cannot_reproduce() {
        for (style, name) in [
            (1u32, "PS_DASH"),
            (2, "PS_DOT"),
            (3, "PS_DASHDOT"),
            (4, "PS_DASHDOTDOT"),
            (6, "PS_INSIDEFRAME"),
            (PS_GEOMETRIC, "a geometric-typed CreatePen"),
            (PS_JOIN_BEVEL, "a join-bearing CreatePen"),
        ] {
            let mut body = background();
            body.extend_from_slice(&create_pen(2, style, 1, [0, 0, 0]));
            assert!(
                decode_emf(&build(&body)).is_none(),
                "{name} paints ink this module cannot reproduce and must bail"
            );
        }
    }

    #[test]
    fn intersect_clip_rect_clips_what_follows_it() {
        // Clip to the left half in logical units, then stroke a rule
        // spanning the whole frame: only the left half may survive.
        let mut body = background();
        body.extend_from_slice(&create_pen(2, PS_SOLID, WIDE_PEN_LOGICAL, [255, 0, 0]));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&intersect_clip_rect(0, 0, 12_000, 16_192));
        body.extend_from_slice(&move_to(1600, 8000));
        body.extend_from_slice(&line_to(23_600, 8000));
        let img = decode_emf(&build(&body)).expect("decodes");
        assert_eq!(px(&img, 400, 500), [255, 0, 0, 255], "inside the clip");
        assert_eq!(
            px(&img, 1200, 500),
            [255, 255, 255, 255],
            "outside the clip -- the rule must be cut, not drawn through"
        );
    }

    #[test]
    fn intersect_clip_rect_intersects_rather_than_replacing() {
        // Two clips whose intersection is the top-left quadrant. A
        // second call that *replaced* the first would leave the rule
        // painted across the whole top half.
        let mut body = background();
        body.extend_from_slice(&create_pen(2, PS_SOLID, WIDE_PEN_LOGICAL, [255, 0, 0]));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&intersect_clip_rect(0, 0, 25_200, 8100));
        body.extend_from_slice(&intersect_clip_rect(0, 0, 12_000, 16_192));
        body.extend_from_slice(&move_to(1600, 4000));
        body.extend_from_slice(&line_to(23_600, 4000));
        let img = decode_emf(&build(&body)).expect("decodes");
        assert_eq!(px(&img, 400, 250), [255, 0, 0, 255]);
        assert_eq!(
            px(&img, 1200, 250),
            [255, 255, 255, 255],
            "the narrower clip must still apply after the wider one"
        );
    }

    #[test]
    fn refuses_an_intersect_clip_rect_under_a_rotating_transform() {
        // The image of an axis-aligned rectangle under a rotation is not
        // a rectangle; clipping to its bounding box would silently keep
        // ink GDI would have cut.
        let mut body = Vec::new();
        let mut p = Vec::new();
        for v in [0.0f32, 0.0625, -0.0625, 0.0, 0.0, 0.0] {
            push_f32(&mut p, v);
        }
        body.extend_from_slice(&record(EMR_SETWORLDTRANSFORM, &p));
        body.extend_from_slice(&intersect_clip_rect(0, 0, 12_000, 16_192));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn line_art_with_no_background_rectangle_still_decodes() {
        // The corpus chart's own shape: no background fill anywhere, a
        // grid of stroked rules covering several percent of the frame,
        // and a few small text records. The rectangle arm of the gate
        // cannot credit this; the painted-pixel arm must.
        let mut body = Vec::new();
        body.extend_from_slice(&set_world_transform(0.0625));
        body.extend_from_slice(&create_pen(2, PS_SOLID, 0, [0, 0, 0]));
        body.extend_from_slice(&select(2));
        for i in 0..40 {
            let y = 1000 + i * 400;
            body.extend_from_slice(&move_to(1600, y));
            body.extend_from_slice(&line_to(24_800, y));
        }
        body.extend_from_slice(&ext_text_out_w((130, 100, 146, 117)));
        assert!(
            decode_emf(&build(&body)).is_some(),
            "a stroked chart whose only missing ink is its axis labels must \
             render; requiring a 90% background rectangle refuses every \
             metafile drawn as line art"
        );
    }

    #[test]
    fn line_art_that_inks_less_than_it_omits_still_declines() {
        // The same forty rules -- comfortably past MIN_PAINTED_PIXELS --
        // but now a single text record whose declared area is larger
        // than everything they ink. What is missing is then the content
        // rather than its labels, so this must decline. The text stays
        // under MAX_OMITTED_INK of the frame so that this arm, and not
        // the omitted-ink ceiling, is what refuses it.
        let mut body = Vec::new();
        body.extend_from_slice(&set_world_transform(0.0625));
        body.extend_from_slice(&create_pen(2, PS_SOLID, 0, [0, 0, 0]));
        body.extend_from_slice(&select(2));
        for i in 0..40 {
            let y = 1000 + i * 400;
            body.extend_from_slice(&move_to(1600, y));
            body.extend_from_slice(&line_to(24_800, y));
        }
        body.extend_from_slice(&ext_text_out_w((0, 0, 600, 600)));
        assert!(decode_emf(&build(&body)).is_none());
    }

    #[test]
    fn a_three_rule_sketch_is_too_little_ink_to_carry_an_omission() {
        // Below MIN_PAINTED_PIXELS: three hairlines are a decoration,
        // not a drawing, so the same small label that a real chart may
        // omit must refuse here.
        let mut body = Vec::new();
        body.extend_from_slice(&set_world_transform(0.0625));
        body.extend_from_slice(&create_pen(2, PS_SOLID, 0, [0, 0, 0]));
        body.extend_from_slice(&select(2));
        for i in 0..3 {
            let y = 1000 + i * 400;
            body.extend_from_slice(&move_to(1600, y));
            body.extend_from_slice(&line_to(24_800, y));
        }
        body.extend_from_slice(&ext_text_out_w((130, 100, 146, 117)));
        assert!(decode_emf(&build(&body)).is_none());
    }

    // -----------------------------------------------------------------
    // Determinism and adversarial input
    // -----------------------------------------------------------------

    #[test]
    fn decoding_is_deterministic_across_calls() {
        let emf = build(&background());
        let a = decode_emf(&emf).expect("decodes");
        let b = decode_emf(&emf).expect("decodes");
        assert_eq!(a.premultiplied_rgba, b.premultiplied_rgba);
        assert_eq!((a.width, a.height), (b.width, b.height));
    }

    #[test]
    fn an_adversarial_header_cannot_ask_for_an_unbounded_canvas() {
        let mut h = header();
        // rclFrame of i32::MAX .01mm across.
        h[32..36].copy_from_slice(&i32::MAX.to_le_bytes());
        h[36..40].copy_from_slice(&i32::MAX.to_le_bytes());
        let mut emf = h;
        emf.extend_from_slice(&background());
        emf.extend_from_slice(&eof());
        if let Some(img) = decode_emf(&emf) {
            assert!(img.width <= MAX_CANVAS_SIDE && img.height <= MAX_CANVAS_SIDE);
        }
    }

    #[test]
    fn no_mutation_of_a_real_record_stream_can_panic_the_decoder() {
        // This decodes untrusted bytes embedded in a .pptx: malformed
        // input must degrade to "paint nothing", never unwind. Every arm
        // reads through `EmfCursor`'s bounds-checked `Option` reads and
        // the shared `record_end` bookkeeping -- but that is an argument,
        // not evidence, so exercise it.
        //
        // Deterministic (fixed xorshift, no `rand` dependency) so a
        // failure is reproducible rather than a flake.
        let mut body = background();
        for (i, rgb) in [[91u8, 155, 213], [237, 125, 49], [165, 165, 165]]
            .into_iter()
            .enumerate()
        {
            body.extend_from_slice(&create_brush(1, rgb));
            body.extend_from_slice(&select(1));
            let x0 = 3200 + (i as i16) * 160;
            body.extend_from_slice(&polypolygon16_rects(&[(x0, 8000, x0 + 144, 11_216)]));
        }
        // The LogPen, LineTo and clip-rectangle arms too: their pen
        // styles, widths, coordinates and rectangle bounds are all
        // mutable fields that must validate rather than panic.
        body.extend_from_slice(&intersect_clip_rect(0, 0, 25_200, 16_192));
        body.extend_from_slice(&create_pen(4, PS_SOLID, 0, [0, 0, 0]));
        body.extend_from_slice(&select(4));
        body.extend_from_slice(&move_to(1600, 8000));
        body.extend_from_slice(&line_to(23_600, 8000));
        body.extend_from_slice(&ext_text_out_w((130, 100, 146, 117)));
        let base = build(&body);

        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..4000 {
            let mut m = base.clone();
            // Record types, sizes, handle numbers, contour counts,
            // transform floats and coordinates all live in here, so this
            // reaches the length and enum validation on every arm.
            for _ in 0..(1 + next() as usize % 6) {
                let i = next() as usize % m.len();
                m[i] = (next() % 256) as u8;
            }
            // Truncation is the other classic: a record whose declared
            // size runs past the buffer.
            if next() % 3 == 0 {
                let keep = next() as usize % m.len();
                m.truncate(keep);
            }
            // Must return, either way -- the assertion is that this call
            // does not unwind.
            let _ = decode_emf(&m);
        }
    }
}
