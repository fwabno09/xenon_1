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
//! | `EMR_LINETO` (54) / `EMR_POLYLINETO16` (89) / `EMR_POLYBEZIERTO16` (88) | draw from the current position and leave it at their last point; pen only. The bezier form is a true cubic per `(control, control, end)` triple (see "Paths and the current position") |
//! | `EMR_FILLPATH` (62) / `EMR_STROKEPATH` (64) / `EMR_STROKEANDFILLPATH` (63) | paint and consume the path `EMR_ENDPATH` completed |
//! | `EMR_EXTTEXTOUTW` (84) | a label, painted in the face the caller's [`WmfFaces`] resolves (see "Text") |
//! | `EMR_STRETCHDIBITS` (81) | a bitmap, read by [`crate::wmf::read_dib_split`] and stretched onto its destination rectangle by [`crate::wmf::blit_dib_rop`] -- the same DIB reader and the same nearest-neighbour blit `META_DIBSTRETCHBLT` uses. `SRCCOPY`/`SRCAND`/`SRCPAINT`, `DIB_RGB_COLORS`, and a source rectangle anchored at the bitmap's own origin covering all of it (see [`paint_stretch_dibits`]). Every other form falls back to the bounded omission below |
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
//! | `EMR_CREATEPEN` (38) | `PS_SOLID`/`PS_NULL` `LogPen`s: width 0 is GDI's one-pixel cosmetic pen, any other width is logical units with round caps and joins. Dashed, dotted and inside-frame styles bail |
//! | `EMR_EXTCREATEFONTINDIRECTW` (82) | the `LogFont` a later `EMR_EXTTEXTOUTW` paints with (see "Text") |
//! | `EMR_SETPOLYFILLMODE` (19) | `ALTERNATE`(1)/`WINDING`(2) |
//! | `EMR_MOVETOEX` (27) | current position; inside a path bracket, also ends the current figure |
//! | `EMR_BEGINPATH` (59) / `EMR_ENDPATH` (60) / `EMR_CLOSEFIGURE` (61) / `EMR_ABORTPATH` (68) | the path bracket (see "Paths and the current position") |
//! | `EMR_SETTEXTCOLOR` (24) / `EMR_SETBKMODE` (18) / `EMR_SETTEXTALIGN` (22) | text state. `SETBKMODE` accepts `TRANSPARENT`/`OPAQUE` only; text paints under `TRANSPARENT` alone |
//! | `EMR_EXTSELECTCLIPRGN` (75) | `RGN_COPY` of a region holding **zero or one** rectangle. Multi-rect regions and the combining modes (`AND`/`OR`/`XOR`/`DIFF`) bail |
//! | `EMR_SETMETARGN` (28) | folds the current clip into the meta region and clears the clip -- MS-EMF's own wording, not an approximation |
//! | `EMR_INTERSECTCLIPRECT` (30) | intersects the clip with a logical rectangle, mapped to device space through the world transform when it is set (right and bottom edges excluded). A rotating or shearing transform bails |
//!
//! Every clip is applied the way `crate::wmf` applies its own: the canvas
//! is snapshotted before each painting record while a clip is active, and
//! whatever the record painted outside the clip is put back afterwards
//! (`crate::wmf::restore_outside_clip`, shared by both decoders). One
//! clipping mechanism around every painting record, rather than a mask
//! threaded into each paint helper; the clip region itself is part of the
//! DC state, saved and restored with it.
//!
//! **Parsed, validated, and painting nothing** -- state no painting
//! record here ever consults. Each is still *validated*, so "we ignored
//! it" never quietly becomes "we misread it":
//!
//! | Record | Why ignoring it is lossless |
//! |---|---|
//! | `EMR_SETBKCOLOR` (25) | the colour of an opaque text background or hatch gap. Text never paints under `OPAQUE` here and hatch brushes bail at creation, so nothing consults it |
//! | `EMR_SETROP2` (20) | `R2_COPYPEN`(13), GDI's own default, **only**. Every other binary raster op bails rather than silently painting as a plain copy |
//! | `EMR_SETSTRETCHBLTMODE` (21) | in-range enum only; consumed solely by the bitmap records this module does not paint |
//! | `EMR_SETLAYOUT` (115) | `LAYOUT_LTR`(0) only. `LAYOUT_RTL` mirrors the entire coordinate space -- honoring it silently is unthinkable, so it bails |
//! | `EMR_SETMITERLIMIT` (58) | miter limit; every pen this module accepts is stroked with `tiny-skia`'s own default limit, and no corpus pen uses a miter join at a sharp enough angle for the difference to be expressible |
//! | `EMR_SETICMMODE` (98) | colour-management mode; this module has no colour management to switch |
//! | `EMR_SETBRUSHORGEX` (13) | brush origin, which only affects pattern/hatch brushes -- and those bail at creation |
//! | `EMR_SETWINDOWEXTEX` (9) / `EMR_SETVIEWPORTEXTEX` (11) | read into the DC and consulted **only** under `MM_ANISOTROPIC`. Under `MM_TEXT` -- GDI's own default, and the map mode every metafile in this corpus but one plays back under -- GDI forces the window-to-viewport scale to 1:1 and reads neither extent, so there they are stored and never used. The window and viewport *origins* (10 and 12) are honoured in every mode, as GDI honours them. See [`DcState::page`] |
//! | `EMR_COMMENT` (70) | application-private or public comment data. MS-EMF's own documented behavior for a playback device is to ignore it (see "Dual EMF/EMF+", below) |
//!
//! # Coordinate mapping
//!
//! The one raster canvas represents the header's **`rclFrame`**, its
//! `.01mm` extent converted to device units by the header's own
//! `Device`/`Millimeters` pixel-per-millimetre ratio. Logical coordinates
//! reach that canvas through GDI's own two stages, in GDI's own order --
//! the world transform ([`DcState::world`]) and then the page-to-device
//! mapping ([`DcState::page`]), composed by [`DcState::to_device`] at
//! every point where geometry leaves logical space. Under `MM_TEXT` the
//! second stage is a translation by the window and viewport origins and
//! nothing else, and every metafile in this corpus places both at the
//! origin, so there world-transformed logical units *are* canvas pixels
//! one for one.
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
//! # Paths and the current position
//!
//! The **current position** is DC state in logical units, set by
//! `EMR_MOVETOEX` and saved/restored with the rest of the DC. `LINETO`,
//! `POLYLINETO16` and `POLYBEZIERTO16` draw from it, mapping it through
//! the world transform current *at that record*, and leave it at their own
//! last point.
//!
//! Between `EMR_BEGINPATH` and `EMR_ENDPATH` every drawing record adds to
//! the DC's path instead of painting: the three current-position records
//! extend the current figure (starting one at the current position if none
//! is open), and the polygon/polyline records each add whole figures.
//! Points are mapped to canvas pixels **as they are added**, GDI's own
//! device-space path, so a transform change mid-path moves only what comes
//! after it. `EMR_CLOSEFIGURE` closes the current figure; the next drawing
//! record starts a new one. Bezier segments are kept as true cubics and
//! rasterized by `tiny-skia` as curves -- never replaced by a polyline
//! through their control points.
//!
//! `EMR_FILLPATH` closes every open figure and fills with the current brush
//! and poly-fill mode; `EMR_STROKEPATH` strokes with the current pen and
//! leaves open figures open; `EMR_STROKEANDFILLPATH` closes, fills, then
//! strokes. Each consumes the path. Declines, rather than guesses: an
//! `ENDPATH` with no open bracket, painting with no completed path,
//! `CLOSEFIGURE` outside a bracket, a bezier count that is not a multiple
//! of 3, `SAVEDC`/`RESTOREDC` while a path exists (GDI saves the path
//! with the DC; that is not modeled), text or a bitmap inside a bracket,
//! and a bracket still open at `EMR_EOF`.
//!
//! # Text
//!
//! `EMR_EXTTEXTOUTW` paints. This module once skipped it, not because it
//! is hard -- the record carries the reference point, the UTF-16 string
//! and an explicit per-character advance array, so no shaping is needed
//! -- but because **this crate cannot reach a font**: ARCH-REQ-1 pins
//! `xenon-raster -> xenon-layout` as the whole outbound edge set, and the
//! bundled Carlito/Tinos/Cousine/Caladea bytes live in `xenon-core`,
//! above this crate. `crate::wmf` crossed that boundary first, without
//! inverting anything: the caller hands a [`WmfFaces`] resolver *down*
//! through `crate::render`'s image dispatch, and `xenon-core` implements
//! it with its own face policy. [`decode_emf`] now takes the same
//! parameter, and `xenon-core` passes it the same resolver it passes
//! `decode_wmf` -- so a metafile label resolves `Calibri` to Carlito, or
//! to the real host face under `XENON_HOST_FONTS=1`, exactly as body text
//! does. The glyphs are filled by `crate::wmf`'s own painter
//! (`paint_glyph_run`); only the record parsing and the coordinate
//! mapping are EMF's.
//!
//! Positions come from the record under the current world transform: the
//! reference point, then each character's own `Dx`. The em size is the
//! `LogFont`'s `-Height`. `TA_BASELINE` takes the reference `y` as the
//! baseline; `TA_TOP` (GDI's default) hangs the cell from it, one ascent
//! above the baseline in the painted face's metrics.
//!
//! # The bounded "omitted ink" exception
//!
//! Two kinds of record may still be **skipped rather than drawn**, under
//! the same two-sided gate `crate::wmf` established, and never on a file
//! where doing so could turn "a picture is the whole content" into a
//! blank canvas: an `EMR_EXTTEXTOUTW` whose form `paint_ext_text_w`
//! cannot paint faithfully (no face from the caller, an opaque
//! background, a centred, right- or bottom-aligned or update-CP
//! alignment, an option other than `ETO_NO_RECT`, a rotated, sheared or
//! flipped transform, a condensed, rotated, underlined or struck-out
//! font, or a character the face has no glyph for); and an
//! `EMR_STRETCHDIBITS` whose form [`paint_stretch_dibits`] cannot paint
//! faithfully (the list in its own doc comment). Such a record paints
//! nothing at all -- never half a label, never part of a bitmap -- and is
//! accounted exactly as every record of its kind was before that kind was
//! painted, so no file that decoded before declines because of its text
//! or its bitmaps.
//!
//! Bitmaps were in this bucket *unconditionally* until
//! [`paint_stretch_dibits`] existed, and the gate's second arm is what
//! that cost: `poi_at.ecodesign...elektronik`'s `ppt/media/image24.emf`
//! is three records -- header, one `EMR_STRETCHDIBITS`, EOF -- so its
//! bitmap *is* the content, the gate correctly refused the whole decode,
//! and slide 23 rendered as the undecodable-picture placeholder over what
//! PowerPoint draws as a 12-row data table. Painting the record is what
//! fixed it; the gate needed no change at all.
//!
//! The gate, checked once at `EMR_EOF`, applies only when something was
//! skipped, and then requires **both**:
//!
//! 1. some single **axis-aligned rectangular** brush fill covered at
//!    least [`MIN_PAINTED_COVERAGE`] of the frame, so a metafile whose
//!    only content is its skipped text or bitmaps (nothing painted
//!    underneath) still declines exactly as if the records had bailed on
//!    sight; and
//! 2. the skipped records' combined **self-declared** destination area is
//!    at most [`MAX_OMITTED_INK`] of the frame, so an EMF that is really
//!    just a wrapped bitmap declines rather than rendering as a bare
//!    coloured rectangle.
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
//! Every record type not named above, including: the path records that
//! turn a path into something other than ink (`SELECTCLIPPATH`/
//! `FLATTENPATH`/`WIDENPATH`), every curve and arc record other than
//! `POLYBEZIERTO16` (`ARC`/`ARCTO`/`CHORD`/`PIE`/`ELLIPSE`/`ROUNDRECT`/
//! `ANGLEARC`/`POLYBEZIER16`/`POLYDRAW16` and the 32-bit bezier forms),
//! `EMR_RECTANGLE`, the 32-bit `POLYGON`/`POLYLINE`/
//! `POLYPOLYGON`/`POLYPOLYLINE` forms (the corpus uses only the `16`
//! variants; admitting the 32-bit forms untested would be guessing at a
//! layout nothing here exercises), every raster/DIB record other than
//! `EMR_STRETCHDIBITS` (`STRETCHBLT`/`MASKBLT`/`PLGBLT`/
//! `SETDIBITSTODEVICE`/`ALPHABLEND`/`TRANSPARENTBLT`/`GRADIENTFILL` --
//! `EMR_STRETCHDIBITS` is the one the corpus actually contains, in two
//! EMFs of the nine it carries, and each of the rest needs its own
//! source-rectangle, mask or blend model), the remaining clip records (`EXCLUDECLIPRECT`/
//! `OFFSETCLIPRGN`), the region-paint records
//! (`FILLRGN`/`FRAMERGN`/`INVERTRGN`/`PAINTRGN`), every map mode but
//! `MM_TEXT` and `MM_ANISOTROPIC` (see [`DcState::page`] for why
//! `MM_ISOTROPIC` and the metric modes are refused rather than
//! approximated), `EMR_SCALEVIEWPORTEXTEX`/`EMR_SCALEWINDOWEXTEX`,
//! the whole palette and colour-space family,
//! `CREATEMONOBRUSH`/`CREATEDIBPATTERNBRUSHPT`,
//! `EMR_EXTTEXTOUTA`, `EMR_SMALLTEXTOUT`, both `POLYTEXTOUT` forms, and
//! `EMR_SETPIXELV`.
//!
//! `EMR_BITBLT` (76) is the single, narrow exception in that list: it is
//! accepted **only** for the raster operation `0x00AA0029` -- ROP3 `D`,
//! "leave the destination alone" -- which real GDI+ writers emit as a
//! trailing no-op. Every other raster operation bails.

use crate::backend::{ImageCrop, ImagePaint};
use crate::wmf::WmfFaces;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

// ---------------------------------------------------------------------
// MS-EMF constants. Transcribed from the specification, each named at
// its use site so a wrong number is a visible wrong name rather than a
// silent magic constant.
// ---------------------------------------------------------------------

/// `EMR_SETMAPMODE`'s `MM_TEXT`: GDI's own default map mode, in which
/// logical units are device units 1:1 and the window/viewport *extents*
/// are not consulted at all. Every metafile in this corpus but one plays
/// back under it.
const MM_TEXT: u32 = 1;
/// `MM_ANISOTROPIC`: the one mode that uses the extents, as an
/// independent per-axis `viewport_ext / window_ext` ratio. See
/// [`DcState::page`].
const MM_ANISOTROPIC: u32 = 8;

const EMR_HEADER: u32 = 1;
const EMR_SETWINDOWEXTEX: u32 = 9;
const EMR_SETWINDOWORGEX: u32 = 10;
const EMR_SETVIEWPORTEXTEX: u32 = 11;
const EMR_SETVIEWPORTORGEX: u32 = 12;
const EMR_SETBRUSHORGEX: u32 = 13;
const EMR_EOF: u32 = 14;
const EMR_SETMAPMODE: u32 = 17;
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
const EMR_BEGINPATH: u32 = 59;
const EMR_ENDPATH: u32 = 60;
const EMR_CLOSEFIGURE: u32 = 61;
const EMR_FILLPATH: u32 = 62;
const EMR_STROKEANDFILLPATH: u32 = 63;
const EMR_STROKEPATH: u32 = 64;
const EMR_ABORTPATH: u32 = 68;
const EMR_COMMENT: u32 = 70;
const EMR_EXTSELECTCLIPRGN: u32 = 75;
const EMR_BITBLT: u32 = 76;
const EMR_STRETCHDIBITS: u32 = 81;
const EMR_EXTCREATEFONTINDIRECTW: u32 = 82;
const EMR_EXTTEXTOUTW: u32 = 84;
const EMR_POLYGON16: u32 = 86;
const EMR_POLYLINE16: u32 = 87;
const EMR_POLYBEZIERTO16: u32 = 88;
const EMR_POLYLINETO16: u32 = 89;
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

/// `SETTEXTALIGN` values [`paint_ext_text_w`] paints: `TA_LEFT` with
/// `TA_TOP` (0, GDI's default) or `TA_BASELINE` (24). Every other bit --
/// `TA_UPDATECP`, `TA_RIGHT`/`TA_CENTER`, `TA_BOTTOM`, `TA_RTLREADING` --
/// is refused.
const TA_TOP_LEFT: u32 = 0;
const TA_BASELINE: u32 = 24;

/// `EMR_EXTTEXTOUTW.iGraphicsMode`: `GM_COMPATIBLE` / `GM_ADVANCED`.
const GM_COMPATIBLE: u32 = 1;
const GM_ADVANCED: u32 = 2;

/// `ExtTextOut` option: the record carries no `Rectangle` field at all.
/// The only option bit [`paint_ext_text_w`] accepts; `ETO_OPAQUE`,
/// `ETO_CLIPPED`, `ETO_GLYPH_INDEX`, `ETO_PDY`, `ETO_RTLREADING` and the
/// rest each change what or where the record paints, and are refused.
const ETO_NO_RECT: u32 = 0x0100;

/// `LOGFONT.Weight` at or above which GDI's font mapper picks a bold face
/// -- the same `FW_BOLD` threshold `crate::wmf` uses.
const FW_BOLD: i32 = 700;

/// ROP3 `0x00AA0029` is the boolean expression `D` -- "the destination
/// unchanged". The one raster operation [`decode_emf`] accepts on
/// `EMR_BITBLT`, because painting nothing is exactly right.
const ROP3_DEST_ONLY: u32 = 0x00AA_0029;

/// `EMR_STRETCHDIBITS.UsageSrc`: the color table in the record's own
/// `BITMAPINFOHEADER` holds literal `RGBQUAD`s. The alternative,
/// `DIB_PAL_COLORS` (1), makes every table entry an index into the
/// *device context's* currently selected logical palette -- state this
/// module does not track at all (the whole palette record family bails
/// on sight), so such a bitmap has no colors to resolve and is declined
/// rather than resolved against a guessed palette.
const DIB_RGB_COLORS: u32 = 0;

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

/// The farthest from the canvas origin, in canvas pixels, any point this
/// module rasterizes may lie. Real content sits within a few canvases of
/// the frame; this bound exists because `tiny-skia` itself does not
/// tolerate unbounded geometry. Measured, not assumed: random polygons
/// filled on a corpus-sized canvas trip its scan converter's internal
/// consistency checks at coordinate magnitudes of `1e10` and above, and
/// fill cleanly at `1e8`. A hostile world transform reaches `1e10` easily.
const MAX_CANVAS_COORD: f32 = 1_048_576.0;

/// The widest pen [`pen_stroke`] will stroke with, in multiples of the
/// canvas's own `width + height`. Real pens are a few pixels; anything
/// near this is a corrupt or hostile width, refused rather than rasterized.
const MAX_PEN_WIDTH_CANVASES: f32 = 1.0;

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

    /// [`Self::apply`] for a point about to become canvas geometry: `None`
    /// -- decline -- when the result lies more than [`MAX_CANVAS_COORD`]
    /// pixels from the origin (or is not finite). Every point this module
    /// hands `tiny-skia` goes through here.
    fn apply_checked(self, x: f32, y: f32) -> Option<(f32, f32)> {
        let (cx, cy) = self.apply(x, y);
        if cx.abs() <= MAX_CANVAS_COORD && cy.abs() <= MAX_CANVAS_COORD {
            Some((cx, cy))
        } else {
            refuse("a point maps absurdly far outside the canvas")
        }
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
    /// An `EMR_EXTCREATEFONTINDIRECTW` font, or a stock font. `None` is a
    /// font [`paint_ext_text_w`] cannot paint with (a stock font, which
    /// names no face; or a `LogFont` too short to read) -- selecting one
    /// is still legal, and still occupies the object-table slot the font
    /// really holds, so a later select can never resolve to a stale pen or
    /// brush. Only *drawing* with it refuses.
    Font(Option<FontState>),
}

/// One `EMR_EXTCREATEFONTINDIRECTW` `LogFont`, reduced to the fields
/// [`paint_ext_text_w`] uses or refuses on -- the EMF twin of
/// `crate::wmf`'s own `FontState`, copied out of the object table at
/// select time for the same reason. Nothing is refused at creation: a
/// metafile may create fonts it never draws with.
#[derive(Clone, Copy)]
struct FontState {
    /// Raw `LogFont.Height`. Negative is the em size and the only form
    /// painted.
    height: i32,
    /// `LogFont.Width`; nonzero condenses or widens every glyph and is
    /// refused.
    width: i32,
    /// `LogFont.Escapement` / `Orientation`, tenths of a degree. Nonzero
    /// is refused.
    escapement: i32,
    orientation: i32,
    /// `Underline` or `StrikeOut` set; refused (GDI draws those rules from
    /// the selected face's own metrics).
    decorated: bool,
    /// The face bytes the caller's [`WmfFaces`] resolved for the
    /// `FaceName`, weight and slope, or `None` if it had none.
    face: Option<&'static [u8]>,
}

impl FontState {
    /// Parses a `LogFont` (MS-EMF 2.2.13): five `i32`s, eight bytes, then
    /// a 32-`WCHAR` `FaceName`. `None` when the record is too short to
    /// hold one.
    fn read(cur: &mut EmfCursor<'_>, faces: &dyn WmfFaces) -> Option<Self> {
        let height = cur.i32_le()?;
        let width = cur.i32_le()?;
        let escapement = cur.i32_le()?;
        let orientation = cur.i32_le()?;
        let weight = cur.i32_le()?;
        let flags = cur.take(8)?;
        let (italic, underline, strike_out) = (flags[0], flags[1], flags[2]);
        let name_units: Vec<u16> = cur
            .take(64)?
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .take_while(|&u| u != 0)
            .collect();
        // A face name that is not valid UTF-16 resolves to no face, so it
        // refuses at draw time rather than being matched on a guess.
        let face = String::from_utf16(&name_units)
            .ok()
            .and_then(|name| faces.face(&name, weight >= FW_BOLD, italic != 0));
        Some(Self {
            height,
            width,
            escapement,
            orientation,
            decorated: underline != 0 || strike_out != 0,
            face,
        })
    }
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
    /// The clip region set by `EMR_EXTSELECTCLIPRGN` and narrowed by
    /// `EMR_INTERSECTCLIPRECT`, as a **half-open** device-unit rectangle
    /// `(left, top, right, bottom)` -- GDI's own region convention, which
    /// excludes the right and bottom edges. `None` is "no clip", not "an
    /// empty clip"; an empty region (`left >= right` or `top >= bottom`)
    /// is representable and paints nothing. Part of the `Copy` DC state,
    /// so `EMR_SAVEDC`/`EMR_RESTOREDC` save and restore it with everything
    /// else, as GDI does.
    clip: Option<(i32, i32, i32, i32)>,
    /// The meta region, which `EMR_SETMETARGN` folds the clip into. The
    /// effective clip is the intersection of the two.
    meta_clip: Option<(i32, i32, i32, i32)>,
    /// The selected font; `None` when the selected font is not one
    /// [`paint_ext_text_w`] can paint (GDI's own default is the stock
    /// `SYSTEM_FONT`, which names no face).
    font: Option<FontState>,
    /// `EMR_SETTEXTCOLOR`'s colour. GDI's default is black.
    text_color: [u8; 3],
    /// `EMR_SETBKMODE`. GDI's default is `OPAQUE`, which is *not* a mode
    /// text paints under here (an opaque text background is refused), so
    /// a stream that draws text without ever setting `TRANSPARENT` falls
    /// back rather than painting the wrong thing.
    bk_mode: u32,
    /// `EMR_SETTEXTALIGN`. GDI's default is `TA_LEFT | TA_TOP` (0).
    text_align: u32,
    /// `EMR_SETMAPMODE`'s mode, defaulting to GDI's own [`MM_TEXT`].
    /// Only [`MM_TEXT`] and [`MM_ANISOTROPIC`] are accepted; see
    /// [`Self::page`], which is where this is resolved into a transform.
    map_mode: u32,
    /// `EMR_SETWINDOWORGEX` / `EMR_SETWINDOWEXTEX` and their
    /// `EMR_SETVIEWPORT*` counterparts, each as GDI's `POINTL`/`SIZEL`
    /// pair. GDI's documented defaults are both origins at the origin and
    /// both extents one unit, which together are the identity mapping --
    /// so a stream that sets none of them maps exactly as this module did
    /// before any of this existed.
    window_org: (i32, i32),
    window_ext: (i32, i32),
    viewport_org: (i32, i32),
    viewport_ext: (i32, i32),
}

impl Default for DcState {
    /// GDI's documented stock defaults for a fresh device context:
    /// `BLACK_PEN` (solid, cosmetic, black), `WHITE_BRUSH`, `ALTERNATE`
    /// poly-fill mode, identity world transform, no clip.
    fn default() -> Self {
        Self {
            world: Xform::IDENTITY,
            map_mode: MM_TEXT,
            window_org: (0, 0),
            window_ext: (1, 1),
            viewport_org: (0, 0),
            viewport_ext: (1, 1),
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
            font: None,
            text_color: [0, 0, 0],
            bk_mode: BKMODE_OPAQUE,
            text_align: TA_TOP_LEFT,
        }
    }
}

impl DcState {
    /// The **page-to-device** stage of GDI's coordinate pipeline.
    /// Logical coordinates reach device units through the world
    /// transform ([`Self::world`]) first and this mapping second, which
    /// is GDI's own order; [`Self::to_device`] is the composition.
    /// `None` -- decline the whole decode -- for a mapping this module
    /// will not guess at.
    ///
    /// **[`MM_TEXT`]**, GDI's default, forces the window-to-viewport
    /// *scale* to 1:1 and consults neither extent. That is why
    /// `EMR_SETWINDOWEXTEX` can be read and discarded: four metafiles in
    /// this corpus set a window extent while in `MM_TEXT` -- the largest
    /// asking for `55594x35661` logical units -- and PowerPoint's own
    /// render of each maps 1:1 regardless. The *origins* are a different
    /// matter: GDI translates by them in every map mode including
    /// `MM_TEXT`, so they are honoured here. All four of those files
    /// place both origins at `(0, 0)`, so that correction is the
    /// identity on this corpus and is made for the semantics rather than
    /// for a measured difference.
    ///
    /// **[`MM_ANISOTROPIC`]** is the mode that actually uses the
    /// extents, as the independent per-axis ratio
    /// `viewport_ext / window_ext`. One metafile in the corpus uses it
    /// (`Test_Examples/pptx/poi_KEY02.pptx`'s `ppt/media/image5.emf`,
    /// mapping a `1824x654` window onto a `608x218` viewport -- a
    /// uniform third), and before this existed the whole file declined
    /// on the `EMR_SETMAPMODE` record and the slide got a placeholder
    /// where its logo belongs.
    ///
    /// **Every other documented mode bails.** `MM_ISOTROPIC` (7) is the
    /// near miss and is refused rather than approximated: GDI adjusts
    /// one of the two extents so that a logical unit is the same
    /// physical length on both axes, and *which* extent it adjusts and
    /// how it positions the result is behaviour this module would be
    /// inventing. The metric modes (`MM_LOMETRIC` 2 through `MM_TWIPS`
    /// 6) each fix a logical unit to a physical length, which needs the
    /// output device's real resolution rather than the nominal
    /// millimetre ratio in this file's own header.
    fn page(&self) -> Option<Xform> {
        let (sx, sy) = match self.map_mode {
            MM_TEXT => (1.0f32, 1.0f32),
            MM_ANISOTROPIC => {
                // A zero window extent is a division by zero, and the
                // infinity it yields would multiply through every
                // mapped coordinate before `MAX_CANVAS_COORD` could
                // catch it. It is not a mapping, so decline.
                if self.window_ext.0 == 0 || self.window_ext.1 == 0 {
                    return refuse("a zero window extent under MM_ANISOTROPIC");
                }
                (
                    self.viewport_ext.0 as f32 / self.window_ext.0 as f32,
                    self.viewport_ext.1 as f32 / self.window_ext.1 as f32,
                )
            }
            _ => return refuse("a map mode this module does not implement"),
        };
        // Both scales are ratios of non-zero `i32`s, so neither can be
        // NaN or infinite. This is the cheap proof of that rather than a
        // comment asserting it, and it is load-bearing: every coordinate
        // the module maps is multiplied by these.
        if !(sx.is_finite() && sy.is_finite()) {
            return refuse("a window-to-viewport ratio that is not finite");
        }
        Some(Xform {
            m11: sx,
            m12: 0.0,
            m21: 0.0,
            m22: sy,
            dx: self.viewport_org.0 as f32 - self.window_org.0 as f32 * sx,
            dy: self.viewport_org.1 as f32 - self.window_org.1 as f32 * sy,
        })
    }

    /// Logical units to device units: the world transform, then
    /// [`Self::page`], in GDI's own order. Every point this module maps
    /// out of logical space goes through here, so a mapping [`Self::page`]
    /// declines can never reach the rasterizer.
    fn to_device(&self) -> Option<Xform> {
        Some(self.world.then(self.page()?))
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
        0x8000_000A..=0x8000_000E | 0x8000_0010 | 0x8000_0011 => Some(GdiObject::Font(None)),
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

/// GDI's region intersection of two half-open rectangles. Disjoint inputs
/// give an empty (never an inverted-and-reinterpreted) region.
fn intersect_rect(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

/// The effective clip -- meta region intersected with the clip region --
/// in half-open device units, or `None` when nothing is clipped.
fn effective_clip(dc: &DcState) -> Option<(i32, i32, i32, i32)> {
    match (dc.meta_clip, dc.clip) {
        (None, None) => None,
        (Some(r), None) | (None, Some(r)) => Some(r),
        (Some(a), Some(b)) => Some(intersect_rect(a, b)),
    }
}

/// The effective clip in canvas pixels, for
/// [`crate::wmf::restore_outside_clip`] -- the clipping design `crate::wmf`
/// uses, applied here the same way (see [`record_paints`]). `None` when
/// nothing is clipped, or when the clip leaves the whole canvas visible
/// (clipping is then the identity, and skipped). `Some(None)` for an empty
/// clip: the record is undone entirely. Device units reach the canvas
/// through `to_canvas`, exactly as painted geometry does; the result is
/// clamped to the canvas, which is exact (nothing outside it is ever
/// painted) and keeps what reaches `tiny-skia` bounded.
fn clip_px(dc: &DcState, to_canvas: Xform, canvas_w: u32, canvas_h: u32) -> Option<Option<Rect>> {
    let r = effective_clip(dc)?;
    let (w, h) = (canvas_w as f32, canvas_h as f32);
    let (x0, y0) = to_canvas.apply(r.0 as f32, r.1 as f32);
    let (x1, y1) = to_canvas.apply(r.2 as f32, r.3 as f32);
    let clamp_to = |v: f32, hi: f32| if v.is_finite() { v.clamp(0.0, hi) } else { 0.0 };
    let (left, right) = (clamp_to(x0.min(x1), w), clamp_to(x0.max(x1), w));
    let (top, bottom) = (clamp_to(y0.min(y1), h), clamp_to(y0.max(y1), h));
    // An inverted (empty) region maps to an inverted rectangle; ordering
    // the corners above must not turn it back into a real one.
    if r.0 >= r.2 || r.1 >= r.3 {
        return Some(None);
    }
    if left <= 0.0 && top <= 0.0 && right >= w && bottom >= h {
        return None;
    }
    Some(Rect::from_ltrb(left, top, right, bottom).filter(|r| r.width() > 0.0 && r.height() > 0.0))
}

/// What [`decode_emf`] keeps of the canvas while a clipped record paints:
/// the `crate::wmf` design (snapshot before, put back outside the clip
/// after), keeping only the pixels that will be put back.
///
/// That matters here in a way it does not for WMF. An EMF canvas is up to
/// 2048 x 2048, and real writers clip nearly every record to a rectangle
/// a few pixels inside the frame (`poi_bug54570` does it 56 times, twice
/// over since the preview gate decodes too), so copying the whole canvas
/// per record cost more than the rest of that file's decode put together.
/// The bands outside such a clip are a few rows and columns.
enum ClipSnapshot {
    /// A clip on whole canvas pixels -- every clip on an unclamped canvas,
    /// since clips are device-pixel rectangles: exactly the pixels outside
    /// `x0..x1 x y0..y1`, in row order.
    Bands {
        x0: usize,
        x1: usize,
        y0: usize,
        y1: usize,
        saved: Vec<u8>,
    },
    /// Anything else -- an empty clip, or fractional edges on a canvas the
    /// size clamp rescaled: the whole canvas, put back through
    /// [`crate::wmf::restore_outside_clip`].
    Whole { rect: Option<Rect>, before: Vec<u8> },
}

impl ClipSnapshot {
    fn take(pm: &Pixmap, rect: Option<Rect>) -> Self {
        if let Some((x0, x1, y0, y1)) = rect.and_then(|r| whole_pixel_span(pm, r)) {
            let (w, h) = (pm.width() as usize, pm.height() as usize);
            let (stride, data) = (w * 4, pm.data());
            let mut saved = Vec::with_capacity((h - (y1 - y0)) * stride + (y1 - y0) * (w - (x1 - x0)) * 4);
            saved.extend_from_slice(&data[..y0 * stride]);
            for y in y0..y1 {
                saved.extend_from_slice(&data[y * stride..y * stride + x0 * 4]);
                saved.extend_from_slice(&data[y * stride + x1 * 4..(y + 1) * stride]);
            }
            saved.extend_from_slice(&data[y1 * stride..]);
            return Self::Bands { x0, x1, y0, y1, saved };
        }
        Self::Whole {
            rect,
            before: pm.data().to_vec(),
        }
    }

    fn restore(self, pm: &mut Pixmap) -> Option<()> {
        match self {
            Self::Bands { x0, x1, y0, y1, saved } => {
                let stride = pm.width() as usize * 4;
                let data = pm.data_mut();
                let len = data.len();
                let mut from = saved.as_slice();
                let mut put_back = |range: std::ops::Range<usize>| {
                    let (head, rest) = from.split_at(range.len());
                    data[range].copy_from_slice(head);
                    from = rest;
                };
                put_back(0..y0 * stride);
                for y in y0..y1 {
                    put_back(y * stride..y * stride + x0 * 4);
                    put_back(y * stride + x1 * 4..(y + 1) * stride);
                }
                put_back(y1 * stride..len);
                Some(())
            }
            Self::Whole { rect, before } => crate::wmf::restore_outside_clip(pm, Some(&before), rect),
        }
    }
}

/// `rect` as whole canvas pixels `(x0, x1, y0, y1)`, clamped to the
/// canvas, when all four edges lie on pixel boundaries and it is not
/// empty; `None` otherwise.
fn whole_pixel_span(pm: &Pixmap, r: Rect) -> Option<(usize, usize, usize, usize)> {
    let edges = [r.left(), r.top(), r.right(), r.bottom()];
    if !(r.width() > 0.0 && r.height() > 0.0) || edges.iter().any(|e| e.fract() != 0.0) {
        return None;
    }
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let px = |v: f32, hi: usize| (v.max(0.0) as usize).min(hi);
    let (x0, x1) = (px(r.left(), w), px(r.right(), w));
    let (y0, y1) = (px(r.top(), h), px(r.bottom(), h));
    (x0 <= x1 && y0 <= y1).then_some((x0, x1, y0, y1))
}

/// Whether record `record_type` can put ink on the canvas -- the records
/// [`decode_emf`] brackets with a canvas snapshot and
/// [`crate::wmf::restore_outside_clip`] while a clip is active, the design
/// `crate::wmf` established for `META_INTERSECTCLIPRECT`. Every other
/// record only changes DC, path or object-table state.
///
/// **A new painting arm must be added here**, or it would paint straight
/// through an active clip. `every_painting_record_honors_an_empty_clip`
/// pins each record listed.
fn record_paints(record_type: u32) -> bool {
    matches!(
        record_type,
        EMR_POLYGON16
            | EMR_POLYLINE16
            | EMR_POLYPOLYGON16
            | EMR_POLYPOLYLINE16
            | EMR_LINETO
            | EMR_POLYLINETO16
            | EMR_POLYBEZIERTO16
            | EMR_FILLPATH
            | EMR_STROKEPATH
            | EMR_STROKEANDFILLPATH
            | EMR_EXTTEXTOUTW
            | EMR_STRETCHDIBITS
    )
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
            contour.push(world.apply_checked(f32::from(x), f32::from(y))?);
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
                    None,
                );
            }
        }
    }
    if let Some((paint, stroke)) = pen_stroke(dc, pm)? {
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
                pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    }
    Some(largest_rect_fill)
}

/// The selected pen as a `tiny-skia` paint and stroke: `Some(None)` for
/// `PS_NULL` (selected, strokes nothing), and `None` -- decline -- for a
/// pen wider than [`MAX_PEN_WIDTH_CANVASES`] canvases. `PS_COSMETIC` is
/// exactly one device pixel; `PS_GEOMETRIC` widths scale by
/// [`Xform::pen_scale`] of the whole logical-to-device mapping current
/// *when the stroke happens* ([`DcState::to_device`] -- a geometric pen's
/// width is in logical units, so the page mapping scales it exactly as it
/// scales the path), never less than one pixel.
fn pen_stroke(dc: &DcState, pm: &Pixmap) -> Option<Option<(Paint<'static>, Stroke)>> {
    let PenState::Solid {
        cosmetic,
        width_logical,
        rgb,
        cap,
        join,
    } = dc.pen
    else {
        return Some(None);
    };
    let width = if cosmetic {
        1.0
    } else {
        (width_logical as f32 * dc.to_device()?.pen_scale()).max(1.0)
    };
    // A pen wider than the picture itself is not something a real writer
    // emits, and a huge one is exactly what trips `tiny-skia`'s own
    // scan-converter consistency checks (the path fuzz below found it: a
    // mutated `EXTCREATEPEN` width of 0xE0000004). Refuse it rather than
    // hand the rasterizer geometry it cannot represent.
    let canvas_span = (pm.width() + pm.height()) as f32;
    if !(width.is_finite() && width <= MAX_PEN_WIDTH_CANVASES * canvas_span) {
        return refuse("pen wider than the canvas");
    }
    let stroke = Stroke {
        width,
        line_cap: cap,
        line_join: join,
        ..Stroke::default()
    };
    Some(Some((solid_paint(rgb), stroke)))
}

// ---------------------------------------------------------------------
// Paths and the current position (module doc comment's "Paths")
// ---------------------------------------------------------------------

/// One element of a path, **already mapped to canvas pixels** by the
/// world transform current when the record that added it was played --
/// GDI's own rule: a path is stored in device space as it is built, so a
/// later `EMR_SETWORLDTRANSFORM` moves what is added after it, never what
/// is already there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PathSeg {
    /// Starts a figure.
    Move((f32, f32)),
    Line((f32, f32)),
    /// A true cubic Bezier: two control points, then the end point. Never
    /// flattened here -- `tiny-skia` rasterizes the curve itself.
    Cubic((f32, f32), (f32, f32), (f32, f32)),
    /// `EMR_CLOSEFIGURE`: a straight edge back to the figure's start.
    Close,
}

/// The path state of the device context: GDI's own three states.
enum PathState {
    /// No path. Drawing records paint.
    Idle,
    /// Between `EMR_BEGINPATH` and `EMR_ENDPATH`: every drawing record adds
    /// to `segs` instead of painting. `figure_open` is whether a figure is
    /// in progress -- when it is not, the next current-position record
    /// (`LINETO`/`POLYLINETO16`/`POLYBEZIERTO16`) first starts one with a
    /// [`PathSeg::Move`] at the current position.
    Open { segs: Vec<PathSeg>, figure_open: bool },
    /// `EMR_ENDPATH` closed the bracket; the path waits for
    /// `EMR_FILLPATH`/`STROKEPATH`/`STROKEANDFILLPATH`, which consume it.
    /// Drawing records paint normally again meanwhile.
    Closed(Vec<PathSeg>),
}

/// A `tiny-skia` path from path elements. `close_all` closes every figure
/// left open -- what `EMR_FILLPATH` and `EMR_STROKEANDFILLPATH` do before
/// painting, and what `EMR_STROKEPATH` does not. `None` for a path with
/// no drawable geometry (empty, or only moves), which paints nothing.
fn build_path(segs: &[PathSeg], close_all: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let mut open = false;
    for seg in segs {
        match *seg {
            PathSeg::Move(p) => {
                if close_all && open {
                    pb.close();
                }
                pb.move_to(p.0, p.1);
                open = true;
            }
            PathSeg::Line(p) => pb.line_to(p.0, p.1),
            PathSeg::Cubic(c1, c2, p) => pb.cubic_to(c1.0, c1.1, c2.0, c2.1, p.0, p.1),
            PathSeg::Close => {
                pb.close();
                open = false;
            }
        }
    }
    if close_all && open {
        pb.close();
    }
    pb.finish()
}

/// Paints path elements: the fill first (current brush, current poly-fill
/// mode, every figure closed), then the outline (current pen) -- GDI's own
/// order for `StrokeAndFillPath`. The outline closes open figures only
/// when the path is also filled, which is exactly the difference between
/// `EMR_STROKEANDFILLPATH` and `EMR_STROKEPATH`.
fn paint_path(
    pm: &mut Pixmap,
    dc: &DcState,
    segs: &[PathSeg],
    fill: bool,
    stroke: bool,
) -> Option<()> {
    if fill {
        if let BrushState::Solid { rgb } = dc.brush {
            if let Some(path) = build_path(segs, true) {
                pm.fill_path(
                    &path,
                    &solid_paint(rgb),
                    fill_rule_for(dc.poly_fill_mode),
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    if stroke {
        if let Some((paint, pen)) = pen_stroke(dc, pm)? {
            if let Some(path) = build_path(segs, fill) {
                pm.stroke_path(&path, &paint, &pen, Transform::identity(), None);
            }
        }
    }
    Some(())
}

/// The polygon/polyline records inside a path bracket: each contour
/// becomes its own figure (closed for the polygon forms, open for the
/// polyline forms) instead of painting. None of them uses or moves the
/// current position, so the next current-position record starts a fresh
/// figure from it.
fn add_contours_to_path(segs: &mut Vec<PathSeg>, figure_open: &mut bool, contours: &[Vec<(f32, f32)>], closed: bool) {
    for contour in contours {
        let Some((&first, rest)) = contour.split_first() else {
            continue;
        };
        segs.push(PathSeg::Move(first));
        segs.extend(rest.iter().map(|&pt| PathSeg::Line(pt)));
        if closed {
            segs.push(PathSeg::Close);
        }
    }
    *figure_open = false;
}

/// Paints one `EMR_STRETCHDIBITS` record's bitmap (MS-EMF 2.3.1.7).
///
/// `record` is the whole record, parameters included: `offBmiSrc` and
/// `offBitsSrc` are offsets from the record's own start, and the record
/// does not require the header and the pixel array to be adjacent. Both
/// slices are cut from `record` and so are bounded by it exactly as every
/// other arm is bounded by `params`.
///
/// The bitmap itself is read by [`crate::wmf::read_dib_split`] and
/// painted by [`crate::wmf::blit_dib_rop`] -- the same DIB reader and the
/// same nearest-neighbour stretch `META_DIBSTRETCHBLT` uses. **The
/// nearest-neighbour sampling is a measured choice carried over with it,
/// not a default**: `blit_dib_rop`'s own comment records that bicubic and
/// bilinear both measured *worse* on the fixture that motivated it.
///
/// What is EMF's own, and therefore lives here: the record's two
/// rectangles, and the world transform they pass through.
///
/// # The source-to-destination mapping
///
/// GDI maps the source rectangle `(xSrc, ySrc, cxSrc, cySrc)` in the
/// bitmap onto the destination rectangle `(xDest, yDest, cxDest, cyDest)`
/// in logical space, at the scale `cxDest/cxSrc` by `cyDest/cySrc`.
///
/// This arm admits only a source rectangle anchored at the bitmap's own
/// origin (`xSrc == ySrc == 0`) that covers all of it (`cxSrc >= Width`,
/// `cySrc >= Height`). That is every record in the corpus, and it is what
/// keeps the mapping provable rather than guessed: a source rectangle
/// offset into the bitmap would have to resolve `ySrc` against a
/// *bottom-up* DIB's origin, which is its bottom-left corner, and nothing
/// here exercises that. A source rectangle *larger* than the bitmap is
/// admitted because the corpus contains one -- `image24.emf` declares
/// `cxSrc` 496 for a 493-wide bitmap -- and it needs no guess at all: the
/// record states the scale, the bitmap supplies the pixels it has, and
/// the remainder of the destination is simply never written, which is
/// GDI's own behaviour and is subtractive either way.
///
/// **The obvious alternative was measured and is worse.** Clamping the
/// source rectangle to the bitmap and stretching those pixels across the
/// *whole* destination -- `right = xDest + cxDest` rather than the
/// record's own scale -- is a 0.6% horizontal stretch on that file, and
/// it measured `blur_abs` 3.898 / SSIM 0.796 against PowerPoint's own
/// render of slide 23, where the rule above measures 3.146 / 0.822. The
/// two rules coincide wherever `cxSrc == Width`, which is every other
/// corpus record, so that A/B moves exactly the one file that
/// distinguishes them.
///
/// So the bitmap's own `Width x Height` lands at `(xDest, yDest)` scaled
/// by the record's stated factors, which is always inside the destination
/// rectangle and never fabricates a pixel the file does not carry.
///
/// # Refused, and then accounted as omitted ink by the caller
///
/// A `UsageSrc` other than `DIB_RGB_COLORS` (a palette-indexed bitmap
/// needs the DC's own palette, which this module does not track), a
/// raster operation outside the three source-bearing ones
/// [`crate::wmf::ROP_SRCCOPY`] admits, a source rectangle this arm cannot
/// map, an empty or inverted rectangle, a DIB form
/// [`crate::wmf::read_dib_split`] declines, and a world transform that
/// rotates, shears or flips -- a stretch under one of those is not an
/// axis-aligned rectangle at all, and `blit_dib_rop` samples axis-aligned
/// spans.
///
/// Every one of those returns `None`, and the caller then accounts the
/// record exactly as it did before this function existed. That is what
/// makes painting bitmaps strictly non-regressive: a form this cannot
/// paint is omitted ink, under the same gate, not a declined file.
fn paint_stretch_dibits(
    pm: &mut Pixmap,
    world: Xform,
    record: &[u8],
    params: &[u8],
) -> Option<()> {
    let mut c = EmfCursor::new(params);
    let _bounds = c.rect_l()?;
    let x_dest = c.i32_le()?;
    let y_dest = c.i32_le()?;
    let x_src = c.i32_le()?;
    let y_src = c.i32_le()?;
    let cx_src = c.i32_le()?;
    let cy_src = c.i32_le()?;
    let off_bmi = c.u32_le()? as usize;
    let cb_bmi = c.u32_le()? as usize;
    let off_bits = c.u32_le()? as usize;
    let cb_bits = c.u32_le()? as usize;
    let usage_src = c.u32_le()?;
    let rop = c.u32_le()?;
    let cx_dest = c.i32_le()?;
    let cy_dest = c.i32_le()?;

    if usage_src != DIB_RGB_COLORS {
        return None;
    }
    if rop != crate::wmf::ROP_SRCCOPY
        && rop != crate::wmf::ROP_SRCAND
        && rop != crate::wmf::ROP_SRCPAINT
    {
        return None;
    }
    // An empty or inverted rectangle on either side has no mapping, and
    // a negative extent would invert the stretch rather than decline it.
    if x_src != 0 || y_src != 0 || cx_src <= 0 || cy_src <= 0 || cx_dest <= 0 || cy_dest <= 0 {
        return None;
    }
    // World must be a positive axis-aligned scale: `blit_dib_rop` samples
    // axis-aligned device spans, so a rotation, shear or flip is not
    // something it can express and is declined rather than approximated.
    if world.m12 != 0.0 || world.m21 != 0.0 || !(world.m11 > 0.0) || !(world.m22 > 0.0) {
        return None;
    }

    let bmi = record.get(off_bmi..off_bmi.checked_add(cb_bmi)?)?;
    let bits = record.get(off_bits..off_bits.checked_add(cb_bits)?)?;
    let dib = crate::wmf::read_dib_split(bmi, bits)?;
    if dib.width == 0 || dib.height == 0 {
        return None;
    }
    if i64::from(dib.width) > i64::from(cx_src) || i64::from(dib.height) > i64::from(cy_src) {
        return None;
    }

    // The bitmap's own extent in logical units, at the record's stated
    // scale. `f64` throughout: `cxDest * Width` overflows `i32` for
    // perfectly ordinary numbers.
    let left = f64::from(x_dest);
    let top = f64::from(y_dest);
    let right = left + f64::from(dib.width) * f64::from(cx_dest) / f64::from(cx_src);
    let bottom = top + f64::from(dib.height) * f64::from(cy_dest) / f64::from(cy_src);
    if !(right > left && bottom > top) {
        return None;
    }

    // Into canvas pixels, bounded the way every other mapped point in
    // this module is (`Xform::apply_checked`), but declining only this
    // record rather than the file.
    let (x0, y0) = world.apply(left as f32, top as f32);
    let (x1, y1) = world.apply(right as f32, bottom as f32);
    for v in [x0, y0, x1, y1] {
        if !v.is_finite() || v.abs() > MAX_CANVAS_COORD {
            return None;
        }
    }
    let dest = Rect::from_ltrb(x0, y0, x1, y1)?;
    crate::wmf::blit_dib_rop(pm, &dib, dest, rop)
}

/// Paints one `EMR_EXTTEXTOUTW` record (MS-EMF 2.3.5.8), or returns `None`
/// -- painting **nothing** -- for every form it cannot paint faithfully,
/// which the caller turns into the module doc comment's bounded omission.
///
/// Everything positional comes from the record: the reference point, and
/// each character's own `Dx` advance in logical units, so no shaping and
/// no advance read from the (possibly substituted) face. The em size is
/// the selected `LogFont`'s own `-Height`. Under `TA_BASELINE` the
/// reference point's `y` *is* the baseline; under `TA_TOP` the baseline
/// is one ascent below it in the painted face's own metrics -- GDI's
/// definition of `TA_TOP`, and `crate::wmf`'s own measured rule for a
/// record with no cell rectangle (which every corpus EMF text record is:
/// `Rectangle` is the empty `(0,0,-1,-1)` and no option asks for it).
/// The glyphs themselves are filled by [`crate::wmf::paint_glyph_run`],
/// the same code that paints WMF labels.
///
/// Refused: no paintable font or no face for it, a non-negative
/// `Height`, a nonzero `Width` or escapement, an underlined or struck-out
/// font, an `OPAQUE` background, any alignment other than left-top or
/// left-baseline, any option bit other than `ETO_NO_RECT`, a world
/// transform that rotates, shears or flips, a string with a control
/// character, an unpaired surrogate or a character the face has no glyph
/// for (which would paint the face's `.notdef` box), and a `Dx` array that
/// is missing or short.
fn paint_ext_text_w(pm: &mut Pixmap, dc: &DcState, world: Xform, params: &[u8]) -> Option<()> {
    let mut c = EmfCursor::new(params);
    let _bounds = c.rect_l()?;
    let graphics_mode = c.u32_le()?;
    let _ex_scale = c.f32_le()?;
    let _ey_scale = c.f32_le()?;
    let (ref_x, ref_y) = (c.i32_le()?, c.i32_le()?);
    let chars = usize::try_from(c.u32_le()?).ok()?;
    let off_string = usize::try_from(c.u32_le()?).ok()?;
    let options = c.u32_le()?;
    if graphics_mode != GM_COMPATIBLE && graphics_mode != GM_ADVANCED {
        return refuse("unrecognized text graphics mode");
    }
    if options & !ETO_NO_RECT != 0 {
        return refuse("ExtTextOut option other than ETO_NO_RECT");
    }
    if options & ETO_NO_RECT == 0 {
        // Present, and meaningless without ETO_CLIPPED/ETO_OPAQUE.
        let _rectangle = c.rect_l()?;
    }
    let off_dx = usize::try_from(c.u32_le()?).ok()?;

    if dc.bk_mode != BKMODE_TRANSPARENT {
        return refuse("text under an OPAQUE background mode");
    }
    if dc.text_align != TA_TOP_LEFT && dc.text_align != TA_BASELINE {
        return refuse("text alignment other than left-top or left-baseline");
    }
    let Some(font) = dc.font else {
        return refuse("no paintable font selected");
    };
    let Some(face) = font.face else {
        return refuse("the caller resolved no face for the LogFont");
    };
    if font.height >= 0 || font.width != 0 || font.escapement != 0 || font.orientation != 0 {
        return refuse("LogFont height/width/escapement form not painted");
    }
    if font.decorated {
        return refuse("underlined or struck-out LogFont");
    }
    // Glyph shapes are scaled isotropically by the vertical factor; any
    // rotation, shear or flip in the transform would have to reach them
    // too, and is refused rather than approximated.
    if world.m12 != 0.0 || world.m21 != 0.0 || !(world.m11 > 0.0) || !(world.m22 > 0.0) {
        return refuse("text under a rotating, shearing or flipping transform");
    }

    // Offsets are from the start of the record, which is 8 bytes before
    // `params`.
    let string_bytes = params.get(off_string.checked_sub(8)?..)?.get(..chars.checked_mul(2)?)?;
    let dx_bytes = params.get(off_dx.checked_sub(8)?..)?.get(..chars.checked_mul(4)?)?;
    let units = string_bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let mut text = Vec::with_capacity(chars);
    for ch in char::decode_utf16(units) {
        let Ok(ch) = ch else {
            return refuse("unpaired surrogate in the string");
        };
        if ch.is_control() {
            return refuse("control character in the string");
        }
        if crate::glyph::glyph_id_for_char(face, ch)? == 0 {
            return refuse("the face has no glyph for a character");
        }
        text.push(ch);
    }
    // `decode_utf16` can yield fewer chars than units only via surrogate
    // pairs, each of which GDI gives one `Dx` entry per *unit*; refuse
    // rather than guess which entry goes with which character.
    if text.len() != chars {
        return refuse("surrogate pairs in the string");
    }

    let em = font.height.unsigned_abs() as f32;
    let ppem = em * world.m22;
    if !(ppem.is_finite() && ppem > 0.0) {
        return None;
    }
    let baseline = if dc.text_align == TA_BASELINE {
        ref_y as f32
    } else {
        let (ascent, _descent) = crate::glyph::vertical_metrics(face, ppem)?;
        ref_y as f32 + em * (ascent / ppem)
    };
    let mut glyphs = Vec::with_capacity(chars);
    let mut pen = ref_x as f32;
    for (ch, dx) in text.into_iter().zip(dx_bytes.chunks_exact(4)) {
        let (ox, oy) = world.apply_checked(pen, baseline)?;
        glyphs.push((ch, ox, oy));
        pen += i32::from_le_bytes([dx[0], dx[1], dx[2], dx[3]]) as f32;
    }
    crate::wmf::paint_glyph_run(pm, face, ppem, &glyphs, 0.0, &solid_paint(dc.text_color), None)
}

/// Reads a `*16` record's `aPoints` as raw logical `PointS` values.
fn read_points16(cur: &mut EmfCursor<'_>, count: u32) -> Option<Vec<(i16, i16)>> {
    let n = usize::try_from(count).ok()?;
    let mut out = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        out.push((cur.i16_le()?, cur.i16_le()?));
    }
    Some(out)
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
pub fn decode_emf(bytes: &[u8], faces: &dyn WmfFaces) -> Option<ImagePaint> {
    // `at` is the record the decode last *entered*, so a refusal inside
    // an implemented arm (returning through `?` from a helper) is still
    // attributable. Purely diagnostic: nothing here changes what is
    // decoded or painted.
    let mut at = None;
    let out = decode_emf_inner(bytes, faces, &mut at);
    if out.is_none() {
        match at {
            Some((index, record_type)) => {
                trace_decline(record_type, index, "record refused by its own handler");
            }
            None => trace_decline(EMR_HEADER, 0, "malformed or unrecognized EMF header"),
        }
    }
    out
}

/// Names the record that made a decode decline, on stderr, when
/// `XENON_EMF_TRACE` is set in the environment. Silent otherwise, and it
/// changes no pixel either way -- `crate::wmf`'s own `XENON_WMF_TRACE`,
/// for the other container, and for the same reason: this module's
/// all-or-nothing contract turns one unimplemented record into a whole
/// placeholder, and a byte-level census of which opcodes "have arms" is
/// not the same question as where the decode actually stops.
///
/// `record_index` counts the header as record 0, in stream order.
/// Reports the *first* refusal only, because that is where the decode
/// stops. Refusals that are not tied to one record (the end-of-stream
/// gates) name the record the decode was on when it gave up, plus a
/// reason from [`refuse`].
fn trace_decline(record_type: u32, record_index: usize, why: &str) {
    if std::env::var_os("XENON_EMF_TRACE").is_some() {
        eprintln!("emf: declined at record {record_index} (type {record_type}): {why}");
    }
}

/// A refusal with a stated reason, for the guards whose record alone does
/// not say why (the end-of-stream gates, the text guards): names the
/// reason under `XENON_EMF_TRACE`, then returns `None` so the caller's `?`
/// declines exactly as before.
fn refuse<T>(why: &str) -> Option<T> {
    if std::env::var_os("XENON_EMF_TRACE").is_some() {
        eprintln!("emf: refused: {why}");
    }
    None
}

fn decode_emf_inner(
    bytes: &[u8],
    faces: &dyn WmfFaces,
    at: &mut Option<(usize, u32)>,
) -> Option<ImagePaint> {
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
    let mut path = PathState::Idle;

    // The omitted-ink gate's two accumulators; see the module doc
    // comment. Both are device-unit areas, comparable against
    // `frame_area` because the canvas *is* the frame.
    let mut largest_rect_fill = 0f64;
    let mut omitted_ink = 0f64;

    // ---- record loop ------------------------------------------------
    let mut pos = header_size;
    let mut saw_eof = false;
    let mut record_index = 0usize;
    while pos + 8 <= bytes.len() {
        record_index += 1;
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
        *at = Some((record_index, record_type));

        // An active clip is applied around the record as a whole, the way
        // `crate::wmf` applies its own: the canvas as it stood before the
        // record is kept, and whatever the record painted outside the clip
        // is put back afterwards (`crate::wmf::restore_outside_clip`).
        let clip_guard = if record_paints(record_type) {
            clip_px(&dc, to_canvas, canvas_w, canvas_h).map(|rect| ClipSnapshot::take(&pixmap, rect))
        } else {
            None
        };

        match record_type {
            EMR_EOF => {
                saw_eof = true;
                break;
            }
            EMR_SAVEDC | EMR_RESTOREDC if !matches!(path, PathState::Idle) => {
                // GDI saves and restores the path with the rest of the
                // DC. That is not modeled -- the path lives outside the
                // `Copy` DC state -- so a DC-stack record while a path
                // exists declines rather than silently keeping the
                // wrong one. No corpus file does it.
                return refuse("EMR_SAVEDC/EMR_RESTOREDC while a path exists");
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
                    GdiObject::Font(font) => dc.font = font,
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
                // A `LogPen` (MS-EMF 2.2.19): style, width as a `PointL`
                // whose `y` is unused, colour. `CreatePen` pens have round
                // caps and joins; width 0 is exactly one pixel whatever
                // the transform (GDI's cosmetic pen), any other width is
                // in logical units and scales with it.
                let handle = p.u32_le()?;
                let style = p.u32_le()?;
                let width = p.i32_le()?;
                let _width_y = p.i32_le()?;
                let color = p.u32_le()?;
                let pen = match style {
                    PS_SOLID => PenState::Solid {
                        cosmetic: width == 0,
                        width_logical: u32::try_from(width).ok()?,
                        rgb: colorref(color)?,
                        cap: LineCap::Round,
                        join: LineJoin::Round,
                    },
                    PS_NULL => PenState::Null,
                    // Dashed, dotted and inside-frame pens, and any other
                    // bits, are not modeled.
                    _ => return refuse("EMR_CREATEPEN style other than PS_SOLID/PS_NULL"),
                };
                objects.insert(handle, GdiObject::Pen(pen));
            }
            EMR_EXTCREATEFONTINDIRECTW => {
                let handle = p.u32_le()?;
                // A `LogFont` too short to read still occupies its slot;
                // it just cannot be drawn with (see `GdiObject::Font`).
                let font = FontState::read(&mut p, faces);
                objects.insert(handle, GdiObject::Font(font));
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
                // Inside a path bracket a move ends the current figure;
                // the next figure starts lazily, at whatever the current
                // position is when something is next drawn -- so a run
                // of moves adds no empty figures.
                if let PathState::Open { figure_open, .. } = &mut path {
                    *figure_open = false;
                }
            }
            // ---- paths (module doc comment's "Paths") ---------------
            EMR_BEGINPATH => {
                // GDI discards any previous path, open or closed.
                path = PathState::Open {
                    segs: Vec::new(),
                    figure_open: false,
                };
            }
            EMR_ENDPATH => match std::mem::replace(&mut path, PathState::Idle) {
                PathState::Open { segs, .. } => path = PathState::Closed(segs),
                _ => return refuse("EMR_ENDPATH with no open path bracket"),
            },
            EMR_ABORTPATH => path = PathState::Idle,
            EMR_CLOSEFIGURE => match &mut path {
                PathState::Open { segs, figure_open } => {
                    // Closing with no figure in progress is a no-op, not
                    // an error: there is nothing to draw an edge back to.
                    if *figure_open {
                        segs.push(PathSeg::Close);
                        *figure_open = false;
                    }
                }
                _ => return refuse("EMR_CLOSEFIGURE outside a path bracket"),
            },
            EMR_FILLPATH | EMR_STROKEPATH | EMR_STROKEANDFILLPATH => {
                let _bounds = p.rect_l()?;
                // Only a path that `EMR_ENDPATH` completed can be painted;
                // GDI fails the call for an open bracket or no path at
                // all, and a stream that asks for it is misread or
                // malformed. The path is consumed either way.
                let PathState::Closed(segs) = std::mem::replace(&mut path, PathState::Idle) else {
                    return refuse("path painted with no completed path");
                };
                paint_path(
                    &mut pixmap,
                    &dc,
                    &segs,
                    record_type != EMR_STROKEPATH,
                    record_type != EMR_FILLPATH,
                )?;
            }
            EMR_LINETO | EMR_POLYLINETO16 | EMR_POLYBEZIERTO16 => {
                // The three records that draw *from the current position*
                // and leave it at their own last point.
                let world = dc.to_device()?.then(to_canvas);
                let map = |(x, y): (i32, i32)| world.apply_checked(x as f32, y as f32);
                let mut added = Vec::new();
                let mut end = dc.current_pos;
                if record_type == EMR_LINETO {
                    end = (p.i32_le()?, p.i32_le()?);
                    added.push(PathSeg::Line(map(end)?));
                } else {
                    let _bounds = p.rect_l()?;
                    let count = p.u32_le()?;
                    let pts: Vec<(i32, i32)> = read_points16(&mut p, count)?
                        .into_iter()
                        .map(|(x, y)| (i32::from(x), i32::from(y)))
                        .collect();
                    if record_type == EMR_POLYBEZIERTO16 {
                        // Each curve is (control, control, end). A count
                        // that is not a whole number of curves has no
                        // reading that is not a guess.
                        if pts.len() % 3 != 0 {
                            return refuse("EMR_POLYBEZIERTO16 count is not a multiple of 3");
                        }
                        for c in pts.chunks_exact(3) {
                            added.push(PathSeg::Cubic(map(c[0])?, map(c[1])?, map(c[2])?));
                        }
                    } else {
                        for &pt in &pts {
                            added.push(PathSeg::Line(map(pt)?));
                        }
                    }
                    if let Some(&last) = pts.last() {
                        end = last;
                    }
                }
                if !added.is_empty() {
                    let start = PathSeg::Move(map(dc.current_pos)?);
                    match &mut path {
                        PathState::Open { segs, figure_open } => {
                            if !*figure_open {
                                segs.push(start);
                                *figure_open = true;
                            }
                            segs.extend(added);
                        }
                        PathState::Idle | PathState::Closed(_) => {
                            let mut segs = Vec::with_capacity(added.len() + 1);
                            segs.push(start);
                            segs.extend(added);
                            paint_path(&mut pixmap, &dc, &segs, false, true)?;
                        }
                    }
                }
                dc.current_pos = end;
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
                            // units and exclusive on the right/bottom --
                            // the half-open form `DcState::clip` keeps.
                            let r = p.rect_l()?;
                            dc.clip = Some(r);
                        }
                        _ => return None,
                    }
                }
            }
            EMR_SETMETARGN => {
                // MS-EMF: intersect the meta region with the clip
                // region, make that the new meta region, and set the
                // clip region to null.
                dc.meta_clip = effective_clip(&dc);
                dc.clip = None;
            }
            EMR_INTERSECTCLIPRECT => {
                // The new clip is the old one intersected with this
                // logical rectangle, or the rectangle itself when there
                // was none (GDI's default region is the whole surface).
                // GDI fixes a region in device space when it is set, so
                // the rectangle goes through the whole logical-to-device
                // mapping *now*; a later transform or map-mode change
                // moves drawing, not the clip.
                // Its right and bottom edges are excluded -- the
                // half-open form `DcState::clip` already keeps.
                let (left, top, right, bottom) = p.rect_l()?;
                let w = dc.to_device()?;
                // A rotated or sheared rectangle is not a rectangle in
                // device space; GDI would build a polygonal region, which
                // is not modeled.
                if w.m12 != 0.0 || w.m21 != 0.0 {
                    return refuse("EMR_INTERSECTCLIPRECT under a rotating or shearing transform");
                }
                let (x0, y0) = w.apply(left as f32, top as f32);
                let (x1, y1) = w.apply(right as f32, bottom as f32);
                let device = |v: f32| {
                    let v = v.round();
                    if v.is_finite() && v.abs() <= 1.0e9 {
                        Some(v as i32)
                    } else {
                        refuse("EMR_INTERSECTCLIPRECT maps outside the device range")
                    }
                };
                let rect = (
                    device(x0.min(x1))?,
                    device(y0.min(y1))?,
                    device(x0.max(x1))?,
                    device(y0.max(y1))?,
                );
                dc.clip = Some(match dc.clip {
                    Some(old) => intersect_rect(old, rect),
                    None => rect,
                });
            }
            EMR_POLYGON16 | EMR_POLYLINE16 => {
                let _bounds = p.rect_l()?;
                let count = p.u32_le()?;
                let world = dc.to_device()?.then(to_canvas);
                let contours = read_contours16(&mut p, &[count], world)?;
                if let PathState::Open { segs, figure_open } = &mut path {
                    add_contours_to_path(segs, figure_open, &contours, record_type == EMR_POLYGON16);
                    pos = record_end;
                    continue;
                }
                let rect_fill = paint_contours(
                    &mut pixmap,
                    &dc,
                    &contours,
                    record_type == EMR_POLYGON16,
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
                let world = dc.to_device()?.then(to_canvas);
                let contours = read_contours16(&mut p, &counts, world)?;
                if let PathState::Open { segs, figure_open } = &mut path {
                    add_contours_to_path(segs, figure_open, &contours, record_type == EMR_POLYPOLYGON16);
                    pos = record_end;
                    continue;
                }
                let rect_fill = paint_contours(
                    &mut pixmap,
                    &dc,
                    &contours,
                    record_type == EMR_POLYPOLYGON16,
                )?;
                largest_rect_fill = largest_rect_fill.max(rect_fill);
            }
            // ---- bounded omitted ink (module doc comment) ------------
            EMR_EXTTEXTOUTW | EMR_STRETCHDIBITS if matches!(path, PathState::Open { .. }) => {
                // Inside a path bracket text adds its glyph outlines to
                // the path, and a bitmap is not path geometry at all.
                // Neither is modeled, so neither is guessed at.
                return refuse("text or bitmap inside a path bracket");
            }
            EMR_EXTTEXTOUTW => {
                let bounds = p.rect_l()?;
                let world = dc.to_device()?.then(to_canvas);
                if paint_ext_text_w(&mut pixmap, &dc, world, params).is_none() {
                    // A form this module cannot paint faithfully falls
                    // back to the bounded omission below, exactly as every
                    // text record did before text was painted at all.
                    omitted_ink += declared_area(bounds)? * clamp * clamp;
                }
            }
            EMR_STRETCHDIBITS => {
                let bounds = p.rect_l()?;
                let world = dc.to_device()?.then(to_canvas);
                // `offBmiSrc`/`offBitsSrc` are offsets from the start of
                // the *record*, not of its parameters, so the blit reads
                // from the whole record -- still bounded by it, exactly
                // as every other arm is bounded by `params`.
                let record = bytes.get(pos..record_end)?;
                if paint_stretch_dibits(&mut pixmap, world, record, params).is_none() {
                    // A form this arm cannot paint faithfully falls back
                    // to the bounded omission below, exactly as every
                    // bitmap record did before bitmaps were painted at
                    // all -- so no file that decoded before declines
                    // because of its bitmaps. Scaled by the same clamp
                    // the canvas was, so the comparison against
                    // `frame_area` stays like-for-like.
                    omitted_ink += declared_area(bounds)? * clamp * clamp;
                }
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
                dc.bk_mode = mode;
            }
            EMR_SETTEXTCOLOR => dc.text_color = colorref(p.u32_le()?)?,
            EMR_SETBKCOLOR => {
                colorref(p.u32_le()?)?;
            }
            EMR_SETTEXTALIGN => dc.text_align = p.u32_le()?,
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
            EMR_SETMITERLIMIT | EMR_SETBRUSHORGEX => {
                // Present, parsed for length, and lossless to ignore --
                // each for the reason its row in the module doc comment
                // gives. Reading one field proves the record is not
                // truncated.
                p.u32_le()?;
            }
            EMR_SETMAPMODE => {
                // Validated on the record that sets it, not on the first
                // geometry it would have mapped: a mode
                // [`DcState::page`] cannot express must bail where the
                // stream states it, so the refusal names the real cause.
                let mode = p.u32_le()?;
                DcState { map_mode: mode, ..dc }.page()?;
                dc.map_mode = mode;
            }
            EMR_SETWINDOWEXTEX | EMR_SETWINDOWORGEX | EMR_SETVIEWPORTEXTEX
            | EMR_SETVIEWPORTORGEX => {
                // `SIZEL` and `POINTL` are both two `i32`s in that order,
                // so one read serves all four records.
                let (a, b) = (p.i32_le()?, p.i32_le()?);
                match record_type {
                    EMR_SETWINDOWEXTEX => dc.window_ext = (a, b),
                    EMR_SETWINDOWORGEX => dc.window_org = (a, b),
                    EMR_SETVIEWPORTEXTEX => dc.viewport_ext = (a, b),
                    _ => dc.viewport_org = (a, b),
                }
                // The same validation the map-mode record performs, so an
                // extent that makes the *current* mode unmappable bails
                // here rather than at the next painting record. Under
                // `MM_TEXT` this always succeeds, which is what keeps the
                // four corpus metafiles that set a window extent without
                // ever setting a map mode decoding exactly as before.
                dc.page()?;
            }
            EMR_COMMENT => {
                // Application-private or public comment data, including
                // a dual metafile's EMF+ payload. MS-EMF's own documented
                // playback behavior is to ignore it.
            }
            _ => return refuse("unimplemented record type"),
        }
        if let Some(snapshot) = clip_guard {
            snapshot.restore(&mut pixmap)?;
        }
        pos = record_end;
    }
    if !saw_eof {
        return refuse("stream ended without EMR_EOF");
    }
    // A bracket still open at the end swallowed every drawing record
    // since its `EMR_BEGINPATH` without painting them. GDI would not paint
    // them either, but a stream that never closes its own bracket is
    // malformed or misread, so it declines rather than rendering a
    // picture with a silent hole in it. (A *completed* path that is never
    // painted is legitimate GDI and paints nothing, exactly as here.)
    if matches!(path, PathState::Open { .. }) {
        return refuse("path bracket still open at EMR_EOF");
    }

    // The omitted-ink gate, checked once, here -- so a file that omits
    // ink and never painted a background declines rather than returning
    // a canvas that is missing its only content.
    if omitted_ink > 0.0
        && (largest_rect_fill < MIN_PAINTED_COVERAGE * frame_area
            || omitted_ink > MAX_OMITTED_INK * frame_area)
    {
        return refuse("omitted-ink gate: no full-frame background, or too much omitted ink");
    }
    // A stream that parsed cleanly but painted nothing at all is not a
    // successful decode -- it is indistinguishable from the blank the
    // caller's placeholder exists to avoid.
    if pixmap.data().iter().all(|&b| b == 0) {
        return refuse("the stream painted nothing");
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
mod tests {
    use super::*;
    use crate::wmf::NoFaces;

    /// Every structural test decodes with no font machinery at all, as
    /// this crate's own callers without fonts do; the text tests below
    /// hand in a real face explicitly.
    fn decode(bytes: &[u8]) -> Option<ImagePaint> {
        decode_emf(bytes, &NoFaces)
    }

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

    fn map_mode(mode: u32) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, mode);
        record(EMR_SETMAPMODE, &p)
    }

    /// One `EMR_SETWINDOW*` / `EMR_SETVIEWPORT*` record. `SIZEL` and
    /// `POINTL` are both two `i32`s, so one builder serves all four.
    fn mapping_point(record_type: u32, a: i32, b: i32) -> Vec<u8> {
        let mut p = Vec::new();
        push_i32(&mut p, a);
        push_i32(&mut p, b);
        record(record_type, &p)
    }

    /// A red logical-unit rectangle under an identity world transform,
    /// on top of [`background`]'s white frame -- so where its ink lands
    /// reads the page mapping and nothing else.
    fn red_rect_at_identity(l: i16, t: i16, r: i16, b: i16) -> Vec<u8> {
        let mut out = set_world_transform(1.0);
        out.extend_from_slice(&create_brush(2, [255, 0, 0]));
        out.extend_from_slice(&select(2));
        out.extend_from_slice(&polygon16_rect(l, t, r, b));
        out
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
        let img = decode(&build(&background())).expect("decodes");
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
        let img = decode(&build(&background())).expect("decodes");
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
        let img = decode(&build(&body)).expect("decodes");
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
        let img = decode(&build(&body)).expect("decodes");
        // Still the background white, not a black outline or a fill.
        assert_eq!(px(&img, 375, 375), [255, 255, 255, 255]);
    }

    // -----------------------------------------------------------------
    // The page-to-device mapping (`EMR_SETMAPMODE` and the window /
    // viewport records)
    // -----------------------------------------------------------------

    /// **`MM_ANISOTROPIC` really maps the geometry**, by the per-axis
    /// `viewport_ext / window_ext` ratio, and composes *after* the world
    /// transform rather than replacing it.
    ///
    /// `Test_Examples/pptx/poi_KEY02.pptx` is the fixture this exists
    /// for: its `ppt/media/image5.emf` maps a `1824x654` window onto a
    /// `608x218` viewport -- a uniform third -- and before the mode was
    /// modelled the whole metafile declined on the `EMR_SETMAPMODE`
    /// record and the slide drew a placeholder where its logo belongs.
    #[test]
    fn mm_anisotropic_scales_logical_units_by_the_window_to_viewport_ratio() {
        let mut body = background();
        body.extend_from_slice(&map_mode(MM_ANISOTROPIC));
        body.extend_from_slice(&mapping_point(EMR_SETWINDOWEXTEX, 2, 2));
        body.extend_from_slice(&mapping_point(EMR_SETVIEWPORTEXTEX, 1, 1));
        body.extend_from_slice(&red_rect_at_identity(200, 200, 600, 600));
        let img = decode(&build(&body)).expect("decodes");
        // Halved: logical 200..600 lands on device 100..300.
        assert_eq!(
            px(&img, 200, 200),
            [255, 0, 0, 255],
            "device (200,200) is inside the halved rectangle"
        );
        assert_eq!(
            px(&img, 400, 400),
            [255, 255, 255, 255],
            "device (400,400) is where the rectangle would have landed \
             unmapped, and must be background"
        );
    }

    /// **`MM_TEXT` ignores both extents**, which is what lets four
    /// corpus metafiles set a window extent -- the largest asking for
    /// `55594x35661` logical units -- and still map 1:1, exactly as
    /// PowerPoint's own render of each does. The same stream as the test
    /// above, differing only in the map mode.
    #[test]
    fn mm_text_ignores_the_window_and_viewport_extents_as_gdi_does() {
        let mut body = background();
        body.extend_from_slice(&map_mode(MM_TEXT));
        body.extend_from_slice(&mapping_point(EMR_SETWINDOWEXTEX, 2, 2));
        body.extend_from_slice(&mapping_point(EMR_SETVIEWPORTEXTEX, 1, 1));
        body.extend_from_slice(&red_rect_at_identity(200, 200, 600, 600));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(
            px(&img, 400, 400),
            [255, 0, 0, 255],
            "under MM_TEXT the rectangle stays at logical 200..600"
        );
    }

    /// **The origins translate in every map mode**, `MM_TEXT` included --
    /// GDI's own behaviour, and the half of the window/viewport state
    /// that is *not* conditional on the mode. Every metafile in this
    /// corpus places both origins at `(0, 0)`, so this is pinned
    /// synthetically rather than by a fixture.
    #[test]
    fn the_window_origin_translates_even_under_mm_text() {
        let mut body = background();
        body.extend_from_slice(&map_mode(MM_TEXT));
        body.extend_from_slice(&mapping_point(EMR_SETWINDOWORGEX, 100, 100));
        body.extend_from_slice(&red_rect_at_identity(200, 200, 600, 600));
        let img = decode(&build(&body)).expect("decodes");
        // Logical 200..600 less the window origin is device 100..500.
        assert_eq!(
            px(&img, 120, 120),
            [255, 0, 0, 255],
            "the rectangle moved up and left by the window origin"
        );
        assert_eq!(
            px(&img, 550, 550),
            [255, 255, 255, 255],
            "its far corner moved with it"
        );
    }

    /// A zero window extent is a division by zero, not a mapping. The
    /// infinity it yields would multiply through every mapped coordinate
    /// before the canvas-bounds check could catch it, so it bails on the
    /// record that states it.
    #[test]
    fn refuses_a_degenerate_window_extent_under_a_scaling_map_mode() {
        for ext in [(0, 654), (1824, 0), (0, 0)] {
            let mut body = background();
            body.extend_from_slice(&map_mode(MM_ANISOTROPIC));
            body.extend_from_slice(&mapping_point(EMR_SETWINDOWEXTEX, ext.0, ext.1));
            assert!(
                decode(&build(&body)).is_none(),
                "a window extent of {ext:?} is not a mapping and must bail"
            );
        }
    }

    /// Every map mode this module does not implement bails **on the
    /// `EMR_SETMAPMODE` record itself**, not on the first geometry it
    /// would have mapped wrongly.
    #[test]
    fn refuses_a_map_mode_this_module_does_not_implement() {
        // 2..=6 are the metric modes (`MM_LOMETRIC` through `MM_TWIPS`),
        // each of which fixes a logical unit to a physical length and so
        // needs the output device's real resolution. 7 is
        // `MM_ISOTROPIC`, the near miss, whose extent-adjustment rule
        // this module would be inventing. 0 and 9 are not map modes at
        // all.
        for mode in [0u32, 2, 3, 4, 5, 6, 7, 9, u32::MAX] {
            let mut body = background();
            body.extend_from_slice(&map_mode(mode));
            assert!(
                decode(&build(&body)).is_none(),
                "map mode {mode} is not implemented and must bail the whole decode"
            );
        }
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
            (31, "EMR_SCALEVIEWPORTEXTEX"),
            (32, "EMR_SCALEWINDOWEXTEX"),
            (65, "EMR_FLATTENPATH"),
            (66, "EMR_WIDENPATH"),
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
                decode(&build(&body)).is_none(),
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
            decode(&build(&body)).is_none(),
            "SRCCOPY paints real ink; only the ROP3 `D` no-op may be accepted"
        );
    }

    #[test]
    fn refuses_a_right_to_left_layout_rather_than_silently_mirroring() {
        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 1); // LAYOUT_RTL
        body.extend_from_slice(&record(EMR_SETLAYOUT, &p));
        assert!(decode(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_non_copy_binary_raster_op() {
        let mut body = background();
        let mut p = Vec::new();
        push_u32(&mut p, 7); // R2_XORPEN
        body.extend_from_slice(&record(EMR_SETROP2, &p));
        assert!(decode(&build(&body)).is_none());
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
        assert!(decode(&build(&body)).is_none(), "hatch brush must bail");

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
        assert!(decode(&build(&body)).is_none(), "dashed pen must bail");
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
        assert!(decode(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_selectobject_of_a_handle_that_was_never_created() {
        let mut body = background();
        body.extend_from_slice(&select(9)); // never created
        body.extend_from_slice(&polygon16_rect(4000, 4000, 8000, 8000));
        assert!(decode(&build(&body)).is_none());
    }

    #[test]
    fn refuses_a_wmf_and_a_png_it_is_handed_by_mistake() {
        // Each decoder in this crate is independently callable and
        // re-validates its own container.
        assert!(decode(&[0xD7, 0xCD, 0xC6, 0x9A, 0, 0, 0, 0]).is_none());
        assert!(decode(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(decode(&[]).is_none());
        assert!(decode(&[0u8; 87]).is_none());
    }

    #[test]
    fn refuses_a_header_whose_signature_is_not_emf() {
        let mut h = header();
        h[40..44].copy_from_slice(b"WMF ");
        let mut emf = h;
        emf.extend_from_slice(&eof());
        assert!(decode(&emf).is_none());
    }

    #[test]
    fn refuses_a_stream_that_never_reaches_eof() {
        let mut emf = header();
        emf.extend_from_slice(&background());
        // No EMR_EOF: a truncated file, which must not decode as if the
        // records it does have were the whole picture.
        assert!(decode(&emf).is_none());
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
            decode(&build(&body)).is_some(),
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
        assert!(decode(&build(&body)).is_none());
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
        assert!(decode(&build(&body)).is_none());
    }

    #[test]
    fn an_omitted_record_with_no_declared_extent_bails_rather_than_being_guessed_at() {
        // An inverted `Bounds` has no area to bound the omission by.
        let mut body = background();
        body.extend_from_slice(&ext_text_out_w((0, 0, -1, -1)));
        assert!(decode(&build(&body)).is_none());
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
        assert!(decode(&build(&body)).is_none());
    }

    // -----------------------------------------------------------------
    // Determinism and adversarial input
    // -----------------------------------------------------------------

    #[test]
    fn decoding_is_deterministic_across_calls() {
        let emf = build(&background());
        let a = decode(&emf).expect("decodes");
        let b = decode(&emf).expect("decodes");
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
        if let Some(img) = decode(&emf) {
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
            let _ = decode(&m);
        }
    }

    // -----------------------------------------------------------------
    // Paths and the current position
    // -----------------------------------------------------------------

    const RED: [u8; 3] = [220, 30, 30];
    const BLUE: [u8; 3] = [40, 60, 210];
    const WHITE: [u8; 3] = [255, 255, 255];
    const BLACK: [u8; 3] = [0, 0, 0];

    fn point_record(record_type: u32, x: i32, y: i32) -> Vec<u8> {
        let mut p = Vec::new();
        push_i32(&mut p, x);
        push_i32(&mut p, y);
        record(record_type, &p)
    }

    fn move_to(x: i32, y: i32) -> Vec<u8> {
        point_record(EMR_MOVETOEX, x, y)
    }

    fn line_to(x: i32, y: i32) -> Vec<u8> {
        point_record(EMR_LINETO, x, y)
    }

    /// Any `{Bounds, Count, aPoints: PointS[]}` record.
    fn points16(record_type: u32, pts: &[(i16, i16)]) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [0, 0, 0, 0] {
            push_i32(&mut p, v); // Bounds (advisory; unread)
        }
        push_u32(&mut p, pts.len() as u32);
        for &(x, y) in pts {
            p.extend_from_slice(&x.to_le_bytes());
            p.extend_from_slice(&y.to_le_bytes());
        }
        record(record_type, &p)
    }

    /// A record with no parameters (`BEGINPATH`, `ENDPATH`, ...).
    fn bare(record_type: u32) -> Vec<u8> {
        record(record_type, &[])
    }

    /// `FILLPATH`/`STROKEPATH`/`STROKEANDFILLPATH`: a `Bounds` and nothing
    /// else.
    fn paint_path_record(record_type: u32) -> Vec<u8> {
        record(record_type, &[0u8; 16])
    }

    /// A solid geometric pen, flat caps, mitered joins.
    fn solid_pen(handle: u32, width: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, handle);
        for _ in 0..4 {
            push_u32(&mut p, 0); // offBmi/cbBmi/offBits/cbBits
        }
        push_u32(&mut p, PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER | PS_SOLID);
        push_u32(&mut p, width);
        push_u32(&mut p, BS_SOLID);
        push_u32(&mut p, u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16));
        push_u32(&mut p, 0); // BrushHatch
        push_u32(&mut p, 0); // NumStyleEntries
        record(EMR_EXTCREATEPEN, &p)
    }

    fn set_fill_mode(mode: u32) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, mode);
        record(EMR_SETPOLYFILLMODE, &p)
    }

    /// The white background, then a 1:1 world transform so the shapes
    /// below are written directly in canvas pixels.
    fn canvas_1to1() -> Vec<u8> {
        let mut body = background();
        body.extend_from_slice(&set_world_transform(1.0));
        body
    }

    /// Selects a red brush (handle 2) and the null pen.
    fn red_fill_no_pen() -> Vec<u8> {
        let mut out = create_brush(2, RED);
        out.extend_from_slice(&select(2));
        out.extend_from_slice(&select(0x8000_0008)); // NULL_PEN
        out
    }

    /// Selects a black pen of `width` (handle 3) and the null brush.
    fn black_pen_no_fill(width: u32) -> Vec<u8> {
        let mut out = solid_pen(3, width, BLACK);
        out.extend_from_slice(&select(3));
        out.extend_from_slice(&select(0x8000_0005)); // NULL_BRUSH
        out
    }

    fn rgb(img: &ImagePaint, x: u32, y: u32) -> [u8; 3] {
        let p = px(img, x, y);
        [p[0], p[1], p[2]]
    }

    #[test]
    fn a_bezier_path_fills_the_true_cubic_not_its_control_polygon() {
        // One closed figure: (100,500) -> cubic via (100,100),(500,100)
        // -> (500,500). The curve's apex is y = 200 at x = 300
        // (0.125*500 + 0.375*100 + 0.375*100 + 0.125*500), so it never
        // reaches y < 200. A decoder that drew straight lines through the
        // control points would fill the whole square (100..500)^2
        // instead, painting (300,150) and (120,150).
        let mut body = canvas_1to1();
        body.extend_from_slice(&red_fill_no_pen());
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&move_to(100, 500));
        body.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(100, 100), (500, 100), (500, 500)]));
        body.extend_from_slice(&bare(EMR_CLOSEFIGURE));
        body.extend_from_slice(&bare(EMR_ENDPATH));
        body.extend_from_slice(&paint_path_record(EMR_FILLPATH));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 300, 250), RED, "inside the curve");
        assert_eq!(rgb(&img, 300, 150), WHITE, "above the curve's apex, inside the control polygon");
        assert_eq!(rgb(&img, 120, 150), WHITE, "the control polygon's corner, outside the curve");
        assert_eq!(rgb(&img, 300, 510), WHITE, "below the closing edge");
    }

    /// The aascu chart frame's own construction, at a size a pixel test
    /// can resolve: an outer contour with bezier-rounded corners, then a
    /// reversed inner contour, filled under `WINDING` so the inner one
    /// cuts a hole -- MOVETOEX, POLYBEZIERTO16 + LINETO alternating,
    /// CLOSEFIGURE, MOVETOEX, POLYLINETO16, CLOSEFIGURE.
    fn rounded_frame_path() -> Vec<u8> {
        let mut out = set_fill_mode(POLYFILL_WINDING);
        out.extend_from_slice(&bare(EMR_BEGINPATH));
        out.extend_from_slice(&move_to(100, 140));
        out.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(100, 118), (118, 100), (140, 100)]));
        out.extend_from_slice(&line_to(460, 100));
        out.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(482, 100), (500, 118), (500, 140)]));
        out.extend_from_slice(&line_to(500, 460));
        out.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(500, 482), (482, 500), (460, 500)]));
        out.extend_from_slice(&line_to(140, 500));
        out.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(118, 500), (100, 482), (100, 460)]));
        out.extend_from_slice(&bare(EMR_CLOSEFIGURE));
        out.extend_from_slice(&move_to(140, 460));
        out.extend_from_slice(&points16(EMR_POLYLINETO16, &[(460, 460), (460, 140), (140, 140)]));
        out.extend_from_slice(&bare(EMR_CLOSEFIGURE));
        out.extend_from_slice(&bare(EMR_ENDPATH));
        out
    }

    #[test]
    fn stroke_and_fill_path_paints_a_rounded_frame_with_a_winding_hole() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&create_brush(2, RED));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&solid_pen(3, 4, BLACK));
        body.extend_from_slice(&select(3));
        body.extend_from_slice(&rounded_frame_path());
        body.extend_from_slice(&paint_path_record(EMR_STROKEANDFILLPATH));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 120, 300), RED, "the ring between the two contours");
        assert_eq!(rgb(&img, 300, 300), WHITE, "the reversed inner contour is a hole under WINDING");
        assert_eq!(rgb(&img, 100, 300), BLACK, "the outer contour is stroked");
        assert_eq!(rgb(&img, 140, 300), BLACK, "the inner contour is stroked");
        // The rounded corner: the curve passes about (106.4, 106.4), so
        // (103,103) is inside the square the rounding cuts off -- still
        // background -- where a square corner would have painted it.
        assert_eq!(rgb(&img, 103, 103), WHITE, "the corner is rounded, not square");
    }

    #[test]
    fn fill_path_does_not_outline_and_stroke_path_does_not_fill_or_close() {
        // An open "L": (100,100) -> (300,100) -> (300,300), no CLOSEFIGURE.
        let l_path = |paint: u32| {
            let mut out = bare(EMR_BEGINPATH);
            out.extend_from_slice(&move_to(100, 100));
            out.extend_from_slice(&line_to(300, 100));
            out.extend_from_slice(&line_to(300, 300));
            out.extend_from_slice(&bare(EMR_ENDPATH));
            out.extend_from_slice(&paint_path_record(paint));
            out
        };
        // A red brush AND a black pen are both selected every time; only
        // the record decides which of them is used.
        let setup = || {
            let mut out = canvas_1to1();
            out.extend_from_slice(&create_brush(2, RED));
            out.extend_from_slice(&select(2));
            out.extend_from_slice(&solid_pen(3, 6, BLACK));
            out.extend_from_slice(&select(3));
            out
        };

        let mut body = setup();
        body.extend_from_slice(&l_path(EMR_FILLPATH));
        let img = decode(&build(&body)).expect("FILLPATH decodes");
        assert_eq!(rgb(&img, 250, 150), RED, "FILLPATH closes the figure and fills the triangle");
        assert_eq!(rgb(&img, 200, 98), WHITE, "FILLPATH draws no outline outside the fill");

        let mut body = setup();
        body.extend_from_slice(&l_path(EMR_STROKEPATH));
        let img = decode(&build(&body)).expect("STROKEPATH decodes");
        assert_eq!(rgb(&img, 200, 100), BLACK, "STROKEPATH outlines the first edge");
        assert_eq!(rgb(&img, 300, 200), BLACK, "STROKEPATH outlines the second edge");
        assert_eq!(rgb(&img, 250, 150), WHITE, "STROKEPATH fills nothing");
        assert_eq!(rgb(&img, 200, 200), WHITE, "STROKEPATH leaves an open figure open");

        let mut body = setup();
        body.extend_from_slice(&l_path(EMR_STROKEANDFILLPATH));
        let img = decode(&build(&body)).expect("STROKEANDFILLPATH decodes");
        assert_eq!(rgb(&img, 250, 150), RED, "STROKEANDFILLPATH fills");
        assert_eq!(rgb(&img, 200, 200), BLACK, "STROKEANDFILLPATH closes the figure before stroking it");
    }

    #[test]
    fn drawing_records_inside_a_bracket_add_to_the_path_instead_of_painting() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&red_fill_no_pen());
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&polygon16_rect(100, 100, 200, 200));
        body.extend_from_slice(&bare(EMR_ENDPATH));
        let unpainted = decode(&build(&body)).expect("an unpainted completed path is legitimate GDI");
        assert_eq!(rgb(&unpainted, 150, 150), WHITE, "a polygon inside a bracket must not paint by itself");

        body.extend_from_slice(&paint_path_record(EMR_FILLPATH));
        let painted = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&painted, 150, 150), RED, "the polygon became a figure of the path");

        // ABORTPATH discards the path: nothing paints, and there is then
        // no path for FILLPATH to consume.
        let mut body = canvas_1to1();
        body.extend_from_slice(&red_fill_no_pen());
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&polygon16_rect(100, 100, 200, 200));
        body.extend_from_slice(&bare(EMR_ABORTPATH));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 150, 150), WHITE);
        body.extend_from_slice(&paint_path_record(EMR_FILLPATH));
        assert!(decode(&build(&body)).is_none(), "ABORTPATH leaves no path to paint");
    }

    #[test]
    fn line_records_draw_from_the_current_position_and_leave_it_at_their_end() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&black_pen_no_fill(6));
        body.extend_from_slice(&move_to(100, 100));
        body.extend_from_slice(&line_to(300, 100));
        body.extend_from_slice(&line_to(300, 300));
        body.extend_from_slice(&points16(EMR_POLYLINETO16, &[(500, 300), (500, 500)]));
        // From (500,500): a cubic bowing down to y = 650 at x = 600.
        body.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(500, 700), (700, 700), (700, 500)]));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 200, 100), BLACK, "LINETO from the MOVETOEX point");
        assert_eq!(rgb(&img, 300, 200), BLACK, "the second LINETO continues from the first's end");
        assert_eq!(rgb(&img, 400, 300), BLACK, "POLYLINETO16 continues from the LINETO's end");
        assert_eq!(rgb(&img, 500, 400), BLACK, "... through its own points");
        assert_eq!(rgb(&img, 600, 650), BLACK, "POLYBEZIERTO16 continues, as a real curve");
        assert_eq!(rgb(&img, 600, 500), WHITE, "not the straight chord");
        assert_eq!(rgb(&img, 200, 200), WHITE, "outside every segment");
    }

    #[test]
    fn an_empty_path_paints_nothing_and_still_decodes() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&red_fill_no_pen());
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&move_to(100, 100)); // a move alone: no figure
        body.extend_from_slice(&bare(EMR_CLOSEFIGURE)); // nothing to close
        body.extend_from_slice(&bare(EMR_ENDPATH));
        body.extend_from_slice(&paint_path_record(EMR_STROKEANDFILLPATH));
        let img = decode(&build(&body)).expect("an empty path is not an error");
        assert_eq!(rgb(&img, 100, 100), WHITE);
    }

    #[test]
    fn malformed_path_streams_decline_rather_than_guess() {
        let open_figure = || {
            let mut out = bare(EMR_BEGINPATH);
            out.extend_from_slice(&move_to(100, 100));
            out.extend_from_slice(&line_to(200, 100));
            out.extend_from_slice(&line_to(200, 200));
            out
        };
        let mut cases: Vec<(&str, Vec<u8>)> = vec![
            ("ENDPATH with no BEGINPATH", bare(EMR_ENDPATH)),
            ("FILLPATH with no path", paint_path_record(EMR_FILLPATH)),
            ("CLOSEFIGURE outside a bracket", bare(EMR_CLOSEFIGURE)),
            ("a bracket never closed before the end of the stream", open_figure()),
        ];
        let mut c = open_figure();
        c.extend_from_slice(&paint_path_record(EMR_STROKEPATH));
        cases.push(("STROKEPATH while the bracket is still open", c));
        let mut c = open_figure();
        c.extend_from_slice(&bare(EMR_ENDPATH));
        c.extend_from_slice(&paint_path_record(EMR_STROKEPATH));
        c.extend_from_slice(&paint_path_record(EMR_STROKEPATH));
        cases.push(("a path painted twice (the first paint consumes it)", c));
        let mut c = bare(EMR_BEGINPATH);
        c.extend_from_slice(&move_to(100, 100));
        c.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(100, 200), (200, 200)]));
        c.extend_from_slice(&bare(EMR_ENDPATH));
        c.extend_from_slice(&paint_path_record(EMR_FILLPATH));
        cases.push(("a bezier count that is not a multiple of 3", c));
        let mut c = move_to(100, 100);
        c.extend_from_slice(&points16(
            EMR_POLYBEZIERTO16,
            &[(100, 200), (200, 200), (200, 100), (300, 100)],
        ));
        cases.push(("the same, outside a bracket", c));
        let mut c = open_figure();
        c.extend_from_slice(&bare(EMR_SAVEDC));
        cases.push(("SAVEDC while a path exists", c));
        let mut c = open_figure();
        c.extend_from_slice(&ext_text_out_w((130, 100, 146, 117)));
        cases.push(("text inside a bracket", c));

        for (name, tail) in cases {
            let mut body = canvas_1to1();
            body.extend_from_slice(&red_fill_no_pen());
            body.extend_from_slice(&tail);
            assert!(decode(&build(&body)).is_none(), "{name} must decline the whole decode");
        }
    }

    /// Deterministic xorshift mutation of `base`: random byte overwrites,
    /// sometimes a truncation. The assertion is only that every call
    /// returns.
    fn fuzz_decode(base: &[u8], faces: &dyn WmfFaces, mut seed: u64, iterations: usize) {
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..iterations {
            let mut m = base.to_vec();
            for _ in 0..(1 + next() as usize % 6) {
                let i = next() as usize % m.len();
                m[i] = (next() % 256) as u8;
            }
            if next() % 3 == 0 {
                let keep = next() as usize % m.len();
                m.truncate(keep);
            }
            let _ = decode_emf(&m, faces);
        }
    }

    /// The record types a stream contains, in order.
    fn record_types(emf: &[u8]) -> Vec<u32> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos + 8 <= emf.len() {
            let t = u32::from_le_bytes([emf[pos], emf[pos + 1], emf[pos + 2], emf[pos + 3]]);
            let size = u32::from_le_bytes([emf[pos + 4], emf[pos + 5], emf[pos + 6], emf[pos + 7]]) as usize;
            out.push(t);
            if size < 8 {
                break;
            }
            pos += size;
        }
        out
    }

    /// Asserts a fuzz seed really exercises what it is meant to: it
    /// decodes, and it contains every record type in `required`. A past
    /// fuzz in this project silently never reached its new code because
    /// its seed lacked the record.
    fn assert_seed_reaches(base: &[u8], faces: &dyn WmfFaces, required: &[u32]) -> ImagePaint {
        let decoded = decode_emf(base, faces).expect("the fuzz seed must itself decode");
        let present = record_types(base);
        for t in required {
            assert!(present.contains(t), "the fuzz seed must contain record type {t}");
        }
        decoded
    }

    #[test]
    fn no_mutation_of_a_path_record_stream_can_panic_the_decoder() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&create_brush(2, RED));
        body.extend_from_slice(&select(2));
        body.extend_from_slice(&solid_pen(3, 4, BLACK));
        body.extend_from_slice(&select(3));
        body.extend_from_slice(&rounded_frame_path());
        body.extend_from_slice(&paint_path_record(EMR_STROKEANDFILLPATH));
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&polygon16_rect(600, 100, 700, 200));
        body.extend_from_slice(&polypolygon16_rects(&[(600, 300, 700, 400)]));
        body.extend_from_slice(&bare(EMR_ENDPATH));
        body.extend_from_slice(&paint_path_record(EMR_FILLPATH));
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&move_to(800, 100));
        body.extend_from_slice(&line_to(900, 100));
        body.extend_from_slice(&bare(EMR_ENDPATH));
        body.extend_from_slice(&paint_path_record(EMR_STROKEPATH));
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&bare(EMR_ABORTPATH));
        body.extend_from_slice(&move_to(800, 300));
        body.extend_from_slice(&line_to(900, 300));
        body.extend_from_slice(&points16(EMR_POLYLINETO16, &[(900, 400)]));
        body.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(900, 500), (1000, 500), (1000, 400)]));
        let base = build(&body);
        assert_seed_reaches(
            &base,
            &NoFaces,
            &[
                EMR_BEGINPATH,
                EMR_ENDPATH,
                EMR_ABORTPATH,
                EMR_CLOSEFIGURE,
                EMR_FILLPATH,
                EMR_STROKEPATH,
                EMR_STROKEANDFILLPATH,
                EMR_MOVETOEX,
                EMR_LINETO,
                EMR_POLYLINETO16,
                EMR_POLYBEZIERTO16,
                EMR_POLYGON16,
                EMR_POLYPOLYGON16,
            ],
        );
        fuzz_decode(&base, &NoFaces, 0x9E37_79B9_7F4A_7C15, 4000);
    }

    // -----------------------------------------------------------------
    // Text
    // -----------------------------------------------------------------

    /// Hands back the same real, well-formed font for every family.
    /// `font_test_data::AHEM`'s glyphs are solid em boxes (ascent 0.8 em,
    /// descent 0.2 em), so where a label painted is a pixel probe, not a
    /// shaping argument -- the fixture `crate::wmf`'s own text tests use.
    struct AhemFaces;

    impl WmfFaces for AhemFaces {
        fn face(&self, _family: &str, _bold: bool, _italic: bool) -> Option<&'static [u8]> {
            Some(font_test_data::AHEM)
        }
    }

    /// `EMR_EXTCREATEFONTINDIRECTW` with a bare 92-byte `LogFont`.
    fn create_font(handle: u32, height: i32, escapement: i32, underline: u8) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, handle);
        for v in [height, 0, escapement, escapement, 400] {
            push_i32(&mut p, v); // Height, Width, Escapement, Orientation, Weight
        }
        p.extend_from_slice(&[0, underline, 0, 0, 0, 0, 0, 0]); // Italic..PitchAndFamily
        let mut name = [0u8; 64];
        for (i, u) in "Calibri".encode_utf16().enumerate() {
            name[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        p.extend_from_slice(&name);
        record(EMR_EXTCREATEFONTINDIRECTW, &p)
    }

    fn set_u32_record(record_type: u32, v: u32) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, v);
        record(record_type, &p)
    }

    /// `EMR_EXTTEXTOUTW` with a real string and `Dx` array. `options`
    /// with `ETO_NO_RECT` omits the `Rectangle` field, as the format does.
    fn text_out(x: i32, y: i32, text: &str, dx: &[i32], options: u32) -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let rect_len = if options & ETO_NO_RECT != 0 { 0 } else { 16 };
        // Record offsets: 8 (type/size) + 16 Bounds + 12 (mode, scales)
        // + 8 Reference + 12 (Chars, offString, Options) + Rectangle + 4 offDx.
        let off_string = 8 + 16 + 12 + 8 + 12 + rect_len + 4;
        let string_len = (units.len() * 2 + 3) / 4 * 4;
        let off_dx = off_string + string_len;
        let mut p = Vec::new();
        for v in [0, 0, 0, 0] {
            push_i32(&mut p, v); // Bounds
        }
        push_u32(&mut p, GM_ADVANCED);
        push_f32(&mut p, 1.0);
        push_f32(&mut p, 1.0);
        push_i32(&mut p, x);
        push_i32(&mut p, y);
        push_u32(&mut p, units.len() as u32);
        push_u32(&mut p, off_string as u32);
        push_u32(&mut p, options);
        if rect_len != 0 {
            for v in [0, 0, -1, -1] {
                push_i32(&mut p, v); // the empty Rectangle real writers emit
            }
        }
        push_u32(&mut p, off_dx as u32);
        assert_eq!(p.len() + 8, off_string);
        for u in &units {
            p.extend_from_slice(&u.to_le_bytes());
        }
        while p.len() + 8 < off_dx {
            p.push(0);
        }
        for &d in dx {
            push_i32(&mut p, d);
        }
        record(EMR_EXTTEXTOUTW, &p)
    }

    /// Gives a `text_out` record the real `Bounds` GDI would declare for
    /// "XX" at (200,300) -- the extent the bounded omission is measured
    /// by when the text cannot be painted.
    fn with_bounds(mut t: Vec<u8>) -> Vec<u8> {
        for (i, v) in [200i32, 268, 340, 308].into_iter().enumerate() {
            t[8 + i * 4..12 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        t
    }

    /// A 1:1 canvas with a 40-unit Ahem font selected, red text,
    /// `TRANSPARENT`, and `align`.
    fn text_setup(align: u32) -> Vec<u8> {
        let mut body = canvas_1to1();
        body.extend_from_slice(&create_font(4, -40, 0, 0));
        body.extend_from_slice(&select(4));
        body.extend_from_slice(&set_u32_record(EMR_SETTEXTCOLOR, 0x001E_1EDC)); // RED
        body.extend_from_slice(&set_u32_record(EMR_SETBKMODE, BKMODE_TRANSPARENT));
        body.extend_from_slice(&set_u32_record(EMR_SETTEXTALIGN, align));
        body
    }

    #[test]
    fn text_paints_at_its_reference_point_with_the_records_own_advances() {
        // "XX" on baseline y=300 from x=200, Dx = 100 each. Ahem's X is a
        // 40x40 box from baseline-32 to baseline+8. The face's own
        // advance is 40, which would put the second X at 240..280; the
        // record says 300..340, and the record wins.
        let mut body = text_setup(TA_BASELINE);
        body.extend_from_slice(&text_out(200, 300, "XX", &[100, 100], 0));
        let img = decode_emf(&build(&body), &AhemFaces).expect("decodes");
        assert_eq!(rgb(&img, 220, 290), RED, "first glyph");
        assert_eq!(rgb(&img, 270, 290), WHITE, "the gap the record's own Dx leaves");
        assert_eq!(rgb(&img, 320, 290), RED, "second glyph, at x + Dx[0]");
        assert_eq!(rgb(&img, 220, 265), WHITE, "above the ascent");
        assert_eq!(rgb(&img, 220, 306), RED, "the descent hangs below the baseline");
        assert_eq!(rgb(&img, 220, 311), WHITE, "below the descent");
    }

    #[test]
    fn top_aligned_text_hangs_its_cell_from_the_reference_y() {
        // TA_TOP (GDI's default): the baseline is one ascent (32) below y.
        let mut body = text_setup(TA_TOP_LEFT);
        body.extend_from_slice(&text_out(200, 300, "X", &[40], ETO_NO_RECT));
        let img = decode_emf(&build(&body), &AhemFaces).expect("decodes");
        assert_eq!(rgb(&img, 220, 297), WHITE, "nothing above the reference y");
        assert_eq!(rgb(&img, 220, 302), RED, "the cell starts at the reference y");
        assert_eq!(rgb(&img, 220, 337), RED, "... and is one em tall");
        assert_eq!(rgb(&img, 220, 342), WHITE);
    }

    #[test]
    fn text_is_placed_and_sized_by_the_world_transform() {
        // aascu's own pattern: a fixed reference point translated into
        // place by the world transform -- here also scaled x2, so the em
        // becomes 80 pixels and the Dx advance 2 x 30.
        let mut body = text_setup(TA_BASELINE);
        let mut p = Vec::new();
        for v in [2.0f32, 0.0, 0.0, 2.0, 100.0, 50.0] {
            push_f32(&mut p, v);
        }
        push_u32(&mut p, MWT_SET);
        body.extend_from_slice(&record(EMR_MODIFYWORLDTRANSFORM, &p));
        // Logical (50,125) -> canvas (200,300); 80-px em.
        body.extend_from_slice(&text_out(50, 125, "XX", &[60, 60], 0));
        let img = decode_emf(&build(&body), &AhemFaces).expect("decodes");
        assert_eq!(rgb(&img, 240, 250), RED, "first glyph: 200..280 x 236..316");
        assert_eq!(rgb(&img, 290, 250), WHITE, "gap: the second glyph starts at 200 + 2*60");
        assert_eq!(rgb(&img, 360, 250), RED, "second glyph: 320..400");
        assert_eq!(rgb(&img, 240, 230), WHITE, "above the scaled ascent");
    }

    #[test]
    fn a_text_form_that_cannot_be_painted_falls_back_to_the_bounded_omission() {
        // Each variant must paint no text at all -- never a wrong one --
        // while the file still decodes over its painted background,
        // exactly as every text record did before text was painted.
        let variants: Vec<(&str, Vec<u8>)> = vec![
            ("OPAQUE background", set_u32_record(EMR_SETBKMODE, BKMODE_OPAQUE)),
            ("TA_CENTER", set_u32_record(EMR_SETTEXTALIGN, 6)),
            ("TA_UPDATECP", set_u32_record(EMR_SETTEXTALIGN, 1)),
            ("TA_BOTTOM", set_u32_record(EMR_SETTEXTALIGN, 8)),
            ("a stock font", select(0x8000_000D)),
            ("an escapement", {
                let mut v = create_font(5, -40, 900, 0);
                v.extend_from_slice(&select(5));
                v
            }),
            ("an underline", {
                let mut v = create_font(5, -40, 0, 1);
                v.extend_from_slice(&select(5));
                v
            }),
            ("a positive (cell) height", {
                let mut v = create_font(5, 40, 0, 0);
                v.extend_from_slice(&select(5));
                v
            }),
        ];
        for (name, tweak) in variants {
            let mut body = text_setup(TA_BASELINE);
            body.extend_from_slice(&tweak);
            body.extend_from_slice(&with_bounds(text_out(200, 300, "XX", &[100, 100], 0)));
            let img = decode_emf(&build(&body), &AhemFaces).unwrap_or_else(|| panic!("{name}: still decodes"));
            assert_eq!(rgb(&img, 220, 290), WHITE, "{name}: no text is painted");
        }

        // Option bits that change what the record paints.
        for (name, options) in [("ETO_OPAQUE", 0x2), ("ETO_CLIPPED", 0x4), ("ETO_GLYPH_INDEX", 0x10)] {
            let mut body = text_setup(TA_BASELINE);
            body.extend_from_slice(&with_bounds(text_out(200, 300, "XX", &[100, 100], options)));
            let img = decode_emf(&build(&body), &AhemFaces).unwrap_or_else(|| panic!("{name}: still decodes"));
            assert_eq!(rgb(&img, 220, 290), WHITE, "{name}: no text is painted");
        }

        // A string with a control character, and one the Dx array is too
        // short for.
        for (name, text, dx) in [("a control character", "X\u{7}", &[100, 100][..]), ("a short Dx array", "XX", &[100][..])] {
            let mut body = text_setup(TA_BASELINE);
            body.extend_from_slice(&with_bounds(text_out(200, 300, text, dx, 0)));
            // A short Dx array may run the record out entirely; either
            // way nothing may paint.
            if let Some(img) = decode_emf(&build(&body), &AhemFaces) {
                assert_eq!(rgb(&img, 220, 290), WHITE, "{name}: no text is painted");
            }
        }

        // No face at all: the same fallback.
        let mut body = text_setup(TA_BASELINE);
        body.extend_from_slice(&with_bounds(text_out(200, 300, "XX", &[100, 100], 0)));
        let img = decode_emf(&build(&body), &NoFaces).expect("no face: still decodes over the background");
        assert_eq!(rgb(&img, 220, 290), WHITE, "no face: no text is painted");
    }

    #[test]
    fn text_with_a_face_needs_no_painted_background() {
        // The omitted-ink gate guards *omission*. Text that really paints
        // is ink like any other, so a text-only metafile now decodes --
        // while the same file with no face still declines, as before.
        let mut body = Vec::new();
        body.extend_from_slice(&set_world_transform(1.0));
        body.extend_from_slice(&create_font(4, -40, 0, 0));
        body.extend_from_slice(&select(4));
        body.extend_from_slice(&set_u32_record(EMR_SETBKMODE, BKMODE_TRANSPARENT));
        body.extend_from_slice(&set_u32_record(EMR_SETTEXTALIGN, TA_BASELINE));
        body.extend_from_slice(&with_bounds(text_out(200, 300, "XX", &[100, 100], 0)));
        let img = decode_emf(&build(&body), &AhemFaces).expect("painted text is real ink");
        assert_eq!(px(&img, 220, 290), [0, 0, 0, 255], "default text colour is black");
        assert_eq!(px(&img, 270, 290), [0, 0, 0, 0], "transparent between glyphs");
        assert!(decode_emf(&build(&body), &NoFaces).is_none(), "omitted text alone still declines");
    }

    #[test]
    fn text_inside_a_path_bracket_still_declines_even_with_a_face() {
        let mut body = text_setup(TA_BASELINE);
        body.extend_from_slice(&bare(EMR_BEGINPATH));
        body.extend_from_slice(&text_out(200, 300, "XX", &[100, 100], 0));
        body.extend_from_slice(&bare(EMR_ENDPATH));
        assert!(decode_emf(&build(&body), &AhemFaces).is_none());
    }

    #[test]
    fn no_mutation_of_a_text_record_stream_can_panic_the_decoder() {
        // Seeded from a stream that paints real text with a real face, so
        // the mutations reach the LogFont parse, the string/Dx offsets
        // and the glyph painter -- asserted below, not assumed.
        let mut body = text_setup(TA_BASELINE);
        body.extend_from_slice(&text_out(200, 300, "XX", &[100, 100], 0));
        body.extend_from_slice(&set_u32_record(EMR_SETTEXTALIGN, TA_TOP_LEFT));
        body.extend_from_slice(&text_out(200, 400, "XXX", &[45, 45, 45], ETO_NO_RECT));
        let base = build(&body);
        let img = assert_seed_reaches(
            &base,
            &AhemFaces,
            &[
                EMR_EXTCREATEFONTINDIRECTW,
                EMR_EXTTEXTOUTW,
                EMR_SETTEXTALIGN,
                EMR_SETTEXTCOLOR,
                EMR_SETBKMODE,
                EMR_SELECTOBJECT,
            ],
        );
        assert_eq!(rgb(&img, 220, 290), RED, "the seed's first label must really paint");
        assert_eq!(rgb(&img, 220, 420), RED, "the seed's second label must really paint");
        fuzz_decode(&base, &AhemFaces, 0xD1B5_4A32_D192_ED03, 4000);
    }

    // -----------------------------------------------------------------
    // Clipping and EMR_CREATEPEN
    // -----------------------------------------------------------------

    fn intersect_clip(l: i32, t: i32, r: i32, b: i32) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [l, t, r, b] {
            push_i32(&mut p, v);
        }
        record(EMR_INTERSECTCLIPRECT, &p)
    }

    /// `EMR_EXTSELECTCLIPRGN`, `RGN_COPY`, one device rectangle -- the
    /// form aascu's chart sets around each label.
    fn select_clip_rect(l: i32, t: i32, r: i32, b: i32) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, 48); // cbRgnData
        push_u32(&mut p, RGN_COPY);
        for v in [32u32, 1, 1, 16] {
            push_u32(&mut p, v); // dwSize, iType, nCount, nRgnSize
        }
        for v in [l, t, r, b, l, t, r, b] {
            push_i32(&mut p, v); // rcBound, then the one rectangle
        }
        record(EMR_EXTSELECTCLIPRGN, &p)
    }

    fn create_pen(handle: u32, style: u32, width: i32, rgb: [u8; 3]) -> Vec<u8> {
        let mut p = Vec::new();
        push_u32(&mut p, handle);
        push_u32(&mut p, style);
        push_i32(&mut p, width);
        push_i32(&mut p, 0);
        push_u32(&mut p, u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16));
        record(EMR_CREATEPEN, &p)
    }

    /// A red square (50,50)-(250,250), no outline.
    fn red_square() -> Vec<u8> {
        let mut out = red_fill_no_pen();
        out.extend_from_slice(&polygon16_rect(50, 50, 250, 250));
        out
    }

    #[test]
    fn intersect_clip_rect_clips_later_drawing_and_excludes_its_right_and_bottom_edges() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&intersect_clip(100, 100, 200, 200));
        body.extend_from_slice(&red_square());
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 150, 150), RED, "inside the clip");
        assert_eq!(rgb(&img, 100, 100), RED, "the left/top edges are inside");
        assert_eq!(rgb(&img, 199, 199), RED);
        assert_eq!(rgb(&img, 200, 150), WHITE, "the right edge is excluded");
        assert_eq!(rgb(&img, 150, 200), WHITE, "the bottom edge is excluded");
        assert_eq!(rgb(&img, 60, 60), WHITE, "outside the clip, inside the square");
    }

    #[test]
    fn clip_rects_intersect_and_are_saved_and_restored_with_the_dc() {
        // Two intersecting clips leave only their overlap.
        let mut body = canvas_1to1();
        body.extend_from_slice(&intersect_clip(50, 50, 200, 200));
        body.extend_from_slice(&intersect_clip(100, 100, 250, 250));
        body.extend_from_slice(&red_square());
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 150, 150), RED, "the overlap");
        assert_eq!(rgb(&img, 75, 75), WHITE, "only in the first clip");
        assert_eq!(rgb(&img, 225, 225), WHITE, "only in the second clip");

        // RESTOREDC brings back the unclipped DC.
        let mut body = canvas_1to1();
        body.extend_from_slice(&bare(EMR_SAVEDC));
        body.extend_from_slice(&intersect_clip(100, 100, 200, 200));
        let mut p = Vec::new();
        push_i32(&mut p, -1);
        body.extend_from_slice(&record(EMR_RESTOREDC, &p));
        body.extend_from_slice(&red_square());
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 60, 60), RED, "the clip went with the restored DC");

        // A clip set in logical units is fixed in device space when it
        // is set: under a x2 world transform (100,100)-(150,150) is device
        // (200,200)-(300,300), and it stays there after the transform
        // changes back.
        let mut body = canvas_1to1();
        body.extend_from_slice(&set_world_transform(2.0));
        body.extend_from_slice(&intersect_clip(100, 100, 150, 150));
        body.extend_from_slice(&set_world_transform(1.0));
        body.extend_from_slice(&red_fill_no_pen());
        body.extend_from_slice(&polygon16_rect(150, 150, 350, 350));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 250, 250), RED, "inside the device-space clip");
        assert_eq!(rgb(&img, 175, 175), WHITE, "the clip is not re-read in the new transform");
        assert_eq!(rgb(&img, 320, 320), WHITE);
    }

    #[test]
    fn extselectcliprgn_and_intersectcliprect_compose() {
        // aascu's own pattern (a one-rectangle RGN_COPY), then a narrower
        // INTERSECTCLIPRECT on top.
        let mut body = canvas_1to1();
        body.extend_from_slice(&select_clip_rect(50, 50, 200, 200));
        body.extend_from_slice(&intersect_clip(100, 0, 1000, 1000));
        body.extend_from_slice(&red_square());
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 150, 150), RED);
        assert_eq!(rgb(&img, 75, 150), WHITE, "cut by the INTERSECTCLIPRECT");
        assert_eq!(rgb(&img, 150, 225), WHITE, "cut by the region");
    }

    #[test]
    fn every_painting_record_honors_an_empty_clip() {
        // Two disjoint INTERSECTCLIPRECTs leave an empty region: every
        // record `record_paints` lists must then leave the canvas exactly
        // as the background left it.
        let painting: Vec<(&str, Vec<u8>)> = vec![
            ("POLYGON16", polygon16_rect(50, 50, 250, 250)),
            ("POLYPOLYGON16", polypolygon16_rects(&[(50, 50, 250, 250)])),
            ("POLYLINE16", points16(EMR_POLYLINE16, &[(50, 150), (250, 150)])),
            ("POLYPOLYLINE16", {
                let mut p = Vec::new();
                for v in [0, 0, 0, 0] {
                    push_i32(&mut p, v);
                }
                push_u32(&mut p, 1);
                push_u32(&mut p, 2);
                push_u32(&mut p, 2);
                for (x, y) in [(50i16, 150i16), (250, 150)] {
                    p.extend_from_slice(&x.to_le_bytes());
                    p.extend_from_slice(&y.to_le_bytes());
                }
                record(EMR_POLYPOLYLINE16, &p)
            }),
            ("LINETO", {
                let mut v = move_to(50, 150);
                v.extend_from_slice(&line_to(250, 150));
                v
            }),
            ("POLYLINETO16", {
                let mut v = move_to(50, 150);
                v.extend_from_slice(&points16(EMR_POLYLINETO16, &[(250, 150)]));
                v
            }),
            ("POLYBEZIERTO16", {
                let mut v = move_to(50, 150);
                v.extend_from_slice(&points16(EMR_POLYBEZIERTO16, &[(100, 50), (200, 250), (250, 150)]));
                v
            }),
            ("FILLPATH", {
                let mut v = bare(EMR_BEGINPATH);
                v.extend_from_slice(&polygon16_rect(50, 50, 250, 250));
                v.extend_from_slice(&bare(EMR_ENDPATH));
                v.extend_from_slice(&paint_path_record(EMR_FILLPATH));
                v
            }),
            ("STROKEPATH", {
                let mut v = bare(EMR_BEGINPATH);
                v.extend_from_slice(&polygon16_rect(50, 50, 250, 250));
                v.extend_from_slice(&bare(EMR_ENDPATH));
                v.extend_from_slice(&paint_path_record(EMR_STROKEPATH));
                v
            }),
            ("STROKEANDFILLPATH", {
                let mut v = bare(EMR_BEGINPATH);
                v.extend_from_slice(&polygon16_rect(50, 50, 250, 250));
                v.extend_from_slice(&bare(EMR_ENDPATH));
                v.extend_from_slice(&paint_path_record(EMR_STROKEANDFILLPATH));
                v
            }),
            ("EXTTEXTOUTW", text_out(100, 180, "XX", &[60, 60], 0)),
            ("STRETCHDIBITS", blit_at(60, 60, 180, 180, 0)),
        ];
        let listed = [
            EMR_POLYGON16,
            EMR_POLYPOLYGON16,
            EMR_POLYLINE16,
            EMR_POLYPOLYLINE16,
            EMR_LINETO,
            EMR_POLYLINETO16,
            EMR_POLYBEZIERTO16,
            EMR_FILLPATH,
            EMR_STROKEPATH,
            EMR_STROKEANDFILLPATH,
            EMR_EXTTEXTOUTW,
            EMR_STRETCHDIBITS,
        ];
        for t in listed {
            assert!(record_paints(t), "record {t} must be clipped");
        }
        let setup = || {
            let mut body = text_setup(TA_BASELINE);
            body.extend_from_slice(&create_brush(2, RED));
            body.extend_from_slice(&select(2));
            body.extend_from_slice(&solid_pen(3, 9, [0, 0, 0]));
            body.extend_from_slice(&select(3));
            body
        };
        for (name, tail) in painting {
            // Unclipped, each really paints -- otherwise "paints nothing
            // under an empty clip" would prove nothing.
            let mut open = setup();
            open.extend_from_slice(&tail);
            let img = decode_emf(&build(&open), &AhemFaces).unwrap_or_else(|| panic!("{name}: decodes"));
            let painted = (40..260).any(|y| (40..260).any(|x| rgb(&img, x, y) != WHITE));
            assert!(painted, "{name}: must paint something when unclipped");

            let mut body = setup();
            body.extend_from_slice(&intersect_clip(0, 0, 10, 10));
            body.extend_from_slice(&intersect_clip(500, 500, 600, 600));
            body.extend_from_slice(&tail);
            let img = decode_emf(&build(&body), &AhemFaces).unwrap_or_else(|| panic!("{name}: decodes"));
            for y in (40..260).step_by(3) {
                for x in (40..260).step_by(3) {
                    assert_eq!(rgb(&img, x, y), WHITE, "{name} painted through an empty clip at ({x},{y})");
                }
            }
        }
    }

    #[test]
    fn createpen_strokes_solid_and_null_pens_and_refuses_the_rest() {
        // Width 0: GDI's one-pixel cosmetic pen, whatever the transform.
        let mut body = canvas_1to1();
        body.extend_from_slice(&create_pen(3, PS_SOLID, 0, RED));
        body.extend_from_slice(&select(3));
        body.extend_from_slice(&move_to(100, 150));
        body.extend_from_slice(&line_to(300, 150));
        let img = decode(&build(&body)).expect("decodes");
        assert_ne!(rgb(&img, 200, 150), WHITE, "a width-0 pen draws");
        assert_eq!(rgb(&img, 200, 152), WHITE, "one pixel wide, not more");

        // A logical width scales with the world transform: width 4 at x2
        // is 8 pixels.
        let mut body = canvas_1to1();
        body.extend_from_slice(&set_world_transform(2.0));
        body.extend_from_slice(&create_pen(3, PS_SOLID, 4, RED));
        body.extend_from_slice(&select(3));
        body.extend_from_slice(&move_to(50, 75));
        body.extend_from_slice(&line_to(150, 75));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 200, 153), RED, "inside the 8-px stroke");
        assert_eq!(rgb(&img, 200, 156), WHITE, "outside it");

        // PS_NULL: selected, strokes nothing.
        let mut body = canvas_1to1();
        body.extend_from_slice(&create_pen(3, PS_NULL, 5, RED));
        body.extend_from_slice(&select(3));
        body.extend_from_slice(&move_to(100, 150));
        body.extend_from_slice(&line_to(300, 150));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 200, 150), WHITE);

        // Dashed, inside-frame, extra bits, a negative width: refused.
        for (name, style, width) in [
            ("PS_DASH", 1, 1),
            ("PS_INSIDEFRAME", 6, 1),
            ("PS_SOLID with end-cap bits", PS_SOLID | PS_ENDCAP_FLAT, 1),
            ("a negative width", PS_SOLID, -2),
        ] {
            let mut body = canvas_1to1();
            body.extend_from_slice(&create_pen(3, style, width, RED));
            assert!(decode(&build(&body)).is_none(), "{name} must decline");
        }
    }

    #[test]
    fn a_clip_rotated_by_the_world_transform_declines() {
        let mut body = canvas_1to1();
        let mut p = Vec::new();
        for v in [0.0f32, 1.0, -1.0, 0.0, 0.0, 0.0] {
            push_f32(&mut p, v); // a 90-degree rotation
        }
        body.extend_from_slice(&record(EMR_SETWORLDTRANSFORM, &p));
        body.extend_from_slice(&intersect_clip(100, 100, 200, 200));
        assert!(decode(&build(&body)).is_none());
    }

    #[test]
    fn no_mutation_of_a_clipped_line_stream_can_panic_the_decoder() {
        // The ecodesign charts' own shape: CREATEPEN pens, nested
        // SAVEDC/INTERSECTCLIPRECT/RESTOREDC brackets, MOVETOEX+LINETO
        // gridlines, polygon bars, top-aligned text -- seeded from a stream
        // that really decodes and really contains each record.
        let mut body = canvas_1to1();
        body.extend_from_slice(&create_font(1, -24, 0, 0));
        body.extend_from_slice(&select(1));
        body.extend_from_slice(&set_u32_record(EMR_SETBKMODE, BKMODE_TRANSPARENT));
        body.extend_from_slice(&bare(EMR_SAVEDC));
        body.extend_from_slice(&intersect_clip(0, 0, 693, 462));
        body.extend_from_slice(&create_pen(2, PS_SOLID, 1, [0, 0, 0]));
        body.extend_from_slice(&select(2));
        for y in [100, 150, 200, 250] {
            body.extend_from_slice(&move_to(90, y));
            body.extend_from_slice(&line_to(600, y));
        }
        body.extend_from_slice(&select_clip_rect(80, 80, 620, 300));
        body.extend_from_slice(&create_brush(3, RED));
        body.extend_from_slice(&select(3));
        body.extend_from_slice(&polygon16_rect(140, 120, 200, 250));
        let mut p = Vec::new();
        push_i32(&mut p, -1);
        body.extend_from_slice(&record(EMR_RESTOREDC, &p));
        body.extend_from_slice(&text_out(40, 90, "100", &[14, 14, 14], 0));
        let base = build(&body);
        let img = assert_seed_reaches(
            &base,
            &AhemFaces,
            &[
                EMR_CREATEPEN,
                EMR_INTERSECTCLIPRECT,
                EMR_EXTSELECTCLIPRGN,
                EMR_SAVEDC,
                EMR_RESTOREDC,
                EMR_MOVETOEX,
                EMR_LINETO,
                EMR_POLYGON16,
                EMR_EXTTEXTOUTW,
            ],
        );
        assert_eq!(rgb(&img, 170, 200), RED, "the seed's clipped bar must really paint");
        fuzz_decode(&base, &AhemFaces, 0xA076_1D64_78BD_642F, 4000);
    }

    #[test]
    fn the_band_snapshot_puts_back_exactly_what_the_whole_canvas_snapshot_does() {
        // `ClipSnapshot::Bands` keeps only the pixels outside the clip; it
        // must restore the same canvas `crate::wmf::restore_outside_clip`
        // produces from a full snapshot, byte for byte, including for
        // clips touching or hanging off the canvas edges.
        let (w, h) = (41u32, 29u32);
        let mut seed = 0xC1_1_u64.wrapping_mul(0x9E37_79B9);
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut canvas = || {
            let mut pm = Pixmap::new(w, h).unwrap();
            for px in pm.data_mut().chunks_exact_mut(4) {
                let a = (next() % 256) as u8;
                for c in &mut px[..3] {
                    *c = (next() % (u64::from(a) + 1)) as u8;
                }
                px[3] = a;
            }
            pm
        };
        for (l, t, r, b) in [
            (0.0, 0.0, 41.0, 29.0),
            (7.0, 7.0, 34.0, 22.0),
            (-3.0, 5.0, 12.0, 40.0),
            (0.0, 0.0, 1.0, 1.0),
            (40.0, 28.0, 41.0, 29.0),
        ] {
            let rect = Rect::from_ltrb(l, t, r, b);
            let before = canvas();
            let snapshot = ClipSnapshot::take(&before, rect);
            assert!(matches!(snapshot, ClipSnapshot::Bands { .. }), "({l},{t})-({r},{b}) is whole-pixel");
            let after = canvas();
            let mut banded = after.clone();
            snapshot.restore(&mut banded).unwrap();
            let mut whole = after.clone();
            crate::wmf::restore_outside_clip(&mut whole, Some(before.data()), rect).unwrap();
            assert_eq!(banded.data(), whole.data(), "({l},{t})-({r},{b})");
        }
    }

    // -----------------------------------------------------------------
    // EMR_STRETCHDIBITS
    // -----------------------------------------------------------------

    /// A 32-bit `BI_RGB` `BITMAPINFOHEADER` and its pixel array, returned
    /// **separately** because `EMR_STRETCHDIBITS` stores the two at
    /// independent offsets and does not require them to be adjacent.
    ///
    /// Bottom-up, like every DIB this crate reads: the file's *last* row
    /// is the image's *top* row. Only the image's own top-left pixel is
    /// `corner`, so the marker is asymmetric in both axes and a row- or
    /// column-order bug shows up instead of cancelling out.
    ///
    /// `reserved` fills the fourth byte of every pixel -- the byte the
    /// format reserves and this crate discards. A test sets it to 0 (what
    /// the corpus bitmap carries) to prove it is not read as alpha.
    fn dib32(w: i32, h: i32, rgb: [u8; 3], corner: [u8; 3], reserved: u8) -> (Vec<u8>, Vec<u8>) {
        let mut bmi = Vec::new();
        push_u32(&mut bmi, 40); // biSize
        push_i32(&mut bmi, w);
        push_i32(&mut bmi, h);
        bmi.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        bmi.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
        for _ in 0..6 {
            push_u32(&mut bmi, 0); // BI_RGB, sizeImage, ppm x2, clrUsed, clrImportant
        }
        let (width, height) = (w.unsigned_abs() as usize, h.unsigned_abs() as usize);
        let mut bits = Vec::new();
        for row in 0..height {
            let is_top = row + 1 == height;
            for x in 0..width {
                let c = if is_top && x == 0 { corner } else { rgb };
                bits.extend_from_slice(&[c[2], c[1], c[0], reserved]);
            }
        }
        (bmi, bits)
    }

    /// `EMR_STRETCHDIBITS` (MS-EMF 2.3.1.7). `bmi` and `bits` are laid
    /// back to back after the fixed fields and `offBmiSrc`/`offBitsSrc`
    /// are their real offsets from the *record's* own start, which is
    /// what the record actually states.
    ///
    /// `Bounds` is derived from the destination rectangle, so a record
    /// this arm declines still has the self-declared extent the
    /// omitted-ink gate needs.
    fn stretch_dibits(
        dest: (i32, i32, i32, i32),
        src: (i32, i32, i32, i32),
        usage: u32,
        rop: u32,
        bmi: &[u8],
        bits: &[u8],
    ) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [dest.0, dest.1, dest.0 + dest.2 - 1, dest.1 + dest.3 - 1] {
            push_i32(&mut p, v); // Bounds, inclusive, as real writers emit
        }
        push_i32(&mut p, dest.0);
        push_i32(&mut p, dest.1);
        push_i32(&mut p, src.0);
        push_i32(&mut p, src.1);
        push_i32(&mut p, src.2);
        push_i32(&mut p, src.3);
        // 8 bytes of record header + 72 bytes of fixed fields.
        let off_bmi = 8 + 72;
        let bmi_padded = (bmi.len() + 3) & !3usize;
        let off_bits = off_bmi + bmi_padded;
        push_u32(&mut p, off_bmi as u32);
        push_u32(&mut p, bmi.len() as u32);
        push_u32(&mut p, off_bits as u32);
        push_u32(&mut p, bits.len() as u32);
        push_u32(&mut p, usage);
        push_u32(&mut p, rop);
        push_i32(&mut p, dest.2);
        push_i32(&mut p, dest.3);
        assert_eq!(p.len(), 72, "the fixed fields are 72 bytes");
        p.extend_from_slice(bmi);
        p.resize(72 + bmi_padded, 0);
        p.extend_from_slice(bits);
        while p.len() % 4 != 0 {
            p.push(0);
        }
        record(EMR_STRETCHDIBITS, &p)
    }

    /// The whole-bitmap, 1:1, `SRCCOPY` form, which is every corpus
    /// record's shape bar the stretch.
    fn blit_at(x: i32, y: i32, w: i32, h: i32, reserved: u8) -> Vec<u8> {
        let (bmi, bits) = dib32(w, h, RED, BLUE, reserved);
        stretch_dibits(
            (x, y, w, h),
            (0, 0, w, h),
            DIB_RGB_COLORS,
            crate::wmf::ROP_SRCCOPY,
            &bmi,
            &bits,
        )
    }

    #[test]
    fn a_metafile_that_is_only_a_bitmap_paints_its_picture_instead_of_declining() {
        // `poi_at.ecodesign...elektronik`'s own `ppt/media/image24.emf`,
        // in miniature: header, one `EMR_STRETCHDIBITS` over the whole
        // frame, EOF. Nothing else. The bitmap *is* the content, so the
        // omitted-ink gate was right to refuse this shape while the
        // record was skipped -- the fix is to paint it, after which the
        // gate has nothing left to fire on.
        let (bmi, bits) = dib32(16, 12, RED, BLUE, 0);
        let body = stretch_dibits(
            (0, 0, 1575, 1012),
            (0, 0, 16, 12),
            DIB_RGB_COLORS,
            crate::wmf::ROP_SRCCOPY,
            &bmi,
            &bits,
        );
        let img = decode(&build(&body)).expect("a metafile that is only a bitmap must decode");
        assert_eq!((img.width, img.height), (1575, 1012));
        // Stretched 16x12 -> 1575x1012: the image's own top-left texel
        // covers roughly the first 98 x 84 device pixels.
        assert_eq!(rgb(&img, 10, 10), BLUE, "the image's top-left texel is at the top left");
        assert_eq!(rgb(&img, 800, 500), RED, "the rest of the bitmap");
        assert_eq!(rgb(&img, 1560, 1000), RED, "stretched all the way to the far corner");
        assert_eq!(px(&img, 10, 10)[3], 255, "a BI_RGB bitmap is opaque");
    }

    #[test]
    fn the_thirty_two_bit_forms_fourth_byte_is_reserved_rather_than_alpha() {
        // The corpus bitmap has that byte at 0 in all 180,931 of its
        // pixels. Reading it as alpha would turn a 493x367 data table
        // into a fully transparent canvas, so this is not a detail.
        for reserved in [0u8, 0x7F, 0xFF] {
            let mut body = canvas_1to1();
            body.extend_from_slice(&blit_at(100, 100, 40, 30, reserved));
            let img = decode(&build(&body)).expect("decodes");
            assert_eq!(
                px(&img, 120, 115),
                [RED[0], RED[1], RED[2], 255],
                "reserved byte {reserved:#04x} must not reach the alpha channel"
            );
        }
    }

    #[test]
    fn the_bitmap_lands_on_the_destination_rectangle_the_right_way_up() {
        let mut body = canvas_1to1();
        body.extend_from_slice(&blit_at(100, 100, 40, 30, 0));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 100, 100), BLUE, "the image's top-left texel at the destination's top left");
        assert_eq!(rgb(&img, 139, 129), RED, "the far corner is not the marker");
        assert_eq!(rgb(&img, 120, 115), RED, "the body of the bitmap");
        assert_eq!(rgb(&img, 99, 115), WHITE, "nothing left of the destination");
        assert_eq!(rgb(&img, 140, 115), WHITE, "nothing right of it");
        assert_eq!(rgb(&img, 120, 99), WHITE, "nothing above it");
        assert_eq!(rgb(&img, 120, 130), WHITE, "nothing below it");
    }

    #[test]
    fn a_source_rectangle_larger_than_the_bitmap_keeps_the_records_own_scale() {
        // The corpus record's own shape: `image24.emf` declares `cxSrc`
        // 496 for a 493-wide bitmap, with `cxDest` 496 as well. GDI
        // transfers the pixels the bitmap has at the scale the record
        // states and never writes the remainder -- so the bitmap lands
        // 1:1 and the columns it has no pixels for stay as they were,
        // rather than the bitmap being stretched to fill them.
        let (bmi, bits) = dib32(40, 30, RED, BLUE, 0);
        let mut body = canvas_1to1();
        body.extend_from_slice(&stretch_dibits(
            (100, 100, 43, 30),
            (0, 0, 43, 30),
            DIB_RGB_COLORS,
            crate::wmf::ROP_SRCCOPY,
            &bmi,
            &bits,
        ));
        let img = decode(&build(&body)).expect("decodes");
        assert_eq!(rgb(&img, 100, 100), BLUE, "still 1:1 from the destination's corner");
        assert_eq!(rgb(&img, 139, 115), RED, "the bitmap's own last column is painted");
        assert_eq!(rgb(&img, 140, 115), WHITE, "the three columns it has no pixels for are not");
    }

    #[test]
    fn the_source_bearing_raster_operations_composite_and_the_rest_decline() {
        // `poi_bug54570`'s 16 bitmap records are the icon idiom: a
        // `SRCPAINT` half and a `SRCAND` half over the same rectangle.
        // Both must reach the canvas, and both must combine with what is
        // already there rather than replace it.
        let under = |rgbv: [u8; 3]| {
            let mut body = canvas_1to1();
            body.extend_from_slice(&create_brush(2, rgbv));
            body.extend_from_slice(&select(2));
            body.extend_from_slice(&select(0x8000_0008)); // NULL_PEN
            body.extend_from_slice(&polygon16_rect(90, 90, 160, 150));
            body
        };
        let (bmi, bits) = dib32(40, 30, [0x0F, 0xF0, 0x33], [0x0F, 0xF0, 0x33], 0);
        for (rop, dest_rgb, want) in [
            (crate::wmf::ROP_SRCAND, [0xFF, 0x0F, 0x55], [0x0F, 0x00, 0x11]),
            (crate::wmf::ROP_SRCPAINT, [0xF0, 0x0F, 0x44], [0xFF, 0xFF, 0x77]),
        ] {
            let mut body = under(dest_rgb);
            body.extend_from_slice(&stretch_dibits(
                (100, 100, 40, 30),
                (0, 0, 40, 30),
                DIB_RGB_COLORS,
                rop,
                &bmi,
                &bits,
            ));
            let img = decode(&build(&body)).expect("decodes");
            assert_eq!(rgb(&img, 120, 115), want, "rop {rop:#010x} must combine with the destination");
            assert_eq!(rgb(&img, 95, 115), dest_rgb, "and touch nothing outside its rectangle");
        }
    }

    /// The forms `paint_stretch_dibits` declines, each paired with what
    /// makes it unpaintable. Shared by the two tests below so the very
    /// same list is proved to paint nothing *and* to be accounted as
    /// omitted ink rather than to decline a file.
    fn unpaintable_bitmap_records() -> Vec<(&'static str, Vec<u8>)> {
        let (bmi, bits) = dib32(40, 30, RED, BLUE, 0);
        let form = |usage, rop, src: (i32, i32, i32, i32)| {
            stretch_dibits((100, 100, 40, 30), src, usage, rop, &bmi, &bits)
        };
        let whole = (0, 0, 40, 30);
        let mut out = vec![
            // DIB_PAL_COLORS: the color table is indices into the DC's
            // own logical palette, which this module does not track.
            ("DIB_PAL_COLORS", form(1, crate::wmf::ROP_SRCCOPY, whole)),
            // SRCINVERT has a source operand but is not one of the three
            // raster operations this module can express.
            ("SRCINVERT", form(DIB_RGB_COLORS, 0x0066_0046, whole)),
            // PATCOPY has no source operand at all.
            ("PATCOPY", form(DIB_RGB_COLORS, 0x00F0_0021, whole)),
            // A source rectangle offset into the bitmap would have to be
            // resolved against a bottom-up DIB's bottom-left origin.
            ("an offset source rectangle", form(DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, (1, 0, 39, 30))),
            ("a source rectangle inside the bitmap", form(DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, (0, 0, 20, 15))),
            ("an empty source rectangle", form(DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, (0, 0, 0, 0))),
        ];
        // A destination rectangle with no extent. Patched in place
        // rather than built that way, so its `Bounds` stays a real
        // rectangle: an *inverted* `Bounds` has no self-declared extent
        // at all and declines the whole file (which
        // `an_omitted_record_with_no_declared_extent_bails_rather_than_
        // being_guessed_at` already pins), and that is a different rule
        // from the one under test here.
        let mut empty_dest = form(DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, whole);
        empty_dest[8 + 64..8 + 68].copy_from_slice(&0i32.to_le_bytes()); // cxDest
        out.push(("an empty destination rectangle", empty_dest));
        // `offBitsSrc` past the end of the record: both slices are cut
        // from the record, so this fails rather than reading past it.
        let mut past_end = form(DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, whole);
        past_end[8 + 48..8 + 52].copy_from_slice(&0xFFFF_0000u32.to_le_bytes());
        out.push(("offBitsSrc past the record", past_end));
        // A header declaring more rows than `cbBitsSrc` carries.
        let mut short_bits = form(DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, whole);
        short_bits[8 + 52..8 + 56].copy_from_slice(&64u32.to_le_bytes());
        out.push(("a pixel array shorter than the header declares", short_bits));
        // Absurd dimensions, rejected before anything is allocated for
        // them: 10^10 pixels would be 40 GB of RGBA.
        let (one_px, _) = dib32(1, 1, RED, BLUE, 0);
        let mut huge = one_px.clone();
        huge[4..8].copy_from_slice(&100_000i32.to_le_bytes());
        huge[8..12].copy_from_slice(&100_000i32.to_le_bytes());
        out.push((
            "a header declaring a 100000x100000 bitmap",
            stretch_dibits((100, 100, 40, 30), whole, DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, &huge, &[0u8; 4]),
        ));
        // A top-down DIB: legal, and the opposite row order.
        let mut top_down = bmi.clone();
        top_down[8..12].copy_from_slice(&(-30i32).to_le_bytes());
        out.push((
            "a top-down DIB",
            stretch_dibits((100, 100, 40, 30), whole, DIB_RGB_COLORS, crate::wmf::ROP_SRCCOPY, &top_down, &bits),
        ));
        out
    }

    #[test]
    fn an_unpaintable_bitmap_paints_nothing_at_all_rather_than_something_wrong() {
        for (name, tail) in unpaintable_bitmap_records() {
            let mut body = canvas_1to1();
            body.extend_from_slice(&tail);
            let img = decode(&build(&body))
                .unwrap_or_else(|| panic!("{name}: must still decode over a background"));
            for y in (95..140).step_by(3) {
                for x in (95..145).step_by(3) {
                    assert_eq!(rgb(&img, x, y), WHITE, "{name} painted at ({x},{y})");
                }
            }
        }
        // And the same shape really does paint when nothing is wrong
        // with it, or the loop above would prove nothing.
        let mut body = canvas_1to1();
        body.extend_from_slice(&blit_at(100, 100, 40, 30, 0));
        let img = decode(&build(&body)).expect("decodes");
        assert_ne!(rgb(&img, 120, 115), WHITE);
    }

    #[test]
    fn an_unpaintable_bitmap_is_omitted_ink_rather_than_a_declined_file() {
        // The whole point of the fallback: a form this arm cannot paint
        // is accounted exactly as every bitmap record was before bitmaps
        // were painted at all, so no file that decoded before can start
        // declining because of its bitmaps. Over a background it decodes;
        // as the only content in the file, the gate still refuses it.
        for (name, tail) in unpaintable_bitmap_records() {
            let mut over = canvas_1to1();
            over.extend_from_slice(&tail);
            assert!(decode(&build(&over)).is_some(), "{name}: omitted over a background still decodes");

            let mut alone = set_world_transform(1.0);
            alone.extend_from_slice(&tail);
            assert!(
                decode(&build(&alone)).is_none(),
                "{name}: with nothing painted underneath the gate must still refuse"
            );
        }
    }

    #[test]
    fn a_rotated_world_transform_declines_the_blit_rather_than_approximating_it() {
        // `blit_dib_rop` samples axis-aligned device spans, so a rotation
        // or a shear is not something it can express. Declined, and then
        // accounted as omitted ink like any other unpaintable form.
        let mut p = Vec::new();
        for v in [0.0f32, 1.0, -1.0, 0.0, 0.0, 0.0] {
            push_f32(&mut p, v); // a 90-degree rotation
        }
        let mut body = canvas_1to1();
        body.extend_from_slice(&record(EMR_SETWORLDTRANSFORM, &p));
        body.extend_from_slice(&blit_at(100, 100, 40, 30, 0));
        let img = decode(&build(&body)).expect("still decodes over a background");
        for y in (95..140).step_by(3) {
            for x in (95..145).step_by(3) {
                assert_eq!(rgb(&img, x, y), WHITE, "a rotated blit painted at ({x},{y})");
            }
        }
    }

    #[test]
    fn no_mutation_of_a_bitmap_record_stream_can_panic_the_decoder() {
        // Seeded from a stream that really contains record 81 -- the trap
        // `assert_seed_reaches` exists for, and the one a past fuzz in
        // this project fell into by seeding from a file without it.
        let mut body = canvas_1to1();
        body.extend_from_slice(&blit_at(100, 100, 40, 30, 0));
        body.extend_from_slice(&blit_at(300, 100, 40, 30, 0xFF));
        let (bmi, bits) = dib32(16, 12, RED, BLUE, 0);
        body.extend_from_slice(&stretch_dibits(
            (500, 100, 160, 120),
            (0, 0, 16, 12),
            DIB_RGB_COLORS,
            crate::wmf::ROP_SRCAND,
            &bmi,
            &bits,
        ));
        body.extend_from_slice(&intersect_clip(0, 0, 520, 520));
        body.extend_from_slice(&blit_at(700, 100, 40, 30, 0));
        let base = build(&body);
        assert_seed_reaches(&base, &NoFaces, &[EMR_STRETCHDIBITS, EMR_INTERSECTCLIPRECT]);
        fuzz_decode(&base, &NoFaces, 0x5D1B_C0DE_8A3F_1E77, 4000);
    }
}
