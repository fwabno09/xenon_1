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
//! | `META_SELECTOBJECT` / `META_DELETEOBJECT` | the GDI object table (pens/brushes/fonts; index reuse follows GDI's documented "smallest free slot" rule) |
//! | `META_PATBLT` | `PATCOPY`(`0x00F00021`) only -- a brush-filled rectangle, **no pen outline** (a bit-block fill, unlike `META_RECTANGLE`). Every other raster op bails |
//! | `META_ESCAPE` | parsed and unconditionally ignored -- MS-WMF's own documented behavior for an escape function a playback device does not recognize, not a guess |
//!
//! **Parsed, validated, and painting nothing** -- records that only ever
//! change device-context state this module's own painting records never
//! consult. Each is still *validated* (an out-of-range enum, or a
//! palette-relative `COLORREF`, still bails) so that "we ignored it"
//! never quietly becomes "we misread it":
//!
//! | Record | Why ignoring it is lossless |
//! |---|---|
//! | `META_SETBKMODE` | `TRANSPARENT`(1)/`OPAQUE`(2) only. Background mode applies solely to text backgrounds and hatch-brush gaps -- this module draws neither |
//! | `META_SETBKCOLOR` | same reasoning: consumed only by text/hatch painting |
//! | `META_SETTEXTCOLOR` / `META_SETTEXTALIGN` | text-only state, and no text record ever paints here |
//! | `META_CREATEFONTINDIRECT` | never drawn with -- but it **must** still occupy an object-table slot, because `META_SELECTOBJECT`'s index is a position in that shared table. Dropping the slot would silently shift every later index and select the *wrong brush*. Selecting a font is then a no-op on the paint state |
//!
//! # The bounded "omitted ink" exception (and why it is not a slippery slope)
//!
//! Two records -- `META_EXTTEXTOUT` and `META_DIBBITBLT` -- *do* produce
//! ink this module cannot reproduce (it has no text shaper and no DIB
//! blitter). The all-or-nothing rule above would bail the whole file on
//! sight of either. For one real, measured shape of file that is the
//! wrong call: an ActiveX control preview is a solid `META_PATBLT`
//! background covering the entire metafile window, with a small label and
//! a checkbox glyph on top. Declining paints *nothing at all*; drawing
//! just the background is measurably far closer to PowerPoint's own
//! render (`lo_sd_control_background_color`: blurred mean absolute error
//! `36.77 -> 2.68`, coverage `0% -> 99%`).
//!
//! So these two records may be **skipped rather than drawn**, but only
//! inside a gate that makes the "a picture is the whole content" failure
//! mode impossible. At `META_EOF`, if any ink was omitted, the decode
//! additionally requires **both**:
//!
//! 1. some single solid `META_PATBLT` fill covered at least
//!    [`MIN_PAINTED_COVERAGE`] of the metafile window -- so a file whose
//!    only content is the text or the bitmap (nothing painted underneath)
//!    still declines, exactly as before. Only `META_PATBLT` counts
//!    toward this, deliberately: it is the record the real corpus uses
//!    for a control background, and admitting `META_RECTANGLE` too would
//!    widen the exception past the evidence for it. A metafile that
//!    backgrounds itself with `META_RECTANGLE` and then omits ink
//!    therefore still declines -- the conservative direction; and
//! 2. the omitted ink's own combined destination area is at most
//!    [`MAX_OMITTED_INK`] of that window -- so a full-window
//!    `META_DIBBITBLT` (a metafile that is really just a wrapped bitmap)
//!    declines instead of rendering as a bare colored rectangle.
//!
//! Both bounds are on each record's **own declared destination
//! rectangle**, never on an estimate: a `META_EXTTEXTOUT` that carries no
//! `Rectangle` field (neither `ETO_OPAQUE` nor `ETO_CLIPPED`) has no
//! self-declared extent to bound, and bails rather than being guessed at.
//! Omission is also always *subtractive* -- it paints less, never a wrong
//! color -- so the residual is a missing label, never a fabricated one.
//!
//! **Explicitly out of scope, bails on sight**: `META_TEXTOUT` (the
//! non-`EXT` form -- it carries no self-declared rectangle, so the
//! omitted-ink gate above cannot bound it), every raster/DIB record other
//! than the bounded `META_DIBBITBLT` case above
//! (`META_STRETCHDIB`/`META_DIBSTRETCHBLT`/`META_BITBLT`/
//! `META_STRETCHBLT`/`META_SETDIBTODEV`/`META_DIBCREATEPATTERNBRUSH`),
//! every clip-region record
//! (`META_SELECTCLIPREGION`/`META_INTERSECTCLIPRECT`/
//! `META_EXCLUDECLIPRECT`/`META_OFFSETCLIPRGN`/`META_CREATEREGION`), the
//! whole palette family, arcs/pies/chords/round-rects/flood-fills/
//! set-pixel, viewport records (`META_SETVIEWPORTORG`/`EXT`,
//! `META_OFFSETWINDOWORG`/`VIEWPORTORG`, `META_SCALEWINDOWEXT`/
//! `VIEWPORTEXT`), and any WMF opcode this module does not name above at
//! all. `docs/decisions/media-intake-005-wmf-vector-decode.md`'s own
//! corpus survey found real fixtures whose record streams are dominated by
//! several of these (`META_DIBSTRETCHBLT` + `META_EXTTEXTOUT` "OLE package
//! icon" previews; `META_EXTTEXTOUT`-only text renders) -- those still
//! correctly bail, the latter now via the omitted-ink gate's own
//! "something must have been painted underneath" arm rather than on
//! sight, not a guess.
//!
//! **Bounded by the corpus, on purpose.** Every raster op above the one
//! `PATCOPY` this module implements -- `BLACKNESS`, `WHITENESS`,
//! `PATINVERT`, `DSTINVERT`, `SRCAND`, `SRCINVERT`, ... -- is refused
//! rather than approximated, because none occurs anywhere in
//! `Test_Examples` and a misread raster op paints a confidently wrong
//! *color* rather than failing visibly. The same reasoning already keeps
//! LZW out of this crate's TIFF decoder. `patblt_declines_every_raster_op_
//! but_patcopy` pins the refusal so a future reader cannot mistake
//! "unimplemented" for "unreachable".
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

/// `META_PATBLT`'s only supported ternary raster operation: `PATCOPY`
/// ("copy the brush pattern to the destination"). Every other op --
/// `BLACKNESS`, `WHITENESS`, `PATINVERT`, `DSTINVERT`, ... -- is refused
/// at the record, see the module doc comment's "Bounded by the corpus".
const ROP_PATCOPY: u32 = 0x00F0_0021;

/// `META_DIBBITBLT`'s only recognized raster operation, `SRCCOPY`. It is
/// the one op whose *presence of a source bitmap* this module relies on
/// to know the record carries no `Reserved` field (MS-WMF 2.3.1.2: the
/// field exists only when the raster op has no source operand), so the
/// destination rectangle it reads is at a known offset rather than a
/// guessed one.
const ROP_SRCCOPY: u32 = 0x00CC_0020;

/// `META_SETBKMODE` values GDI defines: `TRANSPARENT` and `OPAQUE`.
const BKMODE_TRANSPARENT: u16 = 1;
const BKMODE_OPAQUE: u16 = 2;

/// `META_EXTTEXTOUT` `fwOpts` bits that make the optional `Rectangle`
/// field present (MS-WMF 2.3.5.2): `ETO_OPAQUE` and `ETO_CLIPPED`.
const ETO_OPAQUE: u16 = 0x0002;
const ETO_CLIPPED: u16 = 0x0004;

/// The omitted-ink gate's "something real was painted underneath" bound:
/// a single solid fill must have covered at least this fraction of the
/// metafile window before any ink may be skipped. See the module doc
/// comment. Set just under 1.0 so a background fill that is inset by a
/// pixel of rounding still qualifies, while a file with *no* background
/// (a text-only or bitmap-only metafile) cannot.
const MIN_PAINTED_COVERAGE: f64 = 0.90;

/// The omitted-ink gate's upper bound on what may be skipped, as a
/// fraction of the metafile window. A full-window `META_DIBBITBLT` -- a
/// metafile that is really just a wrapped bitmap -- exceeds this and
/// declines, rather than rendering as a bare colored rectangle.
const MAX_OMITTED_INK: f64 = 0.50;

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
/// (`META_CREATEPALETTE`, ...) bails the whole decode outright (this
/// module's own "all-or-nothing" doc-comment section) rather than
/// occupying a placeholder table slot.
#[derive(Clone, Copy)]
enum GdiObject {
    Pen(PenState),
    Brush(BrushState),
    /// A `META_CREATEFONTINDIRECT` font. Deliberately carries **no
    /// state**: this module never draws text, so nothing about the
    /// `LOGFONT` is load-bearing. The variant exists purely to hold the
    /// object-table slot the font really occupies -- `META_SELECTOBJECT`
    /// indexes that shared table by position, so omitting the slot would
    /// renumber every later object and silently select the wrong brush.
    /// Selecting one is a deliberate no-op on the paint state.
    Font,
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

/// `META_PATBLT`'s fill: the brush color over `rect`, and **nothing
/// else**. Deliberately not [`paint_box`]: a pattern block transfer has no
/// pen outline, so reusing `paint_box` here would draw a hairline border
/// around every filled rectangle that GDI does not draw.
///
/// Anti-aliasing is off, unlike every other paint in this module. A
/// `PATBLT` is a *bit-block* operation on whole device pixels, and these
/// rectangles are overwhelmingly axis-aligned and edge-to-edge; leaving AA
/// on blends a half-intensity seam along any edge that lands mid-pixel,
/// which is visible as a pale rule between two adjacent fills.
fn fill_rect_no_outline(pm: &mut Pixmap, rect: Rect, rgb: [u8; 3]) {
    let mut paint = solid_paint(rgb);
    paint.anti_alias = false;
    let mut pb = PathBuilder::new();
    pb.push_rect(rect);
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// The area of the metafile window currently in force, in logical units
/// squared, as the denominator for the omitted-ink gate's fractions.
/// `None` when no usable window has been established -- which makes any
/// record that needs to bound itself against the window decline rather
/// than divide by a degenerate extent.
fn window_area(dc: &DcState) -> Option<f64> {
    if !dc.has_window {
        return None;
    }
    let area = f64::from(dc.window_ext.0.abs()) * f64::from(dc.window_ext.1.abs());
    if area > 0.0 {
        Some(area)
    } else {
        None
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

    // The bounded "omitted ink" gate's two accumulators. Both are stored
    // as a **fraction of the metafile window in force for that record**,
    // not as an absolute logical area: a `META_SETWINDOWEXT` may change
    // the mapping partway through a file, and a fraction is the only form
    // that stays comparable across such a change (it is also exactly what
    // the gate wants to compare). Both are fed only from a record's own
    // *declared* rectangle -- never an estimate. See the module doc
    // comment's "bounded omitted ink exception"; checked once at
    // `META_EOF`, so a file that omits ink and never paints a background
    // still declines.
    let mut largest_opaque_fill = 0f64;
    let mut omitted_ink = 0f64;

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
            0x02FB => {
                // META_CREATEFONTINDIRECT: never drawn with -- but it
                // MUST take an object-table slot. `META_SELECTOBJECT`
                // indexes one shared table by position, so silently
                // dropping the font would shift every later index down
                // and select the wrong brush. The real fixture behind
                // this arm (`lo_sd_control_background_color`'s control
                // previews) creates brush=slot 0 then font=slot 1 and
                // then selects 1: without the slot, that select would
                // either miss the table or land on the brush.
                //
                // Nothing in the `LOGFONT` is read: this module has no
                // text path, so height/face/charset are all inert. The
                // record's own declared length is still respected by the
                // shared `record_end` bookkeeping below.
                push_object(&mut objects, GdiObject::Font);
            }
            0x0102 => {
                // META_SETBKMODE: validated, then ignored -- background
                // mode is consumed only by text backgrounds and
                // hatch-brush gaps, neither of which this module paints.
                // An out-of-range value still bails, so "ignored" can
                // never quietly become "misread".
                let mode = WmfCursor::new(params).u16_le()?;
                if mode != BKMODE_TRANSPARENT && mode != BKMODE_OPAQUE {
                    return None;
                }
            }
            0x0201 | 0x0209 => {
                // META_SETBKCOLOR / META_SETTEXTCOLOR: same reasoning --
                // both are consumed only by painting this module never
                // does. Still run through `colorref_to_rgb`, so a
                // palette-relative COLORREF bails here exactly as it
                // does at `META_CREATE{PEN,BRUSH}INDIRECT`.
                let colorref = WmfCursor::new(params).u32_le()?;
                colorref_to_rgb(colorref)?;
            }
            0x012E => {
                // META_SETTEXTALIGN: text-only state, and no text record
                // ever paints here. Read for its length only.
                WmfCursor::new(params).u16_le()?;
            }
            0x061D => {
                // META_PATBLT -- MS-WMF 2.3.3.3. Params are
                // RasterOperation (u32), then Height, Width, YLeft,
                // XLeft as i16 (verified field-by-field against the spec
                // and against the corpus: the control previews' first
                // PATBLT reads Width/Height exactly equal to the
                // `META_SETWINDOWEXT` extent, and the second's
                // XLeft + Width lands exactly on that extent -- a
                // transposed Width/Height or a shifted offset could not
                // produce both).
                //
                // Unlike `META_RECTANGLE` this is a bit-block fill: the
                // brush fills the rectangle and **no pen outline is
                // drawn**. Painting a border here would draw a hairline
                // box around every control preview that PowerPoint does
                // not draw.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let rop = pc.u32_le()?;
                if rop != ROP_PATCOPY {
                    return None;
                }
                let height = i32::from(pc.i16_le()?);
                let width = i32::from(pc.i16_le()?);
                let y_left = i32::from(pc.i16_le()?);
                let x_left = i32::from(pc.i16_le()?);
                // GDI allows a negative Width/Height, extending the
                // rectangle in the negative direction; normalize rather
                // than dropping the record.
                let (left, right) = (x_left.min(x_left + width), x_left.max(x_left + width));
                let (top, bottom) = (y_left.min(y_left + height), y_left.max(y_left + height));
                let pm = ensure_canvas(&mut canvas, &mut canvas_w, &mut canvas_h, dc.window_ext)?;
                if let Some(rect) = box_rect(&dc, canvas_w, canvas_h, left, top, right, bottom) {
                    if let Some(rgb) = brush_rgb(&dc) {
                        fill_rect_no_outline(pm, rect, rgb);
                        // Opaque solid coverage, for the omitted-ink
                        // gate -- as a fraction of the window in force
                        // here, so it stays independent of both the
                        // canvas size and any later mapping change.
                        let area = f64::from(right - left) * f64::from(bottom - top);
                        largest_opaque_fill = largest_opaque_fill.max(area / window_area(&dc)?);
                    }
                }
            }
            0x0A32 => {
                // META_EXTTEXTOUT -- deliberately NOT drawn, and charged
                // to the omitted-ink budget instead of bailing. See the
                // module doc comment's own "bounded omitted ink"
                // section. MS-WMF 2.3.5.2 field order: Y, X,
                // StringLength, fwOpts, then the optional Rectangle.
                //
                // The Rectangle is the ONLY thing that makes this record
                // skippable: it is the record's own declared extent, so
                // the budget below bounds real geometry rather than an
                // estimate. Without it (neither ETO_OPAQUE nor
                // ETO_CLIPPED) the text's footprint would have to be
                // guessed from the font metrics this module deliberately
                // does not track -- so that form bails.
                let mut pc = WmfCursor::new(params);
                let _y = pc.i16_le()?;
                let _x = pc.i16_le()?;
                let _len = pc.u16_le()?;
                let opts = pc.u16_le()?;
                if opts & (ETO_OPAQUE | ETO_CLIPPED) == 0 {
                    return None;
                }
                let left = i32::from(pc.i16_le()?);
                let top = i32::from(pc.i16_le()?);
                let right = i32::from(pc.i16_le()?);
                let bottom = i32::from(pc.i16_le()?);
                let area = f64::from((right - left).abs()) * f64::from((bottom - top).abs());
                omitted_ink += area / window_area(&dc)?;
            }
            0x0940 => {
                // META_DIBBITBLT -- likewise omitted and charged, never
                // drawn (this module has no DIB blitter). MS-WMF
                // 2.3.1.2: RasterOperation (u32), YSrc, XSrc, then
                // Height, Width, YDest, XDest.
                //
                // Only SRCCOPY is recognized, and that is load-bearing
                // rather than merely conservative: the record carries an
                // extra `Reserved` WORD *only when the raster operation
                // has no source operand*. Pinning the op to one that
                // does keeps the destination rectangle at a known
                // offset, so the budget below can never be computed from
                // misaligned bytes.
                let mut pc = WmfCursor::new(params);
                let rop = pc.u32_le()?;
                if rop != ROP_SRCCOPY {
                    return None;
                }
                let _y_src = pc.i16_le()?;
                let _x_src = pc.i16_le()?;
                let height = i32::from(pc.i16_le()?);
                let width = i32::from(pc.i16_le()?);
                let _y_dest = pc.i16_le()?;
                let _x_dest = pc.i16_le()?;
                let area = f64::from(width.abs()) * f64::from(height.abs());
                omitted_ink += area / window_area(&dc)?;
            }
            0x012D => {
                // META_SELECTOBJECT
                let idx = usize::from(WmfCursor::new(params).u16_le()?);
                match objects.get(idx) {
                    Some(Some(GdiObject::Pen(p))) => dc.pen = *p,
                    Some(Some(GdiObject::Brush(b))) => dc.brush = *b,
                    // Selecting a font is a real, successful GDI
                    // operation that changes only text state -- a no-op
                    // here, NOT a bail. Reaching this arm still proves
                    // the slot exists, so a stale/out-of-range index is
                    // still caught by the `_` arm below.
                    Some(Some(GdiObject::Font)) => {}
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

    // The bounded "omitted ink" gate, checked exactly once, here, after
    // the whole record stream is known -- never per-record, because
    // whether skipping the label was acceptable depends on whether a
    // background ever got painted, and the background may (and in the
    // real fixture does) arrive before the text.
    //
    // Both arms must hold, and each blocks a different failure mode:
    // without the coverage arm a text-only or bitmap-only metafile would
    // decode to an empty canvas; without the budget arm a metafile that
    // is really just a wrapped full-window bitmap would decode to a bare
    // colored rectangle. Either is the "confidently wrong" output this
    // module exists to refuse, so both decline instead.
    if omitted_ink > 0.0
        && (largest_opaque_fill < MIN_PAINTED_COVERAGE || omitted_ink > MAX_OMITTED_INK)
    {
        return None;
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
            "even though a real rectangle was already painted, this EXTTEXTOUT must still \
             discard the whole decode -- never a partial canvas. Two independent reasons now \
             hold it, and the test is deliberately kept for both: its `fwOpts` is 0, so it \
             declares no Rectangle and the omitted-ink gate cannot bound it; and the \
             rectangle painted above covers only 64% of the window, under MIN_PAINTED_COVERAGE, \
             so even a *bounded* label here would decline for want of a background"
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

    // ---------------------------------------------------------------
    // `META_PATBLT` and the bounded omitted-ink gate.
    //
    // Shapes below mirror the real ActiveX control previews in
    // `Test_Examples/pptx/lo_sd_control_background_color.pptx`, whose 26
    // metafiles are byte-for-byte the same record sequence (only the
    // brush color and the window extent differ).
    // ---------------------------------------------------------------

    /// Wraps records in a self-consistent `METAHEADER`, so each test below
    /// states only the record stream it is actually about.
    fn wrap(recs: &[Vec<u8>], n_objects: u16) -> Vec<u8> {
        let mut body = Vec::new();
        for r in recs {
            body.extend_from_slice(r);
        }
        let max_record = recs.iter().map(|r| r.len() / 2).max().unwrap_or(3) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(&1u16.to_le_bytes()); // mtType
        out.extend_from_slice(&9u16.to_le_bytes()); // mtHeaderSize
        out.extend_from_slice(&0x0300u16.to_le_bytes()); // mtVersion
        out.extend_from_slice(&(((18 + body.len()) / 2) as u32).to_le_bytes());
        out.extend_from_slice(&n_objects.to_le_bytes());
        out.extend_from_slice(&max_record.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    /// `META_PATBLT` params: RasterOperation(u32), Height, Width, YLeft,
    /// XLeft -- MS-WMF 2.3.3.3's own field order.
    fn pack_patblt(rop: u32, height: i16, width: i16, y: i16, x: i16) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&rop.to_le_bytes());
        for n in [height, width, y, x] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v
    }

    /// A `META_CREATEFONTINDIRECT` body: an 18-byte `LOGFONT` prefix plus
    /// a NUL-terminated face name. None of it is read by the decoder --
    /// only the object-table slot it claims matters.
    fn pack_font(face: &str) -> Vec<u8> {
        let mut v = vec![0u8; 18];
        v.extend_from_slice(face.as_bytes());
        v.push(0);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    /// `META_EXTTEXTOUT`: Y, X, StringLength, fwOpts, [Rectangle], String.
    fn pack_exttextout(y: i16, x: i16, s: &str, opts: u16, rect: Option<[i16; 4]>) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&y.to_le_bytes());
        v.extend_from_slice(&x.to_le_bytes());
        v.extend_from_slice(&(s.len() as u16).to_le_bytes());
        v.extend_from_slice(&opts.to_le_bytes());
        if let Some(r) = rect {
            for n in r {
                v.extend_from_slice(&n.to_le_bytes());
            }
        }
        v.extend_from_slice(s.as_bytes());
        if v.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    /// `META_DIBBITBLT`: RasterOperation(u32), YSrc, XSrc, Height, Width,
    /// YDest, XDest, then the DIB payload (never read -- the decoder
    /// charges this record to the omitted-ink budget instead of drawing
    /// it, so the bytes only need to exist).
    fn pack_dibbitblt(rop: u32, h: i16, w: i16, y_dest: i16, x_dest: i16) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&rop.to_le_bytes());
        for n in [0i16, 0i16, h, w, y_dest, x_dest] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(&[0u8; 40]); // a nominal BITMAPINFOHEADER
        v
    }

    /// The real control-preview shape: window 203x54, one solid brush,
    /// one font, a full-window `PATBLT`, a clipped `EXTTEXTOUT` label and
    /// a small `DIBBITBLT` glyph.
    fn build_control_preview_wmf(rgb: [u8; 3]) -> Vec<u8> {
        let recs = vec![
            record(0x0103, &(8u16).to_le_bytes()),      // SETMAPMODE MM_ANISOTROPIC
            record(0x020B, &pack_i16_pair(0, 0)),       // SETWINDOWORG (Y,X)
            record(0x020C, &pack_i16_pair(54, 203)),    // SETWINDOWEXT (Y,X)
            record(0x001E, &[]),                        // SAVEDC
            record(0x02FC, &pack_brush(0, rgb, 0)),     // CREATEBRUSHINDIRECT -> slot 0
            record(0x012D, &(0u16).to_le_bytes()),      // SELECTOBJECT brush
            record(0x061D, &pack_patblt(ROP_PATCOPY, 54, 203, 0, 0)),
            record(0x0201, &0x00C8_C8C8u32.to_le_bytes()), // SETBKCOLOR
            record(0x012E, &(0u16).to_le_bytes()),      // SETTEXTALIGN
            record(0x0102, &(1u16).to_le_bytes()),      // SETBKMODE TRANSPARENT
            record(0x02FB, &pack_font("Arial")),        // CREATEFONTINDIRECT -> slot 1
            record(0x012D, &(1u16).to_le_bytes()),      // SELECTOBJECT font
            record(0x0209, &0x00F0_F0F0u32.to_le_bytes()), // SETTEXTCOLOR
            record(
                0x0A32,
                &pack_exttextout(16, 18, "CheckBox1", ETO_CLIPPED, Some([18, 16, 200, 38])),
            ),
            record(0x0940, &pack_dibbitblt(ROP_SRCCOPY, 13, 13, 20, 1)),
            record(0x0127, &(-1i16).to_le_bytes()),     // RESTOREDC
            record(0x0000, &[]),                        // META_EOF
        ];
        wrap(&recs, 2)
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

    #[test]
    fn a_control_preview_decodes_and_paints_its_own_background_color() {
        // The whole point of the extension: this shape used to return
        // `None`, which made `lo_sd_control_background_color` render
        // completely blank at 0% coverage.
        let img = decode_wmf(&build_control_preview_wmf([200, 200, 200]))
            .expect("a control-preview WMF must now decode");
        let mid = px(&img, img.width / 2, img.height / 2);
        assert_eq!(mid, [200, 200, 200, 255], "center must be the brush color");
        // The PATBLT covers the whole window, so the corners are painted
        // too -- this is a full-window fill, not an inset rectangle.
        assert_eq!(px(&img, 0, 0)[3], 255, "top-left must be painted");
        assert_eq!(
            px(&img, img.width - 1, img.height - 1)[3],
            255,
            "bottom-right must be painted"
        );
    }

    #[test]
    fn patblt_draws_no_pen_outline() {
        // A PATBLT is a bit-block fill. If it were routed through
        // `paint_box` it would inherit the DC's default BLACK_PEN and
        // draw a hairline border the real record does not have.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [255, 255, 255], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 1)).expect("must decode");
        // Every edge pixel must be the white brush, not a black stroke.
        for (x, y) in [(0, 0), (img.width / 2, 0), (0, img.height / 2)] {
            let p = px(&img, x, y);
            assert_eq!(
                [p[0], p[1], p[2]],
                [255, 255, 255],
                "edge pixel ({x},{y}) must be brush white, not a pen outline: {p:?}"
            );
        }
    }

    #[test]
    fn patblt_declines_every_raster_op_but_patcopy() {
        // Bounded by the corpus, on purpose: no other ternary raster op
        // occurs anywhere in `Test_Examples`, and a misread op paints a
        // confidently wrong COLOR rather than failing visibly. Pinned so
        // a future reader cannot mistake "unimplemented" for
        // "unreachable". Values are GDI's own documented ROP3 codes.
        for (name, rop) in [
            ("BLACKNESS", 0x0000_0042u32),
            ("WHITENESS", 0x00FF_0062),
            ("PATINVERT", 0x005A_0049),
            ("DSTINVERT", 0x0055_0009),
            ("PATPAINT", 0x00FB_0A09),
        ] {
            let recs = vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
                record(0x02FC, &pack_brush(0, [10, 20, 30], 0)),
                record(0x012D, &(0u16).to_le_bytes()),
                record(0x061D, &pack_patblt(rop, 100, 100, 0, 0)),
                record(0x0000, &[]),
            ];
            assert!(
                decode_wmf(&wrap(&recs, 1)).is_none(),
                "{name} must decline rather than be approximated as PATCOPY"
            );
        }
    }

    #[test]
    fn a_font_holds_its_object_table_slot_so_a_later_index_still_finds_the_right_brush() {
        // The subtle one. GDI's object table is shared across object
        // types and `META_SELECTOBJECT` indexes it by position. Here the
        // font takes slot 0 and the brush slot 1; if the font did not
        // claim a slot, the brush would land at 0 and `SELECTOBJECT 1`
        // would find nothing -- or worse, in the reverse order, would
        // select a stale object and fill with the wrong color.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FB, &pack_font("Arial")),      // -> slot 0
            record(0x02FC, &pack_brush(0, [12, 240, 60], 0)), // -> slot 1
            record(0x012D, &(1u16).to_le_bytes()),    // SELECTOBJECT slot 1 == the brush
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 2)).expect("must decode");
        let mid = px(&img, img.width / 2, img.height / 2);
        assert_eq!(
            [mid[0], mid[1], mid[2]],
            [12, 240, 60],
            "index 1 must resolve to the brush, proving the font held slot 0"
        );
    }

    #[test]
    fn selecting_a_font_does_not_disturb_the_current_brush() {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [240, 12, 60], 0)), // slot 0
            record(0x012D, &(0u16).to_le_bytes()),            // select the brush
            record(0x02FB, &pack_font("Arial")),              // slot 1
            record(0x012D, &(1u16).to_le_bytes()),            // select the font
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 2)).expect("must decode");
        let mid = px(&img, img.width / 2, img.height / 2);
        assert_eq!(
            [mid[0], mid[1], mid[2]],
            [240, 12, 60],
            "selecting a font must leave the brush selected"
        );
    }

    #[test]
    fn a_text_only_metafile_still_declines_because_nothing_was_painted_underneath() {
        // The omitted-ink gate's coverage arm. Without it, this file
        // would decode to a fully transparent canvas and the caller's
        // own honest placeholder would be suppressed -- the module doc
        // comment's own "META_EXTTEXTOUT-only text renders" case.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FB, &pack_font("Arial")),
            record(0x012D, &(0u16).to_le_bytes()),
            record(
                0x0A32,
                &pack_exttextout(10, 10, "hello", ETO_CLIPPED, Some([10, 10, 90, 30])),
            ),
            record(0x0000, &[]),
        ];
        assert!(
            decode_wmf(&wrap(&recs, 1)).is_none(),
            "text with no painted background must decline, not decode to an empty canvas"
        );
    }

    #[test]
    fn a_full_window_dib_blit_declines_rather_than_rendering_as_a_bare_rectangle() {
        // The omitted-ink gate's budget arm. A metafile that is really
        // just a wrapped bitmap has a background fill AND a full-window
        // blit; drawing only the fill would confidently paint a flat
        // colored box where a whole picture belongs.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [255, 255, 255], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0940, &pack_dibbitblt(ROP_SRCCOPY, 100, 100, 0, 0)),
            record(0x0000, &[]),
        ];
        assert!(
            decode_wmf(&wrap(&recs, 1)).is_none(),
            "a full-window DIB blit must decline rather than render as its background"
        );

        // ...while the real fixture's own small 13x13 glyph, well under
        // the budget, is fine -- the gate must not be a blanket refusal.
        assert!(
            decode_wmf(&build_control_preview_wmf([200, 200, 200])).is_some(),
            "a small glyph blit over a full-window fill must still decode"
        );
    }

    #[test]
    fn exttextout_without_a_rectangle_declines_because_its_extent_cannot_be_bounded() {
        // Skipping ink is only permissible when the record declares its
        // own extent. With neither ETO_OPAQUE nor ETO_CLIPPED there is
        // no rectangle, so the footprint could only be estimated from
        // font metrics this module deliberately does not track.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [255, 255, 255], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0A32, &pack_exttextout(10, 10, "hello", 0, None)),
            record(0x0000, &[]),
        ];
        assert!(
            decode_wmf(&wrap(&recs, 1)).is_none(),
            "an unbounded EXTTEXTOUT must decline rather than have its extent guessed"
        );
    }

    #[test]
    fn dibbitblt_declines_a_raster_op_whose_field_layout_would_differ() {
        // Only SRCCOPY is recognized, and that is load-bearing rather
        // than merely conservative: a raster op with no source operand
        // carries an extra `Reserved` WORD, which would shift the
        // destination rectangle this record is bounded by. Reading it at
        // the wrong offset would charge a wrong area to the budget.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [255, 255, 255], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0940, &pack_dibbitblt(0x0000_0042, 10, 10, 0, 0)), // BLACKNESS: no source
            record(0x0000, &[]),
        ];
        assert!(
            decode_wmf(&wrap(&recs, 1)).is_none(),
            "a sourceless DIBBITBLT raster op must decline, not be read at SRCCOPY's offsets"
        );
    }

    #[test]
    fn setbkmode_out_of_range_bails_so_ignored_never_becomes_misread() {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(7u16).to_le_bytes()), // neither TRANSPARENT nor OPAQUE
            record(0x0000, &[]),
        ];
        assert!(decode_wmf(&wrap(&recs, 0)).is_none());
    }

    #[test]
    fn a_palette_relative_text_or_background_colorref_still_bails() {
        // `META_SETBKCOLOR`/`META_SETTEXTCOLOR` are ignored for painting,
        // but still validated: a PALETTEINDEX COLORREF has no palette to
        // resolve against here, exactly as at CREATEBRUSHINDIRECT.
        for op in [0x0201u16, 0x0209] {
            let recs = vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
                record(op, &0x0100_0005u32.to_le_bytes()), // top byte 0x01 = PALETTEINDEX
                record(0x0000, &[]),
            ];
            assert!(
                decode_wmf(&wrap(&recs, 0)).is_none(),
                "op {op:#06X} must bail on a palette-relative COLORREF"
            );
        }
    }

    #[test]
    fn no_mutation_of_a_control_preview_can_panic_the_decoder() {
        // This is a decoder for untrusted embedded bytes: malformed input
        // must degrade to "paint nothing", never to a panic. The new
        // record arms all read through `WmfCursor`'s bounds-checked
        // `Option` reads and the shared `record_end` bookkeeping, but
        // that is an argument, not evidence -- so exercise it.
        //
        // Deterministic (fixed LCG, no `rand` dependency) so a failure is
        // reproducible rather than a flake.
        let base = build_control_preview_wmf([200, 200, 200]);
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..4000 {
            let mut m = base.clone();
            // Corrupt a few bytes: record sizes, opcodes, counts and
            // coordinates all live in here, so this reaches the length
            // and enum validation on every new arm.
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
            // Must return, either way -- the assertion is simply that
            // this call does not unwind.
            let _ = decode_wmf(&m);
        }
    }

    #[test]
    fn every_control_preview_in_the_real_fixture_shape_is_deterministic() {
        let wmf = build_control_preview_wmf([51, 153, 255]);
        let a = decode_wmf(&wmf).unwrap();
        let b = decode_wmf(&wmf).unwrap();
        assert_eq!(a.premultiplied_rgba, b.premultiplied_rgba);
        assert_eq!((a.width, a.height), (b.width, b.height));
    }
}
