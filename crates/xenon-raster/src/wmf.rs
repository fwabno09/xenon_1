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
//! | `META_ARC` | an open elliptical arc on the same ellipse `META_ELLIPSE` draws, stroked with the current pen, counter-clockwise from the start radial to the end radial ([`arc_path`]) -- GDI's default direction, the only one reachable since `META_SETARCDIRECTION` bails. A window extent that flips exactly one axis (which reverses what counter-clockwise means on the page) bails too |
//! | `META_POLYGON` / `META_POLYLINE` / `META_POLYPOLYGON` | closed fill+stroke / open stroke-only / multi-contour fill+stroke |
//! | `META_CREATEPENINDIRECT` | `PS_SOLID`(0), `PS_NULL`(5) or `PS_INSIDEFRAME`(6) only -- dashed/dotted styles bail. `PS_INSIDEFRAME` strokes exactly like `PS_SOLID` on a polyline, polygon or line; on a rectangle, ellipse or arc it bails when the pen is wider than one unit, because GDI would shrink the figure by half the pen width ([`pen_shrinks_bounding_figures`]) |
//! | `META_CREATEBRUSHINDIRECT` | `BS_SOLID`(0) or `BS_NULL`(1) only -- hatch/pattern/DIB-pattern brushes bail (the ticket's own "solid-color brush fills only -- no hatch/pattern brushes") |
//! | `META_SELECTOBJECT` / `META_DELETEOBJECT` | the GDI object table (pens/brushes/fonts; index reuse follows GDI's documented "smallest free slot" rule) |
//! | `META_INTERSECTCLIPRECT` | intersects the DC's rectangular clip region with the record's rectangle; every painting record is clipped to it while it is active ([`apply_clip`]) |
//! | `META_SELECTCLIPREGION` | the index-0 "no region" form only, which resets the clip to the whole surface. Any other index bails: no region object can exist, because `META_CREATEREGION` bails |
//! | `META_PATBLT` | `PATCOPY`(`0x00F00021`) only -- a brush-filled rectangle, **no pen outline** (a bit-block fill, unlike `META_RECTANGLE`). Every other raster op bails |
//! | `META_DIBBITBLT` | `SRCCOPY`(`0x00CC0020`) only, carrying an uncompressed bottom-up 24-bit `BI_RGB` `BITMAPINFOHEADER` DIB, blitted whole and 1:1 ([`read_dib`]/[`blit_dib`]). Every other raster op, header form, bit depth, compression and a partial source rectangle bail |
//! | `META_DIBSTRETCHBLT` | `SRCCOPY`, `SRCAND`(`0x008800C6`), `SRCPAINT`(`0x00EE0086`) and `SRCINVERT`(`0x00660046`) -- the last three being the AND-mask/OR-or-XOR-image pair every Windows icon blit is made of ([`ROP_SRCAND`], [`ROP_SRCINVERT`]). The DIB is any form [`read_dib_parts`] admits; the source rectangle may select part of the bitmap, in top-down image coordinates ([`crop_dib`]), but must lie wholly inside it, and the destination may stretch it ([`blit_dib_rop`]). Onto an unpainted pixel an op paints only where its result is the same for every backdrop. Every other raster op and DIB form bails |
//! | `META_EXTTEXTOUT` | `ETO_CLIPPED` or no options, with the per-character `Dx` advance array present or absent (absent: each glyph's own advance from the face, [`crate::glyph::glyph_advance_at`]), and a string of ASCII -- or, under `ANSI_CHARSET`/`DEFAULT_CHARSET`, Latin-1 bytes ([`latin1_char`]); `TA_LEFT`, or `TA_CENTER` for unrotated text with no `Dx` array ([`paint_ext_text`]). When the record states its advances they place every character, so no shaper is involved; the caller supplies the face bytes ([`WmfFaces`]) |
//! | `META_CREATEFONTINDIRECT` | the `LOGFONT`'s height/escapement/orientation/weight/italic/underline/face, resolved to real face bytes through [`WmfFaces`]. Nothing is refused here -- a font may be created and never drawn with -- so every refusal lives at [`paint_ext_text`] |
//! | `META_CREATEPALETTE` / `META_SELECTPALETTE` / `META_REALIZEPALETTE` | the logical-palette trio, **validated and otherwise ignored**: the `LOGPALETTE` must be well-formed ([`check_log_palette`]) and holds an object-table slot ([`GdiObject::Palette`]); `SELECTPALETTE` must name that slot; `REALIZEPALETTE` takes no parameters. Nothing here resolves a colour through a palette -- `PALETTERGB` states its own RGB -- so `PALETTEINDEX` and `DIB_PAL_COLORS` still decline |
//! | `META_SETTEXTJUSTIFICATION` | the `(0, 0)` reset form only -- any extra space to spread declines, because [`paint_ext_text`] does not model it |
//! | `META_ESCAPE` | parsed and unconditionally ignored -- MS-WMF's own documented behavior for an escape function a playback device does not recognize, not a guess |
//!
//! The DIB reader ([`read_dib_parts`], reached through [`read_dib`] here
//! and [`read_dib_split`] from `crate::emf`) and the ternary-op blit
//! ([`blit_dib_rop`]) are **shared with `crate::emf`**, whose
//! `EMR_STRETCHDIBITS` carries the same `BITMAPINFOHEADER` + pixel-array
//! shape with its own rectangles and raster op. The two containers keep
//! their own opcode tables, for the reason `crate::emf`'s module doc
//! comment gives; the *bitmap format* is one rule and lives here once.
//! Admitting 32-bit `BI_RGB` for EMF's sake therefore admits it here too
//! (see [`DIB_BITCOUNT_32`]), which changes nothing in the corpus: a
//! census of every DIB-bearing record in every corpus metafile found the
//! 32-bit form in one EMF and in no WMF at all.
//!
//! **Parsed, validated, and painting nothing** -- records that only ever
//! change device-context state this module's own painting records never
//! consult. Each is still *validated* (an out-of-range enum, or a
//! palette-relative `COLORREF`, still bails) so that "we ignored it"
//! never quietly becomes "we misread it":
//!
//! | Record | Why ignoring it is lossless |
//! |---|---|
//! | `META_SETBKCOLOR` | consumed only by opaque text backgrounds and hatch-brush gaps: [`paint_ext_text`] refuses the one background mode that would use it, and this module paints no hatch brushes |
//! | `META_SETBKMODE` / `META_SETTEXTALIGN` | `TRANSPARENT`(1)/`OPAQUE`(2) and the alignment word are **tracked**, not discarded -- but they change no pixel by themselves; both are checked at [`paint_ext_text`], which paints only `TRANSPARENT`, with `TA_LEFT`/`TA_CENTER` horizontally (`TA_CENTER` only in the form [`TA_CENTER`] states) and `TA_TOP`/`TA_BASELINE` vertically, and bails on anything else |
//! | `META_SETSTRETCHBLTMODE` | the mode enum is range-checked and then ignored: it selects GDI's *downsampling* rule, and this module's own nearest-neighbor sampling already **is** `COLORONCOLOR`(3), the mode every corpus file sets before its blits |
//!
//! **Explicitly out of scope, bails on sight**: `META_TEXTOUT` (the
//! non-`EXT` form -- it carries no `Rectangle`, so the text cell
//! [`paint_ext_text`] derives its baseline from would have to be guessed
//! from font metrics), every raster/DIB record other than the
//! `META_DIBBITBLT`/`META_DIBSTRETCHBLT` forms above
//! (`META_STRETCHDIB`/`META_BITBLT`/
//! `META_STRETCHBLT`/`META_SETDIBTODEV`/`META_DIBCREATEPATTERNBRUSH`),
//! every clip-region record other than the two above
//! (`META_EXCLUDECLIPRECT`/`META_OFFSETCLIPRGN`/`META_CREATEREGION`),
//! the rest of the palette family (`META_SETPALENTRIES`,
//! `META_RESIZEPALETTE`, `META_ANIMATEPALETTE`), `META_SETARCDIRECTION`,
//! pies/chords/round-rects/flood-fills/
//! set-pixel, viewport records (`META_SETVIEWPORTORG`/`EXT`,
//! `META_OFFSETWINDOWORG`/`VIEWPORTORG`, `META_SCALEWINDOWEXT`/
//! `VIEWPORTEXT`), and any WMF opcode this module does not name above at
//! all. `docs/decisions/media-intake-005-wmf-vector-decode.md`'s own
//! corpus survey found real fixtures whose record streams are dominated by
//! several of these; the `META_DIBSTRETCHBLT` + `META_EXTTEXTOUT` "OLE
//! package icon" previews it names now decode (see that record's own row
//! above), while `META_EXTTEXTOUT`-only text renders still correctly bail.
//!
//! # There is no "omitted ink" latitude, and there used to be
//!
//! An earlier revision let `META_EXTTEXTOUT` and `META_DIBBITBLT` be
//! **skipped rather than drawn** -- neither could be painted then (no
//! glyph path, no DIB blitter) and bailing on sight rendered
//! `lo_sd_control_background_color`'s 26 ActiveX control previews as
//! nothing at all, when their own `META_PATBLT` background alone was
//! already far closer to PowerPoint. That skip was fenced by a gate at
//! `META_EOF`: some single `META_PATBLT` had to have covered >= 90% of
//! the metafile window, and the skipped ink's own declared rectangles had
//! to total <= 50% of it, so that a metafile which was *really* just a
//! wrapped bitmap or a page of text still declined instead of rendering
//! as a bare colored rectangle.
//!
//! Both records now paint, so the latitude is **gone entirely** and the
//! all-or-nothing contract at the top of this comment is once again
//! literally true: a record this module cannot paint faithfully declines
//! the whole file, with no numeric budget in between. That is the
//! strictest available reading, and it is what the evidence supports --
//! censused across every `.wmf` in `Test_Examples`, the gate's latitude
//! is not load-bearing for a single file. All 34 `META_DIBBITBLT` records
//! are a form [`read_dib`] blits, and every `META_EXTTEXTOUT` that
//! occurs in a file this module otherwise decodes is one
//! [`paint_ext_text`] paints; the records that would still be skipped all
//! sat, when that was written, in files that bailed on
//! `META_DIBSTRETCHBLT` -- which this module now paints too, so those
//! files decode outright rather than by latitude. Simulated
//! record-by-record before the change -- the same 37 of
//! 70 corpus metafiles decode either way, none gained, none lost -- and
//! confirmed after it by re-rendering the whole 262-fixture
//! ground-truth corpus: exactly two slides' pixels moved
//! (`lo_sd_control_background_color`, blurred mean absolute error
//! `2.676 -> 0.611`; `lo_sd_activex_fontproperties`, `1.182 -> 0.347`)
//! and the other 260 are byte-identical.
//!
//! Keeping a budget that no corpus file needs would mean choosing its
//! two constants from nothing, which is the "estimate" this module
//! otherwise refuses to make anywhere.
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
//! No text **shaping** (no ligatures, kerning, bidi or reordering): the
//! one text record it paints either carries its own per-character
//! advances or, when it carries none, takes each glyph's own advance from
//! the face and sums them -- which is all GDI does for that record
//! either. No font *selection* either -- the caller
//! resolves a face name to bytes through [`WmfFaces`], and a family it
//! cannot resolve declines the file rather than being substituted down
//! here. No raster content beyond the single `META_DIBBITBLT` form above
//! (`META_DIBSTRETCHBLT` and siblings all bail). No clip regions other
//! than rectangles -- `ETO_CLIPPED`'s own per-record text clip and
//! `META_INTERSECTCLIPRECT`'s; every other `META_*CLIP*`/region record
//! still bails. No dash patterns, hatch/pattern
//! brushes, or non-`COPYPEN` raster ops. **EMF is not this module's
//! concern at all** -- `crate::placeholder::sniff_metafile`'s
//! [`crate::placeholder::MetafileKind::Emf`] arm is untouched, and stays on
//! the hatch placeholder; EMF is a materially larger, GDI+-layered format
//! this ticket explicitly does not attempt (see the design decision doc's
//! own "Not adopted this round" section).

use crate::backend::{ImageCrop, ImagePaint};
use tiny_skia::{
    FillRule, FilterQuality, Mask, Paint, PathBuilder, Pattern, Pixmap, Rect, SpreadMode, Stroke,
    Transform,
};

/// Longest raster side [`decode_wmf`] ever allocates, aspect-ratio
/// preserving -- the same "small and fixed, the caller stretches it onto
/// the shape's own resolved quad regardless of intrinsic size" posture
/// [`crate::placeholder::PLACEHOLDER_TILE_PX`]'s own doc comment
/// establishes, just larger: real vector content (a logo, a diagram)
/// needs enough resolution to read as real content rather than a blur once
/// stretched across a typical picture-sized shape, where a 32px hatch tile
/// does not need to (a repeating pattern hides its own low resolution;
/// real linework does not).
///
/// **Raised from 512 once a fixture needed the whole slide.** "A typical
/// picture-sized shape" is the case this number was first chosen for, and
/// it is not the only one: a `p:oleObj` frame can be the entire slide.
/// `Test_Examples/pptx/poi_45541_Footer.pptx` slide 8 (and its two
/// byte-identical twins) is exactly that -- one `p:graphicFrame` at
/// `0,0` by `9144000 x 6858000` EMU whose legacy VML preview,
/// `ppt/media/image2.wmf`, carries every pixel the slide has. At this
/// engine's own scale-1 grid that quad is `960 x 720` device px, so a
/// 512-px canvas resolved barely half of it and every edge in the
/// metafile -- table rules, label strokes, the symbol marks -- arrived
/// upsampled 1.875x and soft.
///
/// **The constant stays "small and fixed" -- it is still not read from
/// any shape.** What changed is which fixed number: the old one was
/// picked for a picture-sized shape, this one for the biggest shape
/// there is.
///
/// **960 is that quad, exactly**, and that is the whole of why this
/// number is what it is: `960 x 720` device px is the entire slide at
/// this engine's default scale, so it is the *largest* quad any shape's
/// metafile can be stretched onto at `k = 1`. At exactly that size a
/// whole-slide frame maps one canvas pixel to one device pixel and is
/// never resampled at all; anything smaller is upsampled into its own
/// quad, and anything larger is thrown away again by the downsample.
///
/// **Both neighbours were measured, not assumed.** On the three
/// whole-slide-frame twins, blur/SSIM come out `6.382`/`0.790` at 512,
/// `3.983`/`0.830` at 1024, `4.040`/`0.831` at 2048 — already *worse* on
/// the headline metric for four times the pixels — and `3.897`/`0.860`
/// here at 960. **Measured over all 3 383 ground-truth points** against
/// 1024: 10 changed, 8 improved or unchanged, aggregate blur `-0.266`,
/// largest regression `+0.011` (`lo_sd_activex_picture`, a 200x12
/// control preview that is oversampled either way). Against the original
/// 512: 10 changed, 4 improved, aggregate blur `-7.40`, largest single
/// move `poi_45541_Footer_s8` `6.382 -> 3.897`, largest regression
/// `+0.061`.
///
/// **Still a fixed guess, and still wrong above `k = 1`.** The quad this
/// is sized for grows with the render scale (`k = 1.5` makes a
/// whole-slide frame `1440 x 1080`), and this constant does not, so a
/// scaled-up render under-resolves its metafiles exactly the way 512 did
/// at `k = 1`. Sizing the canvas from the shape's own already-resolved
/// device quad is the fix that has no such ceiling; it needs that quad
/// threaded into [`decode_wmf`], and into the *placement* decode beside
/// it (see [`NoFaces`]'s own "two callers must pass the same resolver"
/// note — a target size would acquire the same hazard), which is a
/// larger change than this one and deliberately not attempted here.
///
/// A 960-square canvas is 3.5 MiB, under a quarter of what
/// [`crate::emf::MAX_CANVAS_SIDE`]'s own 2048 already allocates for the
/// sibling format.
pub const MAX_CANVAS_SIDE: u32 = 960;

/// The longest side a device-sized canvas ([`decode_wmf_at`]) may have: a picture shown larger than this is played back at this size and scaled.
const MAX_DEVICE_SIDE: u32 = 4096;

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

/// The `META_SETROP2` binary raster operations this module implements.
///
/// `META_STRETCHDIB`, the record a Photoshop-made metafile carries its photograph in.
const META_STRETCHDIB: u16 = 0x0F43;

/// The parameters of the first record with function `function`: a header walk and nothing else, `None` on anything malformed or absent.
fn first_record(bytes: &[u8], function: u16) -> Option<&[u8]> {
    let mut at = if bytes.len() >= 4 && bytes[0..4] == WMF_PLACEABLE_MAGIC_LE {
        PLACEABLE_HEADER_LEN
    } else {
        0
    };
    at += 18;
    while let Some(head) = bytes.get(at..at + 6) {
        let words = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let f = u16::from_le_bytes([head[4], head[5]]);
        let end = usize::try_from(words)
            .ok()
            .and_then(|w| w.checked_mul(2))
            .and_then(|b| at.checked_add(b))?;
        if f == function {
            return bytes.get(at + 6..end);
        }
        if words < 3 || f == META_EOF {
            return None;
        }
        at = end;
    }
    None
}

/// Whether the metafile holds at least one record with function `function`.
fn has_record(bytes: &[u8], function: u16) -> bool {
    first_record(bytes, function).is_some()
}

/// Whether the window extent (`META_SETWINDOWEXT`, `(Y, X)` as two `i16`) is negative on either axis.
fn window_is_flipped(bytes: &[u8]) -> bool {
    first_record(bytes, 0x020C).is_some_and(|p| {
        p.len() >= 4
            && (i16::from_le_bytes([p[0], p[1]]) < 0 || i16::from_le_bytes([p[2], p[3]]) < 0)
    })
}

/// `R2_COPYPEN` (GDI's own default) simply paints the source. The other
/// three are not a generality either -- they are the three halves of the
/// standard Windows *drop-shadow* idiom, and all three occur together in
/// `poi_45541_Footer`'s own "Project Feasibility Map" preview:
///
/// * `R2_NOP` draws nothing at all. It is exact by definition, not an
///   approximation: GDI evaluates the op and writes the destination back
///   unchanged, so skipping the paint entirely is the same pixel.
/// * `R2_XORPEN` is `D ^ S`, used there with a 50%-grey brush over 24
///   polygons -- the classic "XOR grey" shadow.
/// * `R2_MASKPEN` is `D & S`, used there with the 8x8 black/white
///   checkerboard pattern brush below -- the classic halftone shadow.
///
/// Every other op (`R2_NOT`, `R2_BLACK`, `R2_MERGEPEN`, ...) still bails
/// rather than being approximated, for the reason the module doc comment
/// gives for raster ops generally: a misread op paints a confidently
/// wrong *color* rather than failing visibly.
const R2_COPYPEN: u16 = 13;
const R2_XORPEN: u16 = 7;
const R2_MASKPEN: u16 = 9;
const R2_NOP: u16 = 11;
const POLYFILLMODE_ALTERNATE: u16 = 1;
const POLYFILLMODE_WINDING: u16 = 2;
const PS_SOLID: u16 = 0;
const PS_NULL: u16 = 5;
/// `PS_INSIDEFRAME`: a solid pen that, on a figure with a bounding
/// rectangle, is kept wholly inside it. See [`PenState::Solid::inside_frame`].
const PS_INSIDEFRAME: u16 = 6;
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
pub(crate) const ROP_SRCCOPY: u32 = 0x00CC_0020;

/// The other two source-bearing raster operations
/// [`META_DIBSTRETCHBLT`](decode_wmf) recognizes: `SRCAND` (`D & S`) and
/// `SRCPAINT` (`D | S`).
///
/// These are not a generality: they are one specific, ubiquitous GDI
/// idiom -- the *AND-mask / OR-image* pair every Windows icon blit is
/// made of. A 1-bit mask is `AND`ed first (zero bits punch the glyph's
/// own footprint to black), then the 24-bit color bitmap is `OR`ed over
/// the hole. Every `META_DIBSTRETCHBLT` in `lo_sd_activex_picture`'s 17
/// ActiveX previews is one half of exactly that pair or a plain
/// `SRCCOPY`; apart from the XOR form of the pair ([`ROP_SRCINVERT`]) no
/// other op is accepted, and in particular no op *without* a source
/// operand is (see [`ROP_SRCCOPY`] for why the presence of a source is
/// what keeps the destination rectangle at a known offset).
pub(crate) const ROP_SRCAND: u32 = 0x0088_00C6;
pub(crate) const ROP_SRCPAINT: u32 = 0x00EE_0086;

/// `SRCINVERT` (`D ^ S`): the colour half of the same icon idiom when the
/// producer pairs the 1-bit AND mask with an **XOR** image instead of an
/// OR one. The two end the same way -- the mask has already punched the
/// glyph's footprint to black, and over black `D ^ S` and `D | S` are both
/// just `S` -- so the pair differs only in what the colour bitmap may hold
/// *outside* the footprint (XOR needs black there, OR needs nothing).
/// `poi_bug64693`'s and `poi_bug62513`'s OLE icon previews are this pair:
/// 10 `SRCINVERT` records in the corpus, every one the second half of a
/// `SRCAND` mask.
///
/// Like [`ROP_SRCAND`]/[`ROP_SRCPAINT`] it is source-bearing, so the
/// record carries no `Reserved` word and every field sits at a known
/// offset.
pub(crate) const ROP_SRCINVERT: u32 = 0x0066_0046;

/// `COLORREF`'s `PALETTERGB` form marker -- see [`colorref_to_rgb`] for
/// why this one resolves and `PALETTEINDEX` does not.
const COLORREF_PALETTE_RGB: u32 = 0x02;

/// `META_SETBKMODE` values GDI defines: `TRANSPARENT` and `OPAQUE`.
const BKMODE_TRANSPARENT: u16 = 1;
const BKMODE_OPAQUE: u16 = 2;

/// `META_EXTTEXTOUT` `fwOpts` bits that make the optional `Rectangle`
/// field present (MS-WMF 2.3.5.2): `ETO_OPAQUE` and `ETO_CLIPPED`.
const ETO_OPAQUE: u16 = 0x0002;
const ETO_CLIPPED: u16 = 0x0004;

/// `META_SETTEXTALIGN` values [`paint_ext_text`] understands.
///
/// `TA_DEFAULT` is `TA_LEFT | TA_TOP | TA_NOUPDATECP`, all three of which
/// are zero -- GDI's own defaults.
///
/// `TA_BASELINE` (`0x18`) changes only the *vertical* reference: the
/// record's own `Y` is the text baseline itself rather than the top of
/// its cell. That makes it the **easier** of the two to place correctly,
/// not the harder one -- the baseline is stated outright instead of being
/// derived from a cell rectangle through the selected face's own
/// ascent/descent ratio -- and it is what lets a record carrying no
/// `Rectangle` at all be painted exactly (see [`paint_ext_text`]).
/// `poi_45541_Footer`'s preview sets it for all 136 of its text records.
///
/// `TA_CENTER` (`6`) puts the record's `X` at the middle of the text
/// cell, so the pen starts half the string's extent to the left of it.
/// It is accepted only for **unrotated** text whose advances come from the
/// face itself -- the form all 13 corpus records take (`poi_bug64693`,
/// `poi_bug62513`); the extent GDI centres on when the file states its own
/// `Dx` advances has no record to be measured against.
///
/// `TA_RIGHT` (2) occurs nowhere in the corpus and `TA_UPDATECP` (1) makes
/// `X` not the place the text goes at all, so both are still refused:
/// honoring the value without implementing it would place every label in
/// the wrong column.
const TA_DEFAULT: u16 = 0;
const TA_BASELINE: u16 = 0x0018;
const TA_CENTER: u16 = 0x0006;

/// The bits of a `META_SETTEXTALIGN` value that select the *vertical*
/// reference point, isolated so the horizontal and update-CP bits are
/// checked separately rather than by comparing the whole word against a
/// short list of literals.
const TA_VERTICAL_MASK: u16 = 0x0018;

/// The bits that select the *horizontal* reference point (`TA_LEFT` 0,
/// `TA_RIGHT` 2, `TA_CENTER` 6), and the update-current-position bit.
const TA_HORIZONTAL_MASK: u16 = 0x0006;
const TA_UPDATECP: u16 = 0x0001;

/// `LOGFONT.CharSet` values that say how a byte above ASCII is read.
///
/// `ANSI_CHARSET` (0) is Windows' Western European code page, Windows-1252,
/// on every host. `DEFAULT_CHARSET` (1) means "the playback system's own
/// ANSI code page": on the Western host that produced the ground truth it
/// is the same Windows-1252 (`poi_bug64693`'s GBK label, in a `DEFAULT_
/// CHARSET` font, is painted by PowerPoint as `ÐÂ½¨ÎÄ±¾ÎÄµµ` -- Latin-1
/// reading of the same bytes -- not as Chinese), and this engine adopts
/// that as its fixed reading rather than depend on a host it cannot see.
/// `SYMBOL_CHARSET` (2) is not a code page at all: its bytes index the
/// face's own glyph table.
const ANSI_CHARSET: u8 = 0;
const DEFAULT_CHARSET: u8 = 1;
const SYMBOL_CHARSET: u8 = 2;

/// `BITMAPINFOHEADER.biSize`: the only DIB header this module reads.
/// `BITMAPCOREHEADER` (12), `BITMAPV4HEADER` (108) and `BITMAPV5HEADER`
/// (124) all bail -- none occurs anywhere in `Test_Examples`, and each
/// puts the pixel data at a different offset, so misreading one would
/// blit whatever bytes happened to sit there.
const BITMAPINFOHEADER_SIZE: u32 = 40;

/// The two `BITMAPINFOHEADER.biBitCount` values this module blits.
///
/// `DIB_BITCOUNT_24` is 24-bit `BGR`, three bytes per pixel with no color
/// table -- every `META_DIBBITBLT` in the corpus, and the color half of
/// every icon blit.
///
/// `DIB_BITCOUNT_1` is a two-entry paletted bitmap, one bit per pixel,
/// most-significant bit leftmost. It exists here for exactly one reason:
/// it is the *AND-mask* half of the icon idiom described at
/// [`ROP_SRCAND`], and refusing it declined all 16 of
/// `lo_sd_activex_picture`'s icon-bearing previews outright. Its color
/// table is two `RGBQUAD`s read from the file, never assumed to be
/// black/white -- a mask whose palette is inverted relative to the usual
/// convention must still `AND` with the colors it actually declares.
///
/// `DIB_BITCOUNT_8` is a paletted bitmap, one byte per pixel, each byte an
/// index into a color table of up to 256 `RGBQUAD`s read from the file.
/// It is the form `poi_tika-2605`'s own `META_STRETCHDIB` Photoshop
/// preview carries (a 700x300 screenshot), and unlike the 4-bit form it
/// needs no sub-byte unpacking -- one byte is one index, so the only new
/// rule is the table's own size. Every index is bounds-checked against the
/// number of entries the header actually declares ([`read_dib`]), so a
/// short table bails rather than resolving to an arbitrary color.
///
/// `DIB_BITCOUNT_32` is 32-bit `BGRX`, four bytes per pixel with no color
/// table. Under `BI_RGB` the fourth byte is the format's own *reserved*
/// byte, not an alpha channel (`BI_BITFIELDS`, which is where a channel
/// mask could say otherwise, bails below) -- so it is read and discarded
/// and every pixel is opaque. That is not a convenience: the one corpus
/// bitmap of this form, `poi_at.ecodesign...elektronik`'s
/// `ppt/media/image24.emf`, has that byte at `0` in all 180,931 of its
/// pixels, so taking it as alpha would turn a 493x367 data table into a
/// fully transparent canvas.
///
/// It reaches here through `crate::emf`'s `EMR_STRETCHDIBITS` only: a
/// census of every DIB-bearing record in every corpus metafile found the
/// 32-bit form in that one EMF and in **no** WMF at all (WMF carries 24-,
/// 8- and 1-bit only), so admitting it in this shared reader leaves every
/// WMF decode in the corpus bit-identical. The rule is the format's, not
/// the container's, which is why it lives here once rather than twice.
///
/// 4-bit paletted and the 16-bit form still bail: neither occurs anywhere
/// in `Test_Examples`, and each needs its own sub-byte unpacking or
/// channel-mask handling that would otherwise be guessed at.
const DIB_BITCOUNT_32: u16 = 32;
const DIB_BITCOUNT_24: u16 = 24;
const DIB_BITCOUNT_8: u16 = 8;
const DIB_BITCOUNT_1: u16 = 1;

/// The largest color table [`read_dib`] ever reads: `2^8`, the 8-bit
/// form's own full palette.
const DIB_PALETTE_MAX: usize = 256;

/// Bounds on a `BITMAPINFOHEADER`'s own declared dimensions, checked
/// before anything is allocated for them (MEDIA-REQ-4(e)).
///
/// The declared pixel-array length is checked against the bytes that
/// actually follow as well, which already bounds the *source* read -- but
/// not the *expansion*: a 1-bit bitmap costs one byte of file per eight
/// pixels and 32 bytes of `Dib::rgba` for the same eight, so a small
/// record can still name a large allocation. These are the ceiling on
/// that, and they are nowhere near any real bitmap: the largest DIB
/// anywhere in `Test_Examples` is 700x300, and both containers clamp
/// their own canvas to [`crate::emf::MAX_CANVAS_SIDE`] (2048) regardless,
/// so a bitmap past these bounds could not contribute more detail than
/// the canvas can hold even if it were honored.
const DIB_MAX_SIDE: i32 = 16_384;
const DIB_MAX_PIXELS: u64 = 1 << 24;

/// `BITMAPINFOHEADER.biCompression`: `BI_RGB`, uncompressed. `BI_RLE8`/
/// `BI_RLE4`/`BI_BITFIELDS`/`BI_JPEG`/`BI_PNG` all bail.
const DIB_BI_RGB: u32 = 0;

/// `LOGFONT.Weight` at or above which GDI's own font mapper selects a
/// bold face (`FW_BOLD`). `FW_SEMIBOLD` (600) and below resolve to the
/// regular face, matching the mapper's own documented threshold rather
/// than a rounder-looking midpoint.
const FW_BOLD: i32 = 700;

/// `LOGFONT` byte offset of `Facename` -- `Height`, `Width`, `Escapement`
/// and `Orientation` (2 bytes each), `Weight` (2), then `Italic`,
/// `Underline`, `StrikeOut`, `CharSet`, `OutPrecision`, `ClipPrecision`,
/// `Quality` and `PitchAndFamily` (1 byte each).
const LOGFONT_FACENAME_OFFSET: usize = 18;

/// `LOGFONT.Facename`'s own maximum length in bytes, null terminator
/// included (MS-WMF 2.2.1.3). The field is variable-length -- a record
/// may declare fewer bytes -- so this is a ceiling, never an assumed
/// size.
const LOGFONT_FACENAME_MAX: usize = 32;

/// How [`decode_wmf`] turns a `META_CREATEFONTINDIRECT` record's own
/// `LOGFONT.Facename` into real font bytes to paint `META_EXTTEXTOUT`
/// with.
///
/// This crate bundles no fonts and never will (ARCH-REQ-1 keeps its only
/// edge pointing at `xenon-layout`; the four Croscore families live in
/// `xenon-core`), so face resolution -- family matching, the bundled
/// metric-compatible substitution table, the opt-in host-font path -- is
/// the *caller's* decision, handed in here rather than re-implemented.
/// That is the same split [`crate::backend::GlyphRunPaint::font_bytes`]
/// already uses for ordinary text runs: `xenon-core` picks the concrete
/// weight file, this crate only paints it.
///
/// Returning `None` for a family means "this caller has no face for
/// that", and makes the whole decode decline -- never a silent
/// substitution chosen down here, and never a label quietly dropped from
/// an otherwise-painted canvas.
pub trait WmfFaces {
    /// The face bytes to paint `family` with at the given weight/slope.
    /// `family` is the `LOGFONT`'s own `Facename`, trimmed of its null
    /// terminator and nothing else.
    ///
    /// `bold`/`italic` are the record's own `Weight >= FW_BOLD` and
    /// nonzero `Italic` byte: an implementation is expected to return a
    /// **real** bold/italic file for them where it has one, exactly as
    /// `GlyphRunPaint::font_bytes`'s own doc comment describes, because
    /// [`decode_wmf`] applies no faux-bold stroke or faux-italic shear of
    /// its own on top.
    fn face(&self, family: &str, bold: bool, italic: bool) -> Option<&'static [u8]>;

    /// The raw-byte → [`SymbolMark`] table to paint this `LOGFONT`'s own
    /// `META_EXTTEXTOUT` bytes as geometry instead of as glyphs, or
    /// `None` to paint them the ordinary way.
    ///
    /// `charset` is the `LOGFONT.CharSet` byte verbatim. GDI's
    /// `SYMBOL_CHARSET` (2) is the authoring convention's own signal that
    /// a record's bytes index the *named* face's internal glyph table
    /// rather than any code page, so a resolver that keys on it is
    /// reading the record's own declaration, not guessing from the face
    /// name alone — but the decision, like [`Self::face`]'s, is the
    /// caller's and is handed in here rather than made down in this
    /// crate.
    ///
    /// **Defaults to `None`**, which is exactly today's behavior: the
    /// byte is painted as the Latin-1 character it numerically equals, in
    /// whatever face [`Self::face`] resolved. A resolver that bundles (or
    /// finds, via its own host-font tier) the real symbol face should
    /// keep returning `None` for it — that face's own `cmap` is a better
    /// answer than any reproduction.
    fn symbol_marks(
        &self,
        family: &str,
        charset: u8,
        bold: bool,
        italic: bool,
    ) -> Option<SymbolMarks> {
        let _ = (family, charset, bold, italic);
        None
    }
}

/// One mark a symbol-encoded `META_EXTTEXTOUT` byte paints, as
/// **geometry** rather than as a glyph fetched from a font — the
/// metafile-text sibling of `crate::backend::SymbolBulletOutline`, which
/// already establishes this answer for `a:buChar` bullet marks (see
/// `xenon_core::fonts::known_symbol_font_bullet_outline`'s own doc
/// comment for why substituting the nearest bundled *codepoint* is a
/// dead end: no bundled text face contains these shapes at these sizes,
/// so the ceiling is the search space, not the search).
///
/// **Coordinate frame**, identical to a TrueType glyph's own and to
/// [`crate::backend::SymbolBulletOutline`]'s: `x` runs right from the
/// record's own pen origin, `y` runs **up** from the text baseline, and
/// both are in `1/`[`crate::backend::SYMBOL_BULLET_UNITS_PER_EM`] of an
/// em. That is the same 2048 units/em a TrueType `head.unitsPerEm`
/// conventionally uses, so a mark measured against a real symbol font's
/// own outline transfers across without rescaling, and one mark serves
/// every font size without a second set of numbers.
///
/// **Two primitives only, and deliberately so.** These are the two
/// shapes the corpus's own symbol-encoded metafile text actually draws;
/// a third shape belongs here only when a real fixture needs it, exactly
/// as [`crate::backend::SymbolBulletOutline`]'s own "add it when a real
/// mark needs it" limit says. A primitive is used rather than a polygon
/// point list precisely because one of the two is a *circle*: the point
/// list that type carries cannot express one without quantizing it, and
/// a quantized circle would be a worse reproduction at every size than
/// the exact one `tiny_skia::PathBuilder::push_oval` already draws.
///
/// **This type is a vehicle, not a mapping.** It carries one measured
/// reproduction of one specific glyph and tells no caller what glyph any
/// other symbol-font byte denotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolMark {
    /// The filled rectangle `x0..x1` by `y0..y1`.
    FilledRect {
        /// Left edge, em units right of the pen origin.
        x0: i32,
        /// Bottom edge, em units above the baseline (negative is below).
        y0: i32,
        /// Right edge, em units right of the pen origin.
        x1: i32,
        /// Top edge, em units above the baseline.
        y1: i32,
    },
    /// The filled ellipse inscribed in that same box.
    FilledEllipse {
        /// Left edge, em units right of the pen origin.
        x0: i32,
        /// Bottom edge, em units above the baseline (negative is below).
        y0: i32,
        /// Right edge, em units right of the pen origin.
        x1: i32,
        /// Top edge, em units above the baseline.
        y1: i32,
    },
}

impl SymbolMark {
    /// This mark's own em-space box, whatever primitive fills it.
    #[must_use]
    fn box_em(self) -> (i32, i32, i32, i32) {
        match self {
            Self::FilledRect { x0, y0, x1, y1 } | Self::FilledEllipse { x0, y0, x1, y1 } => {
                (x0, y0, x1, y1)
            }
        }
    }
}

/// One symbol face's raw-byte → [`SymbolMark`] table, as
/// [`WmfFaces::symbol_marks`] hands it in: `(byte, mark)` pairs, scanned
/// linearly. Deliberately a plain slice rather than a map — a real table
/// is a handful of *measured* entries (see [`SymbolMark`]), never the
/// couple of hundred a whole symbol font's glyph table would hold.
pub type SymbolMarks = &'static [(u8, SymbolMark)];

/// `marks`'s entry for `byte`, or `None` when that byte has none and must
/// be painted as an ordinary glyph.
fn symbol_mark_for(marks: SymbolMarks, byte: u8) -> Option<SymbolMark> {
    marks
        .iter()
        .find_map(|&(b, mark)| (b == byte).then_some(mark))
}

/// A [`WmfFaces`] that resolves nothing -- for callers with no font
/// machinery at all: this crate's own tests, and the narrower
/// `crate::render::render_scene_png_with_*` entry points, which have no
/// font parameter of their own to derive one from. Every
/// `META_EXTTEXTOUT` then declines the whole file, which is
/// [`decode_wmf`]'s ordinary all-or-nothing contract, not a special case.
///
/// **Two callers that both decode the same metafile must pass the same
/// resolver.** `xenon_core::render` decodes a control preview twice: once
/// to decide whether to place its shape, once (through
/// `crate::render::decode_paintable_image`) to produce its pixels.
/// Passing `NoFaces` at one of those and a real resolver at the other
/// places a control whose label only one of them can paint, then paints
/// the hatch placeholder over it.
pub struct NoFaces;

impl WmfFaces for NoFaces {
    fn face(&self, _family: &str, _bold: bool, _italic: bool) -> Option<&'static [u8]> {
        None
    }
}

/// One `META_CREATEFONTINDIRECT` record, reduced to the fields
/// [`paint_ext_text`] either uses or refuses on. Copied out of the object
/// table at `META_SELECTOBJECT` time exactly like [`PenState`]/
/// [`BrushState`], for the same reason: a later `META_DELETEOBJECT` on
/// the slot must not retroactively change an already-selected font.
///
/// Nothing here is validated at the `META_CREATEFONTINDIRECT` record
/// itself, deliberately. A metafile may create fonts it never draws with
/// (`Test_Examples` has several that create a `Webdings` or a rotated
/// face and then never reach a paintable text record), and bailing on
/// sight of one would decline files whose actual ink this module handles
/// perfectly. The refusals live at [`paint_ext_text`], where a font is
/// about to be *used*.
#[derive(Clone, Copy)]
struct FontState {
    /// Raw `LOGFONT.Height`. **Negative** is GDI's own "this is the em
    /// size, excluding internal leading" form and the only one
    /// [`paint_ext_text`] paints; positive (cell height, which needs the
    /// selected face's own internal leading to convert) and zero (mapper
    /// default) both bail there.
    height: i32,
    /// `LOGFONT.Escapement`, tenths of a degree. Nonzero rotates the
    /// text line; refused at paint time rather than painted level.
    escapement: i32,
    /// `LOGFONT.Orientation`, tenths of a degree. Same treatment.
    orientation: i32,
    /// `LOGFONT.Underline` / `LOGFONT.StrikeOut` were nonzero. Refused at
    /// paint time: GDI draws those rules from the *selected* face's own
    /// metrics, and no `Test_Examples` metafile sets either bit (the two
    /// fixtures that show an underlined control label draw the rule
    /// themselves, as an explicit `META_PATBLT`, which this module
    /// already paints).
    decorated: bool,
    /// The face bytes [`WmfFaces`] resolved for this `LOGFONT`, or `None`
    /// if the caller had none. `None` is refused at paint time.
    face: Option<&'static [u8]>,
    /// The geometry table [`WmfFaces::symbol_marks`] resolved for this
    /// `LOGFONT`'s own `Facename`/`CharSet` pair, or `None` (the default,
    /// and every caller's answer for an ordinary text face) — resolved
    /// here, at `META_CREATEFONTINDIRECT` time, because that is where the
    /// face name and charset exist; the per-byte lookup happens at paint
    /// time, where the bytes do.
    symbol_marks: Option<SymbolMarks>,
    /// `LOGFONT.CharSet`. It decides how a byte above ASCII in a string
    /// painted with this font is read ([`latin1_char`]), and whether a
    /// record with no `Dx` array can take the face's own advances at all
    /// ([`SYMBOL_CHARSET`] bytes index a glyph table the substituted face
    /// does not have).
    charset: u8,
}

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
        /// `PS_INSIDEFRAME` rather than `PS_SOLID`. The two strokes are
        /// identical for everything with no bounding rectangle (a
        /// polyline, a polygon, a line). For a rectangle, ellipse or arc
        /// GDI additionally shrinks the figure by half the pen width so
        /// the stroke stays inside the rectangle -- which this module does
        /// not model, so [`pen_shrinks_bounding_figures`] makes those
        /// records decline instead of drawing the outline half a pen
        /// width too far out.
        inside_frame: bool,
    },
}

/// The side length of a GDI pattern brush tile, in device pixels. GDI
/// fixes this at 8x8 for `META_DIBCREATEPATTERNBRUSH`, and every such
/// record in `Test_Examples` declares exactly that; any other size bails
/// rather than being tiled at a guessed period.
const PATTERN_TILE_SIDE: usize = 8;

/// One `META_DIBCREATEPATTERNBRUSH` tile, already resolved through its own
/// DIB color table to plain RGB -- row-major, `PATTERN_TILE_SIDE` square.
///
/// The tile is addressed in **device (canvas) pixels** with its origin at
/// the canvas origin, which is GDI's own rule: a pattern brush's period is
/// a property of the destination surface, not of the logical coordinate
/// system, so it does not scale with `META_SETWINDOWEXT`. That is why this
/// is a flat pixel array rather than anything mapped through
/// [`map_point`].
#[derive(Clone, Copy)]
struct PatternTile {
    px: [[u8; 3]; PATTERN_TILE_SIDE * PATTERN_TILE_SIDE],
}

impl PatternTile {
    fn color_at(&self, x: usize, y: usize) -> [u8; 3] {
        self.px[(y % PATTERN_TILE_SIDE) * PATTERN_TILE_SIDE + (x % PATTERN_TILE_SIDE)]
    }
}

/// A selected brush's resolved paint state, [`PenState`]'s fill-side
/// sibling.
#[derive(Clone, Copy)]
enum BrushState {
    /// `BS_NULL` -- selected, but fills nothing.
    Null,
    /// `BS_SOLID`. Hatch brushes still bail at
    /// `META_CREATEBRUSHINDIRECT` itself.
    Solid { rgb: [u8; 3] },
    /// A `META_DIBCREATEPATTERNBRUSH` tile. Unlike a hatch brush, nothing
    /// about this is inferred -- the file states all 64 pixels and their
    /// own color table, so tiling them is reproduction rather than
    /// approximation.
    Pattern { tile: PatternTile },
}

/// Where a fill's color comes from for one pixel: a single color for a
/// solid brush, or the tile for a pattern brush. Exists so
/// [`composite_rop2`] has one loop rather than one per brush kind.
#[derive(Clone, Copy)]
enum RopSrc {
    Solid([u8; 3]),
    Pattern(PatternTile),
}

impl RopSrc {
    fn color_at(&self, x: usize, y: usize) -> [u8; 3] {
        match self {
            RopSrc::Solid(rgb) => *rgb,
            RopSrc::Pattern(tile) => tile.color_at(x, y),
        }
    }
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
    /// A `META_CREATEFONTINDIRECT` font, reduced to [`FontState`]. It
    /// also holds the object-table slot the font really occupies --
    /// `META_SELECTOBJECT` indexes one shared table by position, so
    /// omitting the slot would renumber every later object and silently
    /// select the wrong brush.
    Font(FontState),
    /// A `META_CREATEPALETTE` logical palette. Only the object-table
    /// slot is kept, for the same reason a font keeps its own: the
    /// table is shared and positional, so a palette that took no slot
    /// would renumber every pen, brush and font created after it.
    ///
    /// The entries are checked ([`check_log_palette`]) and then dropped.
    /// Nothing this module draws consults them: a `PALETTERGB` colour
    /// states its own RGB, `PALETTEINDEX` and `DIB_PAL_COLORS` still
    /// decline because there is nothing here to resolve them against.
    Palette,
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
    /// The currently selected font, or `None` when the metafile has
    /// never selected one (GDI would fall back to `SYSTEM_FONT`, a
    /// bitmap face this module has no equivalent for, so a text record
    /// reached in that state bails).
    font: Option<FontState>,
    /// `META_SETTEXTCOLOR`'s current value -- the color
    /// [`paint_ext_text`] fills glyphs with. GDI's own default is black.
    text_color: [u8; 3],
    /// `META_SETBKMODE`'s current value. GDI's own default is `OPAQUE`,
    /// which is *not* the mode [`paint_ext_text`] can paint (see its own
    /// doc comment), so a metafile that draws text without ever setting
    /// `TRANSPARENT` bails -- the honest reading of the default, not a
    /// convenient one.
    bk_mode: u16,
    /// `META_SETTEXTALIGN`'s current value; only [`TA_DEFAULT`] paints.
    text_align: u16,
    /// The clip region `META_INTERSECTCLIPRECT` built, or `None` for
    /// GDI's default of no clip region at all (the whole surface). Part of
    /// the DC on purpose: GDI's `SaveDC`/`RestoreDC` save and restore the
    /// clip region with everything else, so `META_SAVEDC`'s plain copy
    /// already has the right semantics. See [`ClipRect`].
    clip: Option<ClipRect>,
    /// Whether the canvas is the destination itself (see [`decode_wmf_at`]): only then is GDI's whole-pixel playback ([`gdi_playback`]) the right model.
    device_canvas: bool,
}

/// A rectangular clip region, in **canvas-normalized** coordinates:
/// `(logical - window_org) / window_ext` per axis, i.e. [`map_point`]'s
/// own arithmetic with the canvas size left out, so `0.0..1.0` spans the
/// canvas on each axis once it exists.
///
/// Normalized rather than logical because GDI fixes a clip region in
/// *device* space at the moment `IntersectClipRect` is called: a later
/// `META_SETWINDOWORG`/`EXT` moves what subsequent records draw, not the
/// clip already set. Normalized rather than in canvas pixels because a
/// clip may be set before the first drawing record allocates the canvas
/// (and fixes its size); scaling by the canvas size at paint time is the
/// same multiplication [`map_point`] performs, deferred.
///
/// Always stored ordered (`left <= right`, `top <= bottom`), including
/// after a flipping (negative) window extent. An **empty** region is
/// representable (`left == right` or `top == bottom`) and is what
/// intersecting two disjoint rectangles yields: every drawing record
/// under it paints nothing, exactly as in GDI.
#[derive(Clone, Copy, PartialEq)]
struct ClipRect {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl ClipRect {
    /// The clip rectangle `IntersectClipRect(left, top, right, bottom)`
    /// adds, under the DC's current window mapping. `None` only for a DC
    /// with no window established, which the caller refuses first.
    fn from_logical(dc: &DcState, left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        if !dc.has_window || dc.window_ext.0 == 0 || dc.window_ext.1 == 0 {
            return None;
        }
        let nx = |x: i32| f64::from(x - dc.window_org.0) / f64::from(dc.window_ext.0);
        let ny = |y: i32| f64::from(y - dc.window_org.1) / f64::from(dc.window_ext.1);
        let (x0, x1, y0, y1) = (nx(left), nx(right), ny(top), ny(bottom));
        Some(Self {
            left: x0.min(x1),
            top: y0.min(y1),
            right: x0.max(x1),
            bottom: y0.max(y1),
        })
    }

    /// GDI's `IntersectClipRect`: the overlap of two regions. Disjoint
    /// rectangles give an empty one (collapsed onto its own left/top
    /// edge), never an inverted one.
    fn intersect(self, other: Self) -> Self {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        Self {
            left,
            top,
            right: self.right.min(other.right).max(left),
            bottom: self.bottom.min(other.bottom).max(top),
        }
    }

    /// Whether this region leaves the whole canvas visible, in which case
    /// clipping to it is the identity and [`apply_clip`] is skipped.
    fn covers_canvas(self) -> bool {
        self.left <= 0.0 && self.top <= 0.0 && self.right >= 1.0 && self.bottom >= 1.0
    }
}

impl Default for DcState {
    /// GDI's own documented stock defaults for a fresh device context:
    /// `BLACK_PEN` (solid, hairline, black), `WHITE_BRUSH` (solid white),
    /// `ALTERNATE` poly-fill mode, `R2_COPYPEN` raster op, black text
    /// color, `OPAQUE` background mode and `TA_LEFT | TA_TOP`.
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
                inside_frame: false,
            },
            brush: BrushState::Solid { rgb: [255, 255, 255] },
            poly_fill_mode: POLYFILLMODE_ALTERNATE,
            rop2: R2_COPYPEN,
            device_canvas: false,
            font: None,
            text_color: [0, 0, 0],
            bk_mode: BKMODE_OPAQUE,
            text_align: TA_DEFAULT,
            clip: None,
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

/// [`map_point`] for a position that is legitimately fractional in
/// logical space -- a text baseline derived from a record's own declared
/// cell rectangle. Identical arithmetic; the integer entry point stays
/// the one every vertex-based record uses, so nothing that was integral
/// silently becomes floating point.
fn map_point_f64(dc: &DcState, canvas_w: u32, canvas_h: u32, x: f64, y: f64) -> (f32, f32) {
    let px = ((x - f64::from(dc.window_org.0)) * f64::from(canvas_w)) / f64::from(dc.window_ext.0);
    let py = ((y - f64::from(dc.window_org.1)) * f64::from(canvas_h)) / f64::from(dc.window_ext.1);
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
        BrushState::Null | BrushState::Pattern { .. } => None,
        BrushState::Solid { rgb } => Some(rgb),
    }
}

/// The current brush as a [`RopSrc`], or `None` for `BS_NULL` (nothing to
/// fill with).
fn brush_src(dc: &DcState) -> Option<RopSrc> {
    match dc.brush {
        BrushState::Null => None,
        BrushState::Solid { rgb } => Some(RopSrc::Solid(rgb)),
        BrushState::Pattern { tile } => Some(RopSrc::Pattern(tile)),
    }
}

/// Whether the current DC paints through [`composite_rop2`]'s own
/// whole-pixel path rather than `tiny-skia`'s anti-aliased fill.
///
/// This is deliberately narrow. Anything GDI's default `R2_COPYPEN` with
/// a solid brush already painted keeps painting through the exact same
/// anti-aliased `fill_path` it always did, byte for byte -- only a
/// non-default raster op or a pattern brush (neither of which could be
/// decoded at all before) takes the new path. A broader switch would
/// silently re-render every metafile this module already handled.
fn needs_rop_composite(dc: &DcState) -> bool {
    dc.rop2 != R2_COPYPEN || matches!(dc.brush, BrushState::Pattern { .. })
}

/// Applies one GDI **binary** raster operation between the destination
/// pixels a path covers and the brush's own color, in place.
///
/// `tiny-skia` has no bitwise blend mode, so this is a hand-written loop
/// over the covered pixels -- the same posture, and the same reasoning, as
/// [`blit_dib_rop`]'s ternary-op loop: it keeps the result a pure function
/// of the destination bytes, the brush and the coverage mask, with no
/// blend approximation in between.
///
/// **Coverage is whole-pixel, never anti-aliased.** A GDI raster op is
/// defined on whole device pixels; there is no such thing as XOR-ing 40%
/// of a pixel. The mask is therefore filled with `anti_alias` off and read
/// as a strict in/out test, which is also what keeps the operation
/// *involutive* -- XOR-ing the same region twice must restore the original
/// pixels exactly, and a fractional blend would not.
///
/// **Only fully opaque destination pixels are touched**, for the reason
/// [`blit_dib_rop`] gives at length: this module's canvas uses alpha 0 for
/// "no record has painted here yet", a state GDI's own alpha-less playback
/// surface cannot express and therefore gives no answer for. Skipping
/// those leaves the canvas as unpainted as it already was and keeps
/// `tiny-skia`'s premultiplication invariant intact. Where alpha is 255,
/// premultiplied and straight bytes coincide, so the op runs on the file's
/// own color values with no conversion.
fn composite_rop2(
    pm: &mut Pixmap,
    path: &tiny_skia::Path,
    rule: FillRule,
    rop2: u16,
    src: RopSrc,
) -> Option<()> {
    if rop2 == R2_NOP {
        return Some(());
    }
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let mut mask = Mask::new(pm.width(), pm.height())?;
    mask.fill_path(path, rule, false, Transform::identity());
    let cov = mask.data();
    let data = pm.data_mut();
    for y in 0..h {
        for x in 0..w {
            if cov[y * w + x] < 128 {
                continue;
            }
            let d = (y * w + x) * 4;
            if data[d + 3] != 255 {
                continue;
            }
            let s = src.color_at(x, y);
            for c in 0..3 {
                data[d + c] = match rop2 {
                    R2_XORPEN => data[d + c] ^ s[c],
                    R2_MASKPEN => data[d + c] & s[c],
                    // R2_COPYPEN, reached only for a pattern brush (a
                    // solid COPYPEN fill never enters this function --
                    // see `needs_rop_composite`).
                    _ => s[c],
                };
            }
        }
    }
    Some(())
}

/// Whether the selected pen is a geometric `PS_INSIDEFRAME` pen, i.e. one
/// for which GDI draws a rectangle, ellipse or arc *smaller* than its
/// bounding rectangle. A hairline (width 0) or one-unit pen is cosmetic and
/// shrinks nothing, so only a wider one counts. [`paint_box`] and
/// [`stroke_arc`] decline when this holds; a polyline or polygon with the
/// same pen is an ordinary solid stroke and does not ask.
fn pen_shrinks_bounding_figures(dc: &DcState) -> bool {
    matches!(
        dc.pen,
        PenState::Solid {
            inside_frame: true,
            hairline: false,
            width_logical,
            ..
        } if width_logical > 1
    )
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

/// GDI's logical -> device mapping of ONE coordinate: `(v - org) * canvas / ext`, rounded to the nearest whole device pixel (halves up). `None` for a
/// flipped or empty extent: a flipped window keeps the fixed canvas and the exact path (see [`decode_wmf_at`]).
fn gdi_device(v: i32, org: i32, canvas: u32, ext: i32) -> Option<i32> {
    if ext <= 0 {
        return None;
    }
    let num = i64::from(v - org) * i64::from(canvas);
    let den = i64::from(ext);
    i32::try_from((2 * num + den).div_euclid(2 * den)).ok()
}

/// The current pen's width in WHOLE device pixels, the way GDI draws it: a hairline is one pixel, and any other width is its logical width scaled and
/// rounded, never below one. `None` for `PS_NULL`.
fn gdi_pen_px(dc: &DcState, canvas_w: u32) -> Option<i32> {
    match dc.pen {
        PenState::Null => None,
        PenState::Solid { hairline: true, .. } => Some(1),
        PenState::Solid {
            width_logical,
            hairline: false,
            ..
        } => {
            let scaled = round_ratio(
                i128::from(width_logical) * i128::from(canvas_w),
                i128::from(dc.window_ext.0),
            );
            i32::try_from(scaled.max(1)).ok()
        }
    }
}

/// Whether a record paints the way GDI does at device resolution: whole pixels from rounded device coordinates, integer pen widths, no anti-aliasing.
/// Only on a device-sized canvas and for the plain `COPYPEN` + solid-or-null-brush case; everything else keeps the exact path.
fn gdi_playback(dc: &DcState) -> bool {
    dc.device_canvas
        && dc.rop2 == R2_COPYPEN
        && !matches!(dc.brush, BrushState::Pattern { .. })
        && dc.window_ext.0 > 0
        && dc.window_ext.1 > 0
}

/// Fills the whole-pixel rectangle `[x0, x1) x [y0, y1)` with `rgb`, never anti-aliased.
fn fill_device_rect(pm: &mut Pixmap, x0: i32, y0: i32, x1: i32, y1: i32, rgb: [u8; 3]) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let Some(rect) = Rect::from_ltrb(x0 as f32, y0 as f32, x1 as f32, y1 as f32) else {
        return;
    };
    let mut paint = solid_paint(rgb);
    paint.anti_alias = false;
    let mut pb = PathBuilder::new();
    pb.push_rect(rect);
    if let Some(path) = pb.finish() {
        pm.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// A GDI straight pen stroke between two whole device pixels, axis-aligned: every pixel from one centre to the other, `width` pixels thick and centred on
/// the line (an even width puts the extra pixel on the low side: a 4 px pen on pixel `c` covers `c - 2 ..= c + 1`). `false` for a slanted segment, which the
/// caller strokes the exact way.
fn gdi_axis_segment(
    pm: &mut Pixmap,
    a: (i32, i32),
    b: (i32, i32),
    width: i32,
    rgb: [u8; 3],
) -> bool {
    let lo = width / 2;
    let hi = (width - 1) / 2;
    if a.1 == b.1 {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        fill_device_rect(pm, x0 - lo, a.1 - lo, x1 + hi + 1, a.1 + hi + 1, rgb);
        true
    } else if a.0 == b.0 {
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        fill_device_rect(pm, a.0 - lo, y0 - lo, a.0 + hi + 1, y1 + hi + 1, rgb);
        true
    } else {
        false
    }
}

/// `META_RECTANGLE` the way GDI draws it at device resolution. The four corners are mapped to whole device pixels with rounding; the brush fills
/// `[L, R) x [T, B)` and the pen is centred on the lines `L`, `T`, `R - 1` and `B - 1` (the right and bottom edges are exclusive). Measured on the 12-unit
/// red frame of `poi_45541_Header` slide 8: corners (354, 266) and (552, 570), a 4 px pen, bands 352..=355, 264..=267, 549..=552 and 567..=570.
fn paint_box_gdi(
    pm: &mut Pixmap,
    cw: u32,
    ch: u32,
    dc: &DcState,
    (left, top, right, bottom): (i32, i32, i32, i32),
) -> Option<()> {
    if dc.rop2 == R2_NOP {
        return Some(());
    }
    let dx = |v: i32| gdi_device(v, dc.window_org.0, cw, dc.window_ext.0);
    let dy = |v: i32| gdi_device(v, dc.window_org.1, ch, dc.window_ext.1);
    let (l, r) = (left.min(right), left.max(right));
    let (t, b) = (top.min(bottom), top.max(bottom));
    if let Some(rgb) = brush_rgb(dc) {
        fill_device_rect(pm, dx(l)?, dy(t)?, dx(r)?, dy(b)?, rgb);
    }
    if let (Some(rgb), Some(width)) = (pen_rgb(dc), gdi_pen_px(dc, cw)) {
        let (x0, x1) = (dx(l)?, dx(r)? - 1);
        let (y0, y1) = (dy(t)?, dy(b)? - 1);
        gdi_axis_segment(pm, (x0, y0), (x1, y0), width, rgb);
        gdi_axis_segment(pm, (x0, y1), (x1, y1), width, rgb);
        gdi_axis_segment(pm, (x0, y0), (x0, y1), width, rgb);
        gdi_axis_segment(pm, (x1, y0), (x1, y1), width, rgb);
    }
    Some(())
}

/// `META_POLYGON` / `META_POLYPOLYGON` the way GDI draws it at device resolution: every vertex mapped to a whole device pixel with rounding, the brush
/// fills the polygon by pixel centres (never anti-aliased), and the pen strokes each edge: whole-pixel segments when it is axis-aligned, the exact stroke
/// through the pixel centres when it is slanted.
fn paint_polygon_gdi(
    pm: &mut Pixmap,
    cw: u32,
    ch: u32,
    dc: &DcState,
    subpaths: &[Vec<(i32, i32)>],
) -> Option<()> {
    if dc.rop2 == R2_NOP {
        return Some(());
    }
    let mut dev: Vec<Vec<(i32, i32)>> = Vec::with_capacity(subpaths.len());
    for pts in subpaths {
        let mut one = Vec::with_capacity(pts.len());
        for &(x, y) in pts {
            one.push((
                gdi_device(x, dc.window_org.0, cw, dc.window_ext.0)?,
                gdi_device(y, dc.window_org.1, ch, dc.window_ext.1)?,
            ));
        }
        dev.push(one);
    }
    if let Some(rgb) = brush_rgb(dc) {
        let mut pb = PathBuilder::new();
        for pts in &dev {
            let Some(&(fx, fy)) = pts.first() else {
                continue;
            };
            pb.move_to(fx as f32, fy as f32);
            for &(x, y) in &pts[1..] {
                pb.line_to(x as f32, y as f32);
            }
            pb.close();
        }
        if let Some(path) = pb.finish() {
            let mut paint = solid_paint(rgb);
            paint.anti_alias = false;
            pm.fill_path(
                &path,
                &paint,
                fill_rule_for(dc.poly_fill_mode),
                Transform::identity(),
                None,
            );
        }
    }
    if let (Some(rgb), Some(width)) = (pen_rgb(dc), gdi_pen_px(dc, cw)) {
        for pts in &dev {
            for (i, &a) in pts.iter().enumerate() {
                let b = pts[(i + 1) % pts.len()];
                if !gdi_axis_segment(pm, a, b, width, rgb) {
                    let mut pb = PathBuilder::new();
                    pb.move_to(a.0 as f32 + 0.5, a.1 as f32 + 0.5);
                    pb.line_to(b.0 as f32 + 0.5, b.1 as f32 + 0.5);
                    if let Some(path) = pb.finish() {
                        let stroke = Stroke {
                            width: width as f32,
                            ..Stroke::default()
                        };
                        pm.stroke_path(
                            &path,
                            &solid_paint(rgb),
                            &stroke,
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
        }
    }
    Some(())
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
fn paint_box(pm: &mut Pixmap, cw: u32, dc: &DcState, rect: Rect, ellipse: bool) -> Option<()> {
    // `R2_NOP` writes the destination back unchanged, so it paints
    // neither the fill nor the outline. Returning here is the whole
    // operation, exactly.
    if dc.rop2 == R2_NOP {
        return Some(());
    }
    if pen_shrinks_bounding_figures(dc) {
        return None;
    }
    if needs_rop_composite(dc) {
        if let Some(src) = brush_src(dc) {
            let mut pb = PathBuilder::new();
            if ellipse {
                pb.push_oval(rect);
            } else {
                pb.push_rect(rect);
            }
            if let Some(path) = pb.finish() {
                composite_rop2(pm, &path, FillRule::Winding, dc.rop2, src)?;
            }
        }
        // Compositing a *stroke* under a binary raster op would need the
        // pen's own outline converted to a path and run through the same
        // loop. No `Test_Examples` metafile does it -- every non-COPYPEN
        // record in the corpus selects `PS_NULL` first -- so it bails
        // rather than silently painting the outline as a plain copy,
        // which would draw a solid border where GDI XOR-ed one.
        if dc.rop2 != R2_COPYPEN && pen_rgb(dc).is_some() {
            return None;
        }
    } else if let Some(rgb) = brush_rgb(dc) {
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
    Some(())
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

/// A `DeviceIndependentBitmap`'s pixels, already flipped to top-down
/// order and expanded to `tiny-skia`'s own premultiplied RGBA -- the
/// single form [`blit_dib`] paints from, so no orientation or channel
/// question survives past [`read_dib`].
pub(crate) struct Dib {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// `width * height * 4` bytes, top row first, `RGBA` with every
    /// alpha at 255. A `BI_RGB` DIB has no alpha channel at all, so
    /// "opaque" is the format's own answer, not a chosen default.
    pub(crate) rgba: Vec<u8>,
}

/// Reads the `DeviceIndependentBitmap` that follows a `META_DIBBITBLT`'s
/// or `META_DIBSTRETCHBLT`'s fixed fields (MS-WMF 2.2.2.9): header,
/// color table and pixel array back to back in one buffer.
///
/// See [`read_dib_parts`] for the variants admitted and why.
fn read_dib(bytes: &[u8]) -> Option<Dib> {
    read_dib_parts(bytes, None)
}

/// [`read_dib`]'s split-buffer form, for a container that stores the
/// `BITMAPINFOHEADER` and the pixel array at **two independent offsets**
/// instead of back to back: `crate::emf`'s `EMR_STRETCHDIBITS` states
/// `offBmiSrc`/`cbBmiSrc` and `offBitsSrc`/`cbBitsSrc` separately, and
/// nothing in the record requires the two to be adjacent.
///
/// `bmi` is the header plus its color table; `bits` is the pixel array,
/// already bounded by the caller to the bytes the record declares. The
/// pixel data is read from `bits` and the declared image must fit inside
/// it, so a header claiming more rows than the record carries fails here
/// rather than reading whatever follows the record.
///
/// This is the one DIB reader in the crate. Splitting it this way is what
/// lets `crate::emf` reuse the orientation flip, the palette bounds
/// checking and the stride arithmetic rather than restating them, which
/// is where a second implementation would drift.
pub(crate) fn read_dib_split(bmi: &[u8], bits: &[u8]) -> Option<Dib> {
    read_dib_parts(bmi, Some(bits))
}

/// The shared core of [`read_dib`] and [`read_dib_split`], for **four**
/// variants, all an uncompressed, bottom-up `BITMAPINFOHEADER`: 32- and
/// 24-bit `BI_RGB` with no color table, 8-bit with a table of up to 256
/// entries, and 1-bit with a two-entry one.
///
/// That is not a convenient subset -- it is every DIB-bearing record in
/// `Test_Examples`, censused independently of either module's opcode
/// table: all 34 `META_DIBBITBLT` records are the 24-bit form, every
/// `META_DIBSTRETCHBLT` is that, the 8-bit form or the 1-bit AND-mask
/// half of the icon idiom at [`ROP_SRCAND`], and the only 32-bit bitmap
/// anywhere in the corpus is the EMF one at [`DIB_BITCOUNT_32`]. Every
/// other header size, bit depth, compression, plane count and a top-down
/// (`Height < 0`) orientation returns `None`, which declines the whole
/// file: each of those needs a wider color table, a channel-mask set, an
/// RLE decoder or a row-order flip this reader would otherwise have to
/// guess at, and a misread DIB blits confidently wrong *pixels* rather
/// than failing visibly.
/// `dib_declines_every_variant_the_corpus_does_not_contain` pins the
/// refusals so a future reader cannot mistake "unimplemented" for
/// "unreachable".
fn read_dib_parts(bmi: &[u8], bits: Option<&[u8]>) -> Option<Dib> {
    let mut cur = WmfCursor::new(bmi);
    let header_size = cur.u32_le()?;
    let width = cur.u32_le()? as i32;
    let height = cur.u32_le()? as i32;
    let planes = cur.u16_le()?;
    let bit_count = cur.u16_le()?;
    let compression = cur.u32_le()?;
    let _size_image = cur.u32_le()?;
    let _x_ppm = cur.u32_le()?;
    let _y_ppm = cur.u32_le()?;
    let colors_used = cur.u32_le()?;
    let _colors_important = cur.u32_le()?;
    if header_size != BITMAPINFOHEADER_SIZE
        || planes != 1
        || compression != DIB_BI_RGB
        || width <= 0
        || height <= 0
        || width > DIB_MAX_SIDE
        || height > DIB_MAX_SIDE
        || u64::from(width as u32) * u64::from(height as u32) > DIB_MAX_PIXELS
    {
        return None;
    }
    // The color table's own entry count, and with it the offset of the
    // pixel data. `biClrUsed == 0` means "the full 2^biBitCount table"
    // (the DIB format's own rule); any other value must be exactly that
    // full count, because a short table would leave an index in the
    // pixel data with no color to resolve to and this module has no
    // corpus evidence for what GDI substitutes there.
    let palette_entries = match bit_count {
        DIB_BITCOUNT_32 | DIB_BITCOUNT_24 => {
            if colors_used != 0 {
                return None;
            }
            0usize
        }
        DIB_BITCOUNT_1 => {
            if colors_used != 0 && colors_used != 2 {
                return None;
            }
            2usize
        }
        DIB_BITCOUNT_8 => {
            // `biClrUsed == 0` is the DIB format's own "the full 2^bpp
            // table"; a smaller declared count is legal and really does
            // occur, so it is honored rather than refused -- but then
            // every pixel index is checked against it below, so a byte
            // pointing past the end of a short table bails instead of
            // resolving to whatever happened to sit in the array.
            match colors_used {
                0 => DIB_PALETTE_MAX,
                n if n as usize <= DIB_PALETTE_MAX => n as usize,
                _ => return None,
            }
        }
        _ => return None,
    };
    // Each `RGBQUAD` is blue, green, red, reserved -- the same channel
    // order as the 24bpp pixel data below, plus one padding byte.
    let mut palette = [[0u8; 3]; DIB_PALETTE_MAX];
    for slot in palette.iter_mut().take(palette_entries) {
        let entry = cur.take(4)?;
        *slot = [entry[2], entry[1], entry[0]];
    }
    let width = width as u32;
    let height = height as u32;
    // Each row is padded up to a 4-byte boundary -- the DIB format's own
    // rule, and the reason the row cost cannot be `width * 3`.
    let row_bytes = match bit_count {
        DIB_BITCOUNT_1 => usize::try_from(width).ok()?.checked_add(7)? / 8,
        DIB_BITCOUNT_8 => usize::try_from(width).ok()?,
        DIB_BITCOUNT_32 => usize::try_from(width).ok()?.checked_mul(4)?,
        _ => usize::try_from(width).ok()?.checked_mul(3)?,
    };
    let stride = row_bytes.checked_add(3)? & !3usize;
    // MEDIA-REQ-4(e): the declared image's own byte cost is checked
    // against the bytes that actually follow, before any allocation, so
    // a header claiming a huge bitmap its own record does not carry
    // fails here rather than after a large speculative `Vec`.
    let pixel_len = stride.checked_mul(usize::try_from(height).ok()?)?;
    let pixels = match bits {
        // A split buffer's pixel array is already bounded by the
        // caller to the bytes its own record declares; the image the
        // header describes must fit inside that, so a header claiming
        // more rows than the record carries fails here.
        Some(b) => b.get(..pixel_len)?,
        None => cur.take(pixel_len)?,
    };
    let rgba_len = usize::try_from(width)
        .ok()?
        .checked_mul(4)?
        .checked_mul(usize::try_from(height).ok()?)?;
    let mut rgba = vec![0u8; rgba_len];
    for y in 0..height as usize {
        // Bottom-up: the first row in the file is the image's own last
        // row. Verified against PowerPoint's own render of
        // `lo_sd_control_background_color` -- the control preview's
        // 13x13 checkbox blits with its dark 3-D shadow along the *top*
        // edge, which is the file's *last* row.
        let src_row = &pixels[(height as usize - 1 - y) * stride..][..row_bytes];
        let dst_row = &mut rgba[y * width as usize * 4..][..width as usize * 4];
        for x in 0..width as usize {
            let c = if bit_count == DIB_BITCOUNT_1 {
                // One bit per pixel, most-significant bit leftmost --
                // the DIB format's own packing order.
                palette[usize::from((src_row[x / 8] >> (7 - (x % 8))) & 1)]
            } else if bit_count == DIB_BITCOUNT_8 {
                // One byte per pixel, each a color-table index. Checked
                // against the table the header actually declares: an
                // index past its end is a malformed DIB, and resolving
                // it to a default color would paint a confidently wrong
                // pixel rather than declining.
                let idx = usize::from(src_row[x]);
                if idx >= palette_entries {
                    return None;
                }
                palette[idx]
            } else if bit_count == DIB_BITCOUNT_32 {
                // BI_RGB 32bpp stores blue, green, red, *reserved* --
                // the fourth byte is not alpha and is deliberately not
                // read (see `DIB_BITCOUNT_32`).
                [src_row[x * 4 + 2], src_row[x * 4 + 1], src_row[x * 4]]
            } else {
                // BI_RGB 24bpp stores blue, green, red -- in that order.
                [src_row[x * 3 + 2], src_row[x * 3 + 1], src_row[x * 3]]
            };
            dst_row[x * 4] = c[0];
            dst_row[x * 4 + 1] = c[1];
            dst_row[x * 4 + 2] = c[2];
            dst_row[x * 4 + 3] = 255;
        }
    }
    Some(Dib {
        width,
        height,
        rgba,
    })
}

/// The `width x height` sub-bitmap of `dib` whose upper-left texel is
/// `(x, y)`, in **top-down image coordinates** -- `y = 0` is the picture's
/// own top row, which is the *last* row of a bottom-up `BI_RGB` file.
/// [`Dib::rgba`] is already flipped to top-down, so this is a plain
/// row-by-row copy and no orientation question survives into it.
///
/// `None` for a rectangle that is empty, has a negative origin, or is not
/// wholly inside the bitmap: there are no pixels to read, and nothing in
/// the corpus says what GDI substitutes for the ones that would be missing.
///
/// Why the origin is the top and not the bottom (the corner a bottom-up
/// DIB's own row 0 would suggest): `poi_bug64693`'s mask is a 40x80 1-bit
/// bitmap blitted with `SrcHeight` 40 and `YSrc` 0. Its top half is a real
/// AND mask -- the silhouette matches the colour image's footprint -- and
/// its bottom half is noise, and PowerPoint's own render paints the clean
/// icon, so the half it read is the top one. MS-WMF 2.3.1.3 words the
/// field the same way ("the upper-left corner of the source rectangle").
fn crop_dib(dib: &Dib, x: i32, y: i32, width: i32, height: i32) -> Option<Dib> {
    if x < 0 || y < 0 || width <= 0 || height <= 0 {
        return None;
    }
    let (x, y, w, h) = (x as u32, y as u32, width as u32, height as u32);
    if x.checked_add(w)? > dib.width || y.checked_add(h)? > dib.height {
        return None;
    }
    let (src_w, w_us) = (dib.width as usize, w as usize);
    let mut rgba = Vec::with_capacity(w_us.checked_mul(4)?.checked_mul(h as usize)?);
    for row in y..y + h {
        let start = (row as usize * src_w + x as usize) * 4;
        rgba.extend_from_slice(dib.rgba.get(start..start + w_us * 4)?);
    }
    Some(Dib {
        width: w,
        height: h,
        rgba,
    })
}

/// Paints `dib` over the already-mapped `dest` rectangle, sampled
/// **nearest-neighbor** and with anti-aliasing off.
///
/// Both are deliberate. A `META_DIBBITBLT` is a bit-block transfer of
/// whole device pixels; the ActiveX checkbox glyph this exists for is a
/// 13x13 Windows 3-D box whose entire legibility is one-pixel-wide
/// highlight and shadow rules, and any smoothing filter turns those into
/// a grey smear. Nearest also keeps the decode a pure function of the
/// source bytes and the canvas size, with no filter-kernel arithmetic in
/// between. The caller's own image path re-samples this canvas onto the
/// shape's quad afterwards, exactly as it does for every other decoded
/// image -- that stage is where filtering belongs.
fn blit_dib(pm: &mut Pixmap, dib: &Dib, dest: Rect) -> Option<()> {
    let mut src = Pixmap::new(dib.width, dib.height)?;
    src.data_mut().copy_from_slice(&dib.rgba);
    // Source pixel (0,0)..(w,h) -> `dest`. `Pattern`'s own transform
    // maps pattern space to device space, so this is the plain scale
    // and offset the record's own destination rectangle asks for.
    let transform = Transform::from_row(
        dest.width() / dib.width as f32,
        0.0,
        0.0,
        dest.height() / dib.height as f32,
        dest.left(),
        dest.top(),
    );
    let paint = Paint {
        shader: Pattern::new(
            src.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.0,
            transform,
        ),
        anti_alias: false,
        ..Paint::default()
    };
    let mut pb = PathBuilder::new();
    pb.push_rect(dest);
    let path = pb.finish()?;
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    Some(())
}

/// The half-open device-pixel span a non-antialiased rect fill covers
/// along one axis: a pixel is in it exactly when its own centre
/// (`index + 0.5`) lies in `[lo, hi)`.
///
/// Shared by [`blit_dib_rop`] so a ternary-op blit lands on precisely the
/// pixels a `tiny-skia` `fill_path` of the same rectangle would have
/// covered with `anti_alias` off -- the two paths must agree, because
/// `META_DIBSTRETCHBLT`'s `SRCCOPY` form goes through this one and the
/// `META_PATBLT` fills it composites against go through the other.
fn device_span(lo: f32, hi: f32, limit: u32) -> (usize, usize) {
    let start = f64::from(lo - 0.5).ceil().max(0.0).min(f64::from(limit)) as usize;
    let end = f64::from(hi - 0.5).ceil().max(0.0).min(f64::from(limit)) as usize;
    (start, end.max(start))
}

/// [`blit_dib`]'s ternary-raster-op sibling: samples `dib` over `dest`
/// nearest-neighbor exactly as that function does, but combines each
/// source pixel with the destination's own bytes under `rop` instead of
/// replacing them.
///
/// **Nearest-neighbor is the measured choice, not the lazy one, and a
/// smoothing filter here has already been tried and rejected.** These
/// icons are small DIBs magnified several times (57x57 into 173x112 in
/// `lo_sd_activex_picture`), which is exactly the case where a
/// magnifying filter usually wins, and up close `Nearest` really does
/// look blockier than PowerPoint's own edges. It still measured *worse*
/// on that fixture: whole-slide differing pixels went 3.09% -> 3.74%
/// under Bicubic and -> 3.43% under Bilinear, spread across nearly every
/// control rather than concentrated in one outlier. The reason is that
/// the source here is a baked *preview* bitmap, while PowerPoint is not
/// resampling that bitmap at all -- it renders the live ActiveX control
/// from its own independently-sourced image. Smoothing a source the
/// target was never derived from just redistributes the error. Anyone
/// re-attempting this needs a fresh measurement against PowerPoint, not
/// an appeal to how it looks.
///
/// This exists because `tiny-skia` has no bitwise blend mode, and one is
/// genuinely needed: the AND-mask/OR-image icon idiom at [`ROP_SRCAND`]
/// is *only* correct as a pair, and painting either half alone paints a
/// black square where the icon should be. Writing the loop by hand also
/// keeps the result a pure function of the source bytes, the destination
/// bytes and the rectangle -- no filter kernel, no blend approximation.
///
/// **What each op may change depends on what the destination pixel is.**
/// GDI's own playback surface has no alpha at all; this module's canvas
/// uses alpha 0 to mean "no record has painted here yet" (and a vector
/// edge leaves an alpha in between), a distinction GDI cannot express and
/// therefore gives no direct answer for. So:
///
/// * **Alpha 255 is a real backdrop**, and `SRCAND`/`SRCPAINT`/`SRCINVERT`
///   run on the file's own color values exactly as GDI would. (Where alpha
///   is 255 premultiplied and straight bytes coincide, so no conversion is
///   involved.)
/// * **Anything less is a backdrop this canvas does not have**, and the op
///   is applied only where its result is the *same for every possible
///   backdrop* ([`result_on_unknown_backdrop`]): `D & 0 = 0` and
///   `D | 1 = 1` give a known color, which is painted opaque; `D & 1`,
///   `D | 0` and `D ^ 0` return `D`, so the pixel is left exactly as it
///   was; anything else -- a source with some bits set and some clear, or
///   `D ^ S` for a nonzero `S` -- is a function of a backdrop that does
///   not exist, and the pixel is left unpainted rather than guessed. That
///   also keeps `tiny-skia`'s premultiplication invariant
///   (`channel <= alpha`) intact, which a bare `D | S` on a zero-alpha
///   pixel would break.
///
/// The second rule is what lets an OLE icon preview that blits straight
/// onto bare canvas decode (`poi_bug64693`, `poi_bug62513`): a 1-bit mask
/// under `SRCAND` followed by the colour image under `SRCINVERT` is, per
/// pixel, "this is the icon" (`0 & D = 0`, then `0 ^ S = S`) or "keep
/// whatever is behind" (`1 & D = D`, then `D ^ 0 = D`) -- an answer that
/// needs no backdrop at all, and leaves the pixels outside the icon
/// transparent for the slide to show through. Until then every corpus
/// blit landed inside a `META_PATBLT`-filled button face, which is why
/// the unpainted case had never mattered.
///
/// Anything but the four ops named above returns `None`: the op is not
/// silently read as one of them.
pub(crate) fn blit_dib_rop(pm: &mut Pixmap, dib: &Dib, dest: Rect, rop: u32) -> Option<()> {
    if !matches!(rop, ROP_SRCCOPY | ROP_SRCAND | ROP_SRCPAINT | ROP_SRCINVERT) {
        return None;
    }
    if dib.width == 0 || dib.height == 0 {
        return None;
    }
    let dest_w = f64::from(dest.width());
    let dest_h = f64::from(dest.height());
    if !(dest_w > 0.0 && dest_h > 0.0) {
        return None;
    }
    let canvas_w = pm.width() as usize;
    let (x0, x1) = device_span(dest.left(), dest.right(), pm.width());
    let (y0, y1) = device_span(dest.top(), dest.bottom(), pm.height());
    let (src_w, src_h) = (dib.width as usize, dib.height as usize);
    let data = pm.data_mut();
    for py in y0..y1 {
        // Nearest-neighbor: the source texel whose own cell contains
        // this device pixel's centre, clamped so a rectangle rounded
        // outward by half a pixel cannot index past the last row.
        let v = (py as f64 + 0.5 - f64::from(dest.top())) * dib.height as f64 / dest_h;
        let sy = (v.max(0.0) as usize).min(src_h - 1);
        for px in x0..x1 {
            let u = (px as f64 + 0.5 - f64::from(dest.left())) * dib.width as f64 / dest_w;
            let sx = (u.max(0.0) as usize).min(src_w - 1);
            let s = (sy * src_w + sx) * 4;
            let d = (py * canvas_w + px) * 4;
            let src = &dib.rgba[s..s + 4];
            if rop == ROP_SRCCOPY {
                data[d] = src[0];
                data[d + 1] = src[1];
                data[d + 2] = src[2];
                data[d + 3] = 255;
            } else if data[d + 3] == 255 {
                for c in 0..3 {
                    data[d + c] = match rop {
                        ROP_SRCAND => data[d + c] & src[c],
                        ROP_SRCPAINT => data[d + c] | src[c],
                        // `ROP_SRCINVERT`: the only op left past the
                        // check at the top of this function.
                        _ => data[d + c] ^ src[c],
                    };
                }
            } else if let Some(rgb) = result_on_unknown_backdrop(rop, [src[0], src[1], src[2]]) {
                data[d] = rgb[0];
                data[d + 1] = rgb[1];
                data[d + 2] = rgb[2];
                data[d + 3] = 255;
            }
        }
    }
    Some(())
}

/// The color a `SRCAND`/`SRCPAINT`/`SRCINVERT` leaves in a destination
/// pixel **whatever its backdrop was**, or `None` when there is no such
/// color -- which covers two different cases a caller treats alike (leave
/// the pixel as it is): the op is the identity there (`D & 1`, `D | 0`,
/// `D ^ 0`), or the result is a function of the backdrop (a source with
/// both set and clear bits under `AND`/`OR`, any nonzero source under
/// `XOR`). See [`blit_dib_rop`] for why a canvas with no backdrop needs
/// this.
///
/// It is judged per **pixel**, not per channel: a pixel is one color, so a
/// source whose red bits decide the result and whose green bits do not
/// leaves a pixel that is partly known, which this canvas cannot hold.
fn result_on_unknown_backdrop(rop: u32, src: [u8; 3]) -> Option<[u8; 3]> {
    let all = |bits: u8| src.iter().all(|&c| c == bits);
    match rop {
        ROP_SRCAND if all(0x00) => Some([0x00; 3]),
        ROP_SRCPAINT if all(0xFF) => Some([0xFF; 3]),
        _ => None,
    }
}

/// Paints one `META_EXTTEXTOUT` record's string.
///
/// **What is read from the file, and what is read from the substituted
/// face.** Every horizontal position comes from the record itself: the
/// starting `X`, then each character's own `Dx` advance. That is why this
/// needs no shaper and why substituting a metric-incompatible face still
/// lands every character where GDI put it -- the file states the
/// advances, so only the glyph *shapes* differ. The em size is the
/// `LOGFONT`'s own `-Height`.
///
/// **The one exception is a record with no `Dx` array**, which MS-WMF
/// allows and 13 corpus records are (`poi_bug64693`, `poi_bug62513`). GDI
/// then advances by the font's own character widths, so this does too:
/// each glyph's own advance, in the substituted face's metrics
/// ([`crate::glyph::glyph_advance_at`]), summed with no kerning -- GDI
/// applies none here. That is the one place this function depends on the
/// substitute's *widths* and not just its shapes, so a face whose widths
/// differ from the authored one lengthens or shortens such a string
/// (a centred one symmetrically).
///
/// **A string is bytes, read under the font's `CharSet`.** ASCII is the
/// same in every code page this module could meet and is read as itself.
/// Above it, `ANSI_CHARSET` and `DEFAULT_CHARSET` read a byte `0xA0..=0xFF`
/// as the Unicode scalar of the same value ([`latin1_char`]): Windows-1252
/// and Latin-1 agree there, and PowerPoint's own render of
/// `poi_bug64693`'s GBK label in a `DEFAULT_CHARSET` font is exactly that
/// reading -- `ÐÂ½¨ÎÄ±¾ÎÄµµ`, not Chinese. Every other byte/charset pair is
/// refused for want of a code-page table.
///
/// **`TA_CENTER`** starts the pen half the string's extent left of `X`
/// (see [`TA_CENTER`] for the scope it is accepted in).
///
/// The **baseline** is the one value the record does not state directly.
/// It is derived from the record's own declared cell rectangle, split by
/// the substituted face's own ascent:descent ratio:
///
/// ```text
/// baseline = Rectangle.Top + Rectangle.Height * ascent / (ascent + descent)
/// ```
///
/// Rationale, and it was measured rather than assumed: GDI lays the text
/// cell out with `tmAscent` above the baseline and `tmDescent` below, and
/// these previews' `Rectangle` is exactly that cell (`Rectangle.Top`
/// equals the record's own `Y` under `TA_TOP` in every control-preview
/// record). **Only when it does.** A `Rectangle` whose top is not the
/// record's `Y` is a pure clip -- `poi_bug64693`'s is the whole 120x104
/// window around a label at `Y = 44` -- and splitting it would put the
/// baseline wherever the window's own height says; that case takes the
/// no-`Rectangle` rule below instead.
/// Splitting the file's own cell by *our* face's ratio therefore puts the
/// baseline where a font occupying that same cell belongs, and
/// self-corrects for a substitute whose ascent:descent differs from the
/// authored face's. Checked against PowerPoint's own COM render of
/// `lo_sd_control_background_color` by sweeping the baseline a pixel at a
/// time: the rule's own answer (33.83 logical units) is the sweep's
/// minimum, while the more obvious `Y + ascent x ppem` (33.21) is
/// measurably worse -- mean absolute error over the control 0.52 against
/// 0.87, where painting no label at all scores 1.59.
///
/// Under **`TA_BASELINE`** none of that derivation happens at all: the
/// record's own `Y` *is* the baseline, stated outright, so it is used
/// directly. That is both more accurate and strictly less assumption-laden
/// than the `TA_TOP` rule above -- and it is what makes a record carrying
/// no `Rectangle` paintable, since the cell rectangle was the only thing
/// the `TA_TOP` path needed it for.
///
/// A **`TA_TOP` record with no `Rectangle`** (or whose `Rectangle` is only
/// a clip, see above) has no declared cell to
/// split, and takes GDI's own definition of `TA_TOP` instead: `Y` is the
/// top of the cell, so the baseline is one ascent below it,
/// `Y + ascent / ppem * em` in the substituted face's own metrics. It is
/// the rule the rectangle split above is measured *against* rather than
/// a new guess, and it was measured again for this case: on
/// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1` slide 10 (six such
/// Arial labels, no `SETTEXTALIGN` at all) it scored blurred mean
/// absolute error 7.382 against PowerPoint, ahead of Arial's own
/// `usWinAscent` hard-coded (7.413) and of splitting the active clip
/// rectangle as if it were the cell (7.462). The clip-split loses
/// because those clip rectangles are the authoring tool's text boxes,
/// 12 to 16 logical units tall for one 10-unit em, not GDI's cell.
///
/// **`ETO_CLIPPED` is honored as a real clip**, not just as the extent
/// bound it also serves: a hostile record whose `Dx` values run the pen
/// far past its own declared rectangle paints nothing outside it. A record
/// with no `Rectangle` has no clip to apply and none is invented.
///
/// **Rotation** (`LOGFONT.Escapement`) advances the pen along the rotated
/// baseline and rotates each glyph about its own origin by the same angle.
/// GDI measures escapement in tenths of a degree counterclockwise from the
/// x-axis; raster space is y-down, so a counterclockwise logical rotation
/// is a negative `tiny-skia` angle. `Orientation` must equal `Escapement`
/// -- GDI ties the two together in every mode this module can encounter,
/// and a file that set them independently would be rotating each glyph
/// relative to its own line, which is not modeled here.
///
/// `None` -- which declines the whole file -- for every form this cannot
/// paint faithfully: no selected font, a face the caller could not
/// resolve, a positive or zero `LOGFONT.Height`, an escapement that
/// disagrees with its orientation, an underlined/struck-out `LOGFONT`, a
/// non-`TRANSPARENT` background mode, `TA_RIGHT`, `TA_UPDATECP` or
/// `TA_CENTER` outside the scope [`TA_CENTER`] states, a byte the
/// font's `CharSet` gives no reading for ([`latin1_char`]), a `Dx` array
/// of the wrong length, or no `Dx` array on a symbol-encoded face (its bytes
/// index a glyph table the substituted face does not have, so its widths
/// say nothing). Each is refused rather than approximated for the same
/// reason as everywhere else in this module, and each is pinned by its own
/// test.
#[allow(clippy::too_many_arguments)]
fn paint_ext_text(
    pm: &mut Pixmap,
    cw: u32,
    ch: u32,
    dc: &DcState,
    start_x: i32,
    start_y: i32,
    rect: Option<(i32, i32, i32, i32)>,
    text: &[u8],
    dx: &[i16],
) -> Option<()> {
    if dc.bk_mode != BKMODE_TRANSPARENT {
        return refuse_text("background mode is not TRANSPARENT");
    }
    // Text under a binary raster op would have to composite every glyph
    // through `composite_rop2`. No corpus metafile does it, so it bails
    // rather than painting the label as a plain copy.
    if dc.rop2 != R2_COPYPEN {
        return refuse_text("text under a non-COPYPEN raster op");
    }
    // The vertical reference point varies freely between the two forms
    // handled below. The horizontal one is `TA_LEFT` (the pen starts at
    // `start_x`) or `TA_CENTER` (it starts half the string's extent to the
    // left, and is accepted only where [`TA_CENTER`] says); `TA_RIGHT` and
    // `TA_UPDATECP` move the point `start_x` names in ways nothing in the
    // corpus pins, and are refused.
    if dc.text_align & TA_UPDATECP != 0 {
        return refuse_text("TA_UPDATECP text alignment");
    }
    if dc.text_align & !(TA_VERTICAL_MASK | TA_HORIZONTAL_MASK) != 0 {
        return refuse_text("unrecognized text alignment bits");
    }
    let horizontal = dc.text_align & TA_HORIZONTAL_MASK;
    if horizontal != TA_DEFAULT && horizontal != TA_CENTER {
        return refuse_text("horizontal text alignment other than left or center");
    }
    let centered = horizontal == TA_CENTER;
    let vertical = dc.text_align & TA_VERTICAL_MASK;
    if vertical != TA_DEFAULT && vertical != TA_BASELINE {
        return refuse_text("unrecognized vertical text alignment");
    }
    let Some(font) = dc.font else {
        return refuse_text("no font selected");
    };
    if font.escapement != font.orientation {
        return refuse_text("escapement disagrees with orientation");
    }
    if font.decorated {
        return refuse_text("underlined or struck-out LOGFONT");
    }
    if font.height >= 0 {
        return refuse_text("LOGFONT.Height is not negative (em size)");
    }
    let Some(face) = font.face else {
        return refuse_text("caller resolved no face for the LOGFONT");
    };
    // Every byte is read under the font's own `CharSet`: ASCII as itself
    // in any of them (every Windows code page agrees below 0x80), and a
    // byte above it only where [`latin1_char`] has a reading. Any other
    // byte is refused rather than guessed at under an assumed code page.
    let mut chars = Vec::with_capacity(text.len());
    for &byte in text {
        let Some(c) = latin1_char(byte, font.charset) else {
            return refuse_text("a byte the font's CharSet gives no reading for");
        };
        chars.push(c);
    }
    // No `Dx` array is the face's own advances (below); an array that IS
    // present must be one value per character.
    if !dx.is_empty() && dx.len() != chars.len() {
        return refuse_text("Dx advance array of the wrong length");
    }
    if dx.is_empty() && (font.charset == SYMBOL_CHARSET || font.symbol_marks.is_some()) {
        // A symbol-encoded face's bytes index a glyph table the
        // substituted face does not have, so the substitute's advance for
        // that byte says nothing about the glyph GDI advanced by.
        return refuse_text("no Dx array on a symbol-encoded face");
    }
    if centered && !dx.is_empty() {
        return refuse_text("TA_CENTER with an explicit Dx array");
    }
    if centered && font.escapement != 0 {
        return refuse_text("rotated TA_CENTER text");
    }
    // `ETO_CLIPPED` brought a rectangle; honor it as a real clip. A
    // record without one has nothing to clip against and none is
    // invented -- the glyphs are simply unclipped, exactly as GDI would
    // paint them.
    let clip = match rect {
        Some((left, top, right, bottom)) => {
            let clip_rect = box_rect(dc, cw, ch, left, top, right, bottom)?;
            let mut mask = Mask::new(pm.width(), pm.height())?;
            let mut clip_pb = PathBuilder::new();
            clip_pb.push_rect(clip_rect);
            mask.fill_path(
                &clip_pb.finish()?,
                FillRule::Winding,
                true,
                Transform::identity(),
            );
            Some(mask)
        }
        None => None,
    };

    // The em size in canvas pixels. `canvas_dims` is aspect-ratio
    // preserving, so the x and y logical-to-canvas factors agree to
    // within one rounding step; the y factor is the one that decides how
    // tall the glyphs come out, so it is the one used -- the same kind of
    // single-axis choice `pen_width_px` already discloses, made on the
    // axis this record actually cares about.
    let em_logical = f64::from(font.height.unsigned_abs().min(i32::MAX as u32));
    let mut ppem = (em_logical * f64::from(ch) / f64::from(dc.window_ext.1.abs())) as f32;
    // GDI draws text in a font of a whole number of pixels, and a text record's reference point sits on a whole device pixel.
    let gdi_text = gdi_playback(dc) && font.escapement == 0;
    if gdi_text {
        ppem = ppem.round().max(1.0);
    }
    if !(ppem.is_finite() && ppem > 0.0) {
        return None;
    }
    // The baseline. Under `TA_BASELINE` the record states it outright;
    // under `TA_TOP` it is derived from the declared cell rectangle by the
    // substituted face's own ascent:descent ratio (see this function's own
    // doc comment for the measurement behind that rule).
    let baseline = if vertical == TA_BASELINE {
        f64::from(start_y)
    } else {
        let (ascent, descent) = crate::glyph::vertical_metrics(face, ppem)?;
        let cell = ascent + descent;
        if !(cell.is_finite() && cell > 0.0) {
            return None;
        }
        match rect {
            // The Rectangle is the text cell only when its top IS the
            // record's own Y, as it is in every control-preview record.
            Some((_, top, _, bottom)) if top == start_y => {
                f64::from(top) + f64::from(bottom - top) * f64::from(ascent / cell)
            }
            // No cell to split -- no Rectangle, or one that is only a clip:
            // GDI's own definition of `TA_TOP`. The record's `Y` is the
            // top of the cell, so the baseline sits one ascent below it
            // (see the doc comment's measurement).
            _ => f64::from(start_y) + em_logical * f64::from(ascent / ppem),
        }
    };

    // GDI's escapement is tenths of a degree, counterclockwise from the
    // x-axis. The pen advances along that direction in logical space --
    // `+x` scaled by cos, `-y` by sin, because logical y grows downward
    // here while the angle is measured the conventional way up.
    let angle_deg = f64::from(font.escapement) / 10.0;
    let rotated = font.escapement != 0;
    let (sin_a, cos_a) = angle_deg.to_radians().sin_cos();

    // The pen starts at the record's own `X` (under `TA_LEFT`, the left
    // edge of the first character's own cell) and advances by each
    // character's own `Dx` -- never by an advance read out of the
    // substituted face, which is exactly what would misplace every
    // character after the first.
    //
    // A byte the caller's own [`WmfFaces::symbol_marks`] table names is
    // split off here and painted as geometry instead
    // ([`paint_symbol_marks`]). The split is per BYTE, not per record:
    // the table is a handful of measured glyphs, never a whole face, so a
    // record that mixes a marked byte with unmarked ones must paint each
    // the way that byte asks for. Both halves share this one pen walk, so
    // a mark lands on exactly the origin the glyph it replaces would
    // have.
    //
    // With no `Dx` array the advance is the face's own for the glyph about
    // to be painted, in logical units (`px / ppem` is the fraction of an
    // em, and the em is `em_logical` units) -- a plain per-glyph sum with
    // no kerning, which is what GDI applies to this record.
    let advances: Vec<f64> = if dx.is_empty() {
        let mut v = Vec::with_capacity(chars.len());
        for &c in &chars {
            let px = crate::glyph::glyph_advance_at(face, c, ppem)?;
            if !px.is_finite() {
                return None;
            }
            v.push(f64::from(px) / f64::from(ppem) * em_logical);
        }
        v
    } else {
        dx.iter().map(|&a| f64::from(a)).collect()
    };
    let mut glyphs = Vec::with_capacity(text.len());
    let mut marks = Vec::new();
    // `TA_CENTER` puts the record's `X` at the middle of the string's
    // extent, which is the sum of the advances the pen walks by.
    let mut pen = if centered {
        -advances.iter().sum::<f64>() / 2.0
    } else {
        0.0
    };
    for ((byte, &c), advance) in text.iter().zip(chars.iter()).zip(advances.iter()) {
        let lx = f64::from(start_x) + pen * cos_a;
        let ly = baseline - pen * sin_a;
        let (mut ox, mut oy) = map_point_f64(dc, cw, ch, lx, ly);
        if gdi_text {
            ox = ox.round();
            oy = oy.round();
        }
        match font.symbol_marks.and_then(|t| symbol_mark_for(t, *byte)) {
            Some(mark) => marks.push((mark, ox, oy)),
            None => glyphs.push((c, ox, oy)),
        }
        pen += *advance;
    }
    let angle = if rotated { angle_deg } else { 0.0 };
    let paint = solid_paint(dc.text_color);
    paint_glyph_run(pm, face, ppem, &glyphs, angle, &paint, clip.as_ref())?;
    paint_symbol_marks(pm, ppem, &marks, angle, &paint, clip.as_ref(), gdi_text)
}

/// How one string byte of a `META_EXTTEXTOUT` is read under a font's
/// `LOGFONT.CharSet`, or `None` for a pairing this module has no reading
/// for.
///
/// `0x20..=0x7E` is ASCII, the same in every Windows code page, so it is
/// read as itself whatever the charset. `0xA0..=0xFF` is read as the
/// Unicode scalar of the same value under [`ANSI_CHARSET`] and
/// [`DEFAULT_CHARSET`] -- where Windows-1252 and Latin-1 agree, which is
/// why a table is not needed -- and under no other charset: a double-byte,
/// Cyrillic, Greek, ... code page gives those bytes a different meaning,
/// and [`SYMBOL_CHARSET`] gives them none at all. `0x80..=0x9F` is where
/// Windows-1252 (printable punctuation) and Latin-1 (C1 controls) part, so
/// it stays unread, as do `0x7F` and the C0 controls.
fn latin1_char(byte: u8, charset: u8) -> Option<char> {
    match byte {
        0x20..=0x7E => Some(char::from(byte)),
        0xA0..=0xFF if charset == ANSI_CHARSET || charset == DEFAULT_CHARSET => {
            Some(char::from(byte))
        }
        _ => None,
    }
}

/// Fills a run of [`SymbolMark`]s, each at its own canvas-space baseline
/// origin -- the geometry half of [`paint_ext_text`], beside
/// [`paint_glyph_run`]'s glyph half, sharing that function's own pen
/// walk, paint and clip.
///
/// **The em box maps the same way a glyph outline does.** A mark's
/// coordinates are `1/`[`crate::backend::SYMBOL_BULLET_UNITS_PER_EM`] of
/// an em with `y` up from the baseline, exactly like the TrueType
/// outlines `crate::glyph::glyph_path_at` places, so the two scale by the
/// same `ppem` and land on the same baseline. `ppem` is the *vertical*
/// factor (see [`paint_ext_text`]'s own note on why); the canvas is
/// aspect-ratio preserving, so using it on both axes keeps a square mark
/// square, which is what the shapes this paints actually are.
///
/// **Rotation** matches [`paint_glyph_run`]'s exactly: each mark rotates
/// about its own origin by the negated escapement, so a rotated line's
/// marks stay anchored to their own baseline points.
///
/// A mark whose box collapses to zero width or height at this `ppem` is
/// skipped rather than declined: it has no ink to paint, and declining
/// the whole file over a mark that would have been invisible would drop
/// a page of real content for nothing.
fn paint_symbol_marks(
    pm: &mut Pixmap,
    ppem: f32,
    marks: &[(SymbolMark, f32, f32)],
    angle_deg: f64,
    paint: &Paint<'_>,
    clip: Option<&Mask>,
    gdi: bool,
) -> Option<()> {
    for &(mark, ox, oy) in marks {
        let (x0, y0, x1, y1) = mark.box_em();
        let scale = ppem / em_units_f32();
        let left = (x0 as f32).mul_add(scale, ox);
        let mut right = (x1 as f32).mul_add(scale, ox);
        // The mark's `y` runs up from the baseline; the canvas's runs
        // down, so the box's own top edge is its larger `y`.
        let mut top = (-(y1 as f32)).mul_add(scale, oy);
        let mut bottom = (-(y0 as f32)).mul_add(scale, oy);
        if gdi {
            // GDI's bitmap for the mark: the rows run from the baseline row up by the rounded height above it and down by the rounded depth below it.
            top = oy - ((y1 as f32) * scale).round();
            bottom = oy + (-(y0 as f32) * scale).round();
            if matches!(mark, SymbolMark::FilledEllipse { .. }) {
                right += GDI_DISC_EXTRA_PX;
            }
        }
        let Some(rect) = Rect::from_ltrb(
            left.min(right),
            top.min(bottom),
            left.max(right),
            top.max(bottom),
        ) else {
            continue;
        };
        let mut pb = PathBuilder::new();
        match mark {
            SymbolMark::FilledRect { .. } => pb.push_rect(rect),
            SymbolMark::FilledEllipse { .. } => pb.push_oval(rect),
        }
        let Some(path) = pb.finish() else {
            continue;
        };
        let transform = if angle_deg != 0.0 {
            Transform::from_rotate_at(-angle_deg as f32, ox, oy)
        } else {
            Transform::identity()
        };
        pm.fill_path(&path, paint, FillRule::Winding, transform, clip);
    }
    Some(())
}

/// How much wider than its em PowerPoint's export paints a `Webdings` disc, in pixels of linear coverage across the disc's middle row: 14.63 px at 13 ppem and
/// 17.63 px at 16 (every dark dot of `poi_45541_Header` slide 8, sd 0.00), starting at the text reference point, and exactly the em tall. ClearType's filter
/// and gamma add that coverage on the right of the disc; the rows keep the em.
const GDI_DISC_EXTRA_PX: f32 = 1.63;

/// [`crate::backend::SYMBOL_BULLET_UNITS_PER_EM`] as the `f32` divisor
/// [`paint_symbol_marks`] scales by -- named rather than cast inline so
/// the shared em frame is visible at the one place it is relied on.
fn em_units_f32() -> f32 {
    crate::backend::SYMBOL_BULLET_UNITS_PER_EM as f32
}

/// Fills a run of glyphs from `face` at `ppem`, each character at its own
/// canvas-space baseline origin -- the painting half of both metafile
/// decoders' text records ([`paint_ext_text`] here, and `crate::emf`'s
/// `EMR_EXTTEXTOUTW`). Both containers state every character's position
/// themselves (a `Dx` advance array), so this is a plain `cmap` lookup
/// and outline fill per character: no shaping, no advance read from the
/// face.
///
/// `angle_deg` is GDI's escapement direction, counterclockwise in logical
/// space. Raster space is y-down, so that is a negative `tiny-skia`
/// angle; each glyph rotates about its own origin, which keeps it
/// anchored to the baseline point its caller placed it at. `0.0` is the
/// identity.
///
/// Every outline is resolved **before** any is filled, so a `None` (font
/// bytes that do not parse) paints nothing at all rather than half a
/// label.
pub(crate) fn paint_glyph_run(
    pm: &mut Pixmap,
    face: &[u8],
    ppem: f32,
    glyphs: &[(char, f32, f32)],
    angle_deg: f64,
    paint: &Paint<'_>,
    clip: Option<&Mask>,
) -> Option<()> {
    let mut outlines = Vec::with_capacity(glyphs.len());
    for &(ch, ox, oy) in glyphs {
        let glyph = crate::glyph::glyph_id_for_char(face, ch)?;
        let outline = crate::glyph::glyph_path_at(face, glyph, ppem, ox, oy, false, 1.0)?;
        outlines.push((crate::backend::glyph_sk_path(&outline), ox, oy));
    }
    for (path, ox, oy) in outlines {
        if let Some(path) = path {
            let transform = if angle_deg != 0.0 {
                Transform::from_rotate_at(-angle_deg as f32, ox, oy)
            } else {
                Transform::identity()
            };
            pm.fill_path(&path, paint, FillRule::Winding, transform, clip);
        }
    }
    Some(())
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
fn paint_polygon(
    pm: &mut Pixmap,
    cw: u32,
    ch: u32,
    dc: &DcState,
    subpaths: &[Vec<(i32, i32)>],
) -> Option<()> {
    // See `paint_box`: `R2_NOP` paints neither fill nor outline.
    if dc.rop2 == R2_NOP {
        return Some(());
    }
    if needs_rop_composite(dc) {
        if let Some(src) = brush_src(dc) {
            let mut pb = PathBuilder::new();
            for pts in subpaths {
                add_closed_contour(&mut pb, dc, cw, ch, pts);
            }
            if let Some(path) = pb.finish() {
                composite_rop2(pm, &path, fill_rule_for(dc.poly_fill_mode), dc.rop2, src)?;
            }
        }
        // Same refusal, and the same reason, as `paint_box`'s.
        if dc.rop2 != R2_COPYPEN && pen_rgb(dc).is_some() {
            return None;
        }
    } else if let Some(rgb) = brush_rgb(dc) {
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
    Some(())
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
fn stroke_polyline(
    pm: &mut Pixmap,
    cw: u32,
    ch: u32,
    dc: &DcState,
    pts: &[(i32, i32)],
) -> Option<()> {
    // `R2_NOP` writes the destination back unchanged: nothing to stroke.
    if dc.rop2 == R2_NOP {
        return Some(());
    }
    // A stroke under a binary raster op would need the pen's own outline
    // converted to a path and composited, exactly as `paint_box` explains.
    // No corpus metafile strokes under one, so it bails rather than
    // painting the line as a plain copy.
    if dc.rop2 != R2_COPYPEN {
        return None;
    }
    let (Some(rgb), Some(width)) = (pen_rgb(dc), pen_width_px(dc, cw)) else {
        return Some(());
    };
    let Some(&(fx, fy)) = pts.first() else {
        return Some(());
    };
    if gdi_playback(dc) {
        if let Some(px_width) = gdi_pen_px(dc, cw) {
            let dev: Option<Vec<(i32, i32)>> = pts
                .iter()
                .map(|&(x, y)| {
                    Some((
                        gdi_device(x, dc.window_org.0, cw, dc.window_ext.0)?,
                        gdi_device(y, dc.window_org.1, ch, dc.window_ext.1)?,
                    ))
                })
                .collect();
            // All-or-nothing: a polyline with any slanted segment is stroked the exact way as a whole.
            if let Some(dev) =
                dev.filter(|d| d.windows(2).all(|w| w[0].0 == w[1].0 || w[0].1 == w[1].1))
            {
                for w in dev.windows(2) {
                    gdi_axis_segment(pm, w[0], w[1], px_width, rgb);
                }
                return Some(());
            }
        }
    }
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
    Some(())
}

/// `META_LINETO`: a single open segment from the DC's current position.
fn stroke_line(
    pm: &mut Pixmap,
    cw: u32,
    ch: u32,
    dc: &DcState,
    from: (i32, i32),
    to: (i32, i32),
) -> Option<()> {
    stroke_polyline(pm, cw, ch, dc, &[from, to])
}

/// `META_ARC`: an open elliptical arc, stroked with the current pen and
/// never filled.
///
/// `rect` is the arc's bounding rectangle already mapped to canvas space
/// by [`box_rect`] -- the **same** ellipse [`paint_box`] draws for a
/// `META_ELLIPSE` with that rectangle, so an arc and an ellipse authored
/// on one bounding box coincide. `start`/`end` are the record's two
/// radial points, also mapped: each names a *ray* from the ellipse's
/// center, and the arc begins and ends where those rays cross the ellipse
/// ([`arc_path`]). GDI does not require the radial points to lie on the
/// curve; the corpus file that motivated this arm happens to place them
/// there, which is also the evidence its field order was read correctly.
///
/// Refusals mirror [`stroke_polyline`]'s, for the same reason: `R2_NOP`
/// paints nothing (exactly), and any other non-`COPYPEN` raster op
/// declines rather than stroking as a plain copy. A degenerate bounding
/// rectangle (zero width or height) paints nothing -- there is no ellipse
/// to take a piece of -- and never divides by zero.
fn stroke_arc(
    pm: &mut Pixmap,
    cw: u32,
    dc: &DcState,
    rect: Rect,
    start: (f32, f32),
    end: (f32, f32),
) -> Option<()> {
    if dc.rop2 == R2_NOP {
        return Some(());
    }
    if dc.rop2 != R2_COPYPEN {
        return None;
    }
    if pen_shrinks_bounding_figures(dc) {
        return None;
    }
    let (Some(rgb), Some(width)) = (pen_rgb(dc), pen_width_px(dc, cw)) else {
        return Some(());
    };
    let Some(path) = arc_path(rect, start, end) else {
        return Some(());
    };
    let paint = solid_paint(rgb);
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    Some(())
}

/// The canvas-space path of a GDI arc: the piece of the ellipse inscribed
/// in `rect` from the ray through `start` to the ray through `end`,
/// swept **counter-clockwise as seen on the canvas**.
///
/// **Direction.** GDI's default arc direction is `AD_COUNTERCLOCKWISE`,
/// and `META_SETARCDIRECTION` is not implemented here (it falls through
/// to the decoder's refusal arm), so every arc this module can reach is
/// counter-clockwise. It is evaluated on the canvas, after the
/// logical-to-canvas mapping. The canvas is y-down, so counter-clockwise
/// on the page is a *decreasing* `atan2` angle. Evaluating it before the
/// mapping instead would give the same sweep for every orientation-
/// preserving window (both extents positive, or both negative) -- and
/// the one case where the two readings disagree, a window that flips
/// exactly one axis, is refused at the `META_ARC` arm rather than
/// decided here: no corpus file draws an arc under one, so there is no
/// ground truth to choose between them. The direction was settled against PowerPoint's own render of
/// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1` slide 10 rather than
/// assumed: its four angle marks are the 47, 54, 112 and 128 degree
/// sweeps this rule gives, matching PowerPoint mark for mark, while the
/// reversed rule draws the complementary 360-minus-theta loops through
/// the neighbouring lines and scores measurably worse on the slide
/// (blurred mean absolute error 7.739 against 7.382).
///
/// **Where the ray meets the ellipse.** A point at raster offset
/// `(dx, dy)` from the center lies on the ray whose ellipse parameter is
/// `atan2(dy / ry, dx / rx)` -- dividing by the radii first is what turns
/// a direction into the matching point on a *non-circular* ellipse. That
/// parameter is invariant under the axis-aligned logical-to-canvas map,
/// so it does not matter that it is computed after mapping.
///
/// Coincident radials (equal parameters) are GDI's documented "draw the
/// whole ellipse" case. A radial point at the exact center has no
/// direction; `atan2(0, 0)` is `0` in Rust (never NaN), which starts the
/// arc at the ellipse's rightmost point -- a defined, panic-free answer
/// to an input GDI itself leaves undefined.
///
/// `None` (paint nothing) for a zero-width or zero-height rectangle.
fn arc_path(rect: Rect, start: (f32, f32), end: (f32, f32)) -> Option<tiny_skia::Path> {
    let rx = f64::from(rect.width()) / 2.0;
    let ry = f64::from(rect.height()) / 2.0;
    if !(rx > 0.0 && ry > 0.0 && rx.is_finite() && ry.is_finite()) {
        return None;
    }
    let cx = f64::from(rect.left()) + rx;
    let cy = f64::from(rect.top()) + ry;
    let param = |p: (f32, f32)| ((f64::from(p.1) - cy) / ry).atan2((f64::from(p.0) - cx) / rx);
    let t0 = param(start);
    let t1 = param(end);
    let tau = std::f64::consts::TAU;
    // Counter-clockwise on a y-down canvas is a decreasing parameter, so
    // the sweep runs from `t0` *down* to `t1`.
    let mut sweep = (t0 - t1).rem_euclid(tau);
    if !(sweep > 0.0) {
        sweep = tau;
    }
    // At most a quarter turn per cubic keeps the standard
    // `4/3 tan(delta/4)` approximation well inside a hundredth of a pixel
    // at this canvas's size.
    let segments = (sweep / std::f64::consts::FRAC_PI_2).ceil().clamp(1.0, 4.0);
    let delta = -sweep / segments;
    let k = 4.0 / 3.0 * (delta / 4.0).tan();
    let point = |t: f64| (cx + rx * t.cos(), cy + ry * t.sin());
    let tangent = |t: f64| (-rx * t.sin(), ry * t.cos());
    let mut pb = PathBuilder::new();
    let (x0, y0) = point(t0);
    pb.move_to(x0 as f32, y0 as f32);
    let mut a = t0;
    for _ in 0..segments as usize {
        let b = a + delta;
        let (p0, d0) = (point(a), tangent(a));
        let (p3, d3) = (point(b), tangent(b));
        pb.cubic_to(
            (p0.0 + k * d0.0) as f32,
            (p0.1 + k * d0.1) as f32,
            (p3.0 - k * d3.0) as f32,
            (p3.1 - k * d3.1) as f32,
            p3.0 as f32,
            p3.1 as f32,
        );
        a = b;
    }
    pb.finish()
}

/// Whether record `rd_function` can put ink on the canvas -- the records
/// [`decode_wmf`] brackets with [`apply_clip`] while a clip region is
/// active. Every other record only changes DC or object-table state, so
/// snapshotting the canvas around it would be pure cost.
///
/// **A new painting arm must be added here**, or it would paint straight
/// through an active clip. `every_painting_record_honors_an_empty_clip`
/// pins each opcode listed.
fn record_paints(rd_function: u16) -> bool {
    matches!(
        rd_function,
        0x0213 // META_LINETO
            | 0x041B // META_RECTANGLE
            | 0x0418 // META_ELLIPSE
            | 0x0817 // META_ARC
            | 0x0324 // META_POLYGON
            | 0x0325 // META_POLYLINE
            | 0x0538 // META_POLYPOLYGON
            | 0x061D // META_PATBLT
            | 0x0A32 // META_EXTTEXTOUT
            | 0x0940 // META_DIBBITBLT
            | 0x0B41 // META_DIBSTRETCHBLT
            | 0x0F43 // META_STRETCHDIB
    )
}

/// Clips what one record just painted to `clip`: every canvas pixel is
/// put back to `before` (the canvas as it was before the record, or
/// all-transparent when the record itself allocated the canvas) wherever
/// `clip` does not cover it, and blended by coverage along its edges.
///
/// **Why after the fact rather than a mask threaded into every helper.**
/// It makes clipping one operation applied in one place, around every
/// painting record alike, instead of a parameter every paint helper would
/// have to take and remember to honor -- and it is exact, not an
/// approximation: for a source-over paint, `lerp(before, after, cov)` is
/// algebraically the same pixel `tiny-skia` produces when the same paint
/// is filled through a coverage mask (`src * a * cov + dst * (1 - a *
/// cov)`), which is how [`paint_ext_text`] already applies
/// `ETO_CLIPPED`. The edge coverage is anti-aliased for that same
/// consistency: the clip rectangle maps to fractional canvas pixels, and
/// a hard edge would round it to a whole one.
///
/// Cost is one canvas-sized copy and one canvas-sized mask per painting
/// record *while a clip is active* -- the same order of work
/// [`composite_rop2`] already does per record, and skipped entirely for a
/// clip that leaves the whole canvas visible.
///
/// The blend keeps `tiny-skia`'s premultiplied invariant: each channel is
/// the same monotonic weighted average of two valid premultiplied pixels,
/// so no color channel can end above its own alpha.
fn apply_clip(pm: &mut Pixmap, before: Option<&[u8]>, clip: ClipRect) -> Option<()> {
    let (w, h) = (pm.width(), pm.height());
    let rect = Rect::from_ltrb(
        (clip.left * f64::from(w)) as f32,
        (clip.top * f64::from(h)) as f32,
        (clip.right * f64::from(w)) as f32,
        (clip.bottom * f64::from(h)) as f32,
    );
    restore_outside_clip(pm, before, rect)
}

/// [`apply_clip`]'s pixel work, shared with `crate::emf`, whose clip
/// regions arrive in device units rather than as a [`ClipRect`]: every
/// canvas pixel `rect` (canvas pixels) does not cover is put back to
/// `before`, blended by coverage along its anti-aliased edges. `None`, or
/// an empty rectangle, covers nothing -- the whole record is undone. See
/// [`apply_clip`] for why clipping is done after the fact, and why that is
/// exact.
pub(crate) fn restore_outside_clip(pm: &mut Pixmap, before: Option<&[u8]>, rect: Option<Rect>) -> Option<()> {
    // Fast path, and exact: a rectangle whose edges all lie on whole
    // pixels covers each pixel either fully or not at all, so the blend
    // below reduces to "keep" inside and "put back" outside -- whole-row
    // and whole-span copies, no mask and no per-pixel arithmetic. (A
    // coverage of 0 gives back `old` exactly: `(old * 255 + 127) / 255`.)
    // EMF clips are device-pixel rectangles and always take this path on
    // an unclamped canvas; `restore_fast_path_matches_the_mask_path`
    // pins the equivalence.
    if let Some(r) = rect.filter(|r| r.width() > 0.0 && r.height() > 0.0) {
        let aligned = [r.left(), r.top(), r.right(), r.bottom()].iter().all(|e| e.fract() == 0.0);
        let snapshot_fits = before.is_none_or(|b| b.len() == pm.data().len());
        if aligned && snapshot_fits {
            let (w, h) = (pm.width() as usize, pm.height() as usize);
            let px = |v: f32, hi: usize| (v.max(0.0) as usize).min(hi);
            let (x0, x1) = (px(r.left(), w), px(r.right(), w));
            let (y0, y1) = (px(r.top(), h), px(r.bottom(), h));
            let stride = w * 4;
            let data = pm.data_mut();
            let mut put_back = |start: usize, end: usize| match before {
                Some(b) => data[start..end].copy_from_slice(&b[start..end]),
                None => data[start..end].fill(0),
            };
            for y in 0..h {
                let row = y * stride;
                if y < y0 || y >= y1 {
                    put_back(row, row + stride);
                } else {
                    put_back(row, row + x0 * 4);
                    put_back(row + x1 * 4, row + stride);
                }
            }
            return Some(());
        }
    }
    restore_outside_clip_masked(pm, before, rect)
}

/// [`restore_outside_clip`]'s general path: per-pixel blending by the
/// anti-aliased coverage of `rect`, for a rectangle with fractional edges.
fn restore_outside_clip_masked(pm: &mut Pixmap, before: Option<&[u8]>, rect: Option<Rect>) -> Option<()> {
    let (w, h) = (pm.width(), pm.height());
    // An empty (or unrepresentable) region covers nothing: the whole
    // record is undone.
    let mask = match rect {
        Some(r) if r.width() > 0.0 && r.height() > 0.0 => {
            let mut mask = Mask::new(w, h)?;
            let mut pb = PathBuilder::new();
            pb.push_rect(r);
            if let Some(path) = pb.finish() {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
            }
            Some(mask)
        }
        _ => None,
    };
    let coverage = mask.as_ref().map(Mask::data);
    for (i, px) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        let cov = coverage.and_then(|c| c.get(i)).copied().unwrap_or(0);
        if cov == 255 {
            continue;
        }
        let cov = u32::from(cov);
        for (c, byte) in px.iter_mut().enumerate() {
            let old = u32::from(before.and_then(|b| b.get(i * 4 + c)).copied().unwrap_or(0));
            let new = u32::from(*byte);
            *byte = ((old * (255 - cov) + new * cov + 127) / 255) as u8;
        }
    }
    Some(())
}

fn push_object(objects: &mut Vec<Option<GdiObject>>, obj: GdiObject) {
    if let Some(slot) = objects.iter_mut().find(|s| s.is_none()) {
        *slot = Some(obj);
    } else {
        objects.push(Some(obj));
    }
}

/// `LOGPALETTE`'s own `palVersion`, which MS-WMF 2.2.2.13 says MUST be
/// this value.
const LOGPALETTE_VERSION: u16 = 0x0300;

/// Validates a `META_CREATEPALETTE` record's `LOGPALETTE` -- `palVersion`,
/// `palNumEntries`, then exactly that many four-byte `PALETTEENTRY`s --
/// without keeping a single entry ([`GdiObject::Palette`] says why).
///
/// Strict on purpose, because the validation is the only thing the
/// record is asked for: a wrong version, no entries, more than
/// [`DIB_PALETTE_MAX`] entries (a palette larger than the 256-colour
/// device palette it is realized into), or a byte count that disagrees
/// with the declared entry count is a file this module has not
/// understood, so the whole decode declines.
fn check_log_palette(params: &[u8]) -> Option<()> {
    let mut pc = WmfCursor::new(params);
    let version = pc.u16_le()?;
    let entries = usize::from(pc.u16_le()?);
    if version != LOGPALETTE_VERSION || entries == 0 || entries > DIB_PALETTE_MAX {
        return None;
    }
    if params.len() != 4 + entries * 4 {
        return None;
    }
    Some(())
}

/// A `COLORREF`'s `(R, G, B)` bytes, for the two of its four forms whose
/// color this module can know exactly.
///
/// A plain `0x00BBGGRR` triple is its own answer.
///
/// `PALETTERGB` (`0x02BBGGRR`) **also carries its literal RGB**, and that
/// is the whole difference between it and the form below. It means "the
/// closest color in the realized logical palette to this RGB" -- a
/// qualifier that only bites on a palettized display. On a true-color
/// device GDI uses the stated RGB unchanged, and a true-color device is
/// precisely what both PowerPoint's own render and this module's canvas
/// are. So resolving it to its own bytes is exact here, not an
/// approximation of something unknowable. `poi_45541_Footer`'s preview
/// writes all 285 of its `META_SETTEXTCOLOR` records and 5 of its pens
/// this way, which is ordinary for a Windows application of its vintage.
///
/// `PALETTEINDEX` (`0x01000000 | index`) still returns `None`, and the
/// distinction is the point: it carries an *index* into a palette table,
/// not a color. This module keeps no palette entries (the palette
/// records are validated and dropped, [`GdiObject::Palette`]), so there
/// is nothing to resolve the index against, and
/// reading its low bytes as if they were RGB would paint a confidently
/// wrong color -- the exact failure the module doc comment's own
/// "confidently wrong, worse than the honest hatch" section describes.
/// `DIBINDEX` (`0x10`) bails for the same reason.
fn colorref_to_rgb(v: u32) -> Option<[u8; 3]> {
    if v >> 24 != 0 && v >> 24 != COLORREF_PALETTE_RGB {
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
    device: Option<(u32, u32)>,
) -> Option<&'a mut Pixmap> {
    if canvas.is_none() {
        let (mut w, mut h) = canvas_dims(window_ext)?;
        // A device-sized canvas IS the destination: the picture is played back at the pixels it will be shown in, as GDI does.
        if let Some((dw, dh)) = device {
            w = dw.clamp(1, MAX_DEVICE_SIDE);
            h = dh.clamp(1, MAX_DEVICE_SIDE);
        }
        *canvas = Some(Pixmap::new(w, h)?);
        *canvas_w = w;
        *canvas_h = h;
    }
    canvas.as_mut()
}

/// Names the record that made a decode decline, on stderr, when
/// `XENON_WMF_TRACE` is set in the environment. Silent otherwise, and it
/// changes no pixel either way.
///
/// **Why a diagnostic rather than a skip.** This module's contract is
/// all-or-nothing on purpose (see the module doc comment), so a single
/// unimplemented record silently turns a whole metafile into the caller's
/// hatch/OLE placeholder. That posture is deliberate and stays -- but its
/// cost is that the *reason* is invisible from outside, and a wrong guess
/// at which record was responsible is expensive: this function exists
/// because two separate investigations of `poi_45541_Footer`'s preview
/// each named a set of opcodes that in fact already had match arms, and
/// the real refusals (a `META_EXTTEXTOUT` carrying no `Rectangle`, a
/// `TA_BASELINE` alignment, three non-`COPYPEN` raster ops, and a pattern
/// brush) were nowhere on either list. One `XENON_WMF_TRACE=1` run now
/// answers in a second what a byte-level census got wrong twice.
///
/// It reports the *first* refusal only, because that is where the decode
/// actually stops -- there is no second one to find until the first is
/// fixed.
fn trace_decline(rd_function: u16, record_index: usize, why: &str) {
    if std::env::var_os("XENON_WMF_TRACE").is_some() {
        eprintln!("wmf: declined at record {record_index} ({rd_function:#06x}): {why}");
    }
}

/// [`paint_ext_text`]'s own refusal channel: names which of its many
/// guards declined, then returns `None` so the caller's `?` declines the
/// file exactly as before. `META_EXTTEXTOUT` has by far the most refusal
/// conditions of any record here, so "the decode stopped at an
/// EXTTEXTOUT" on its own is rarely enough to act on.
fn refuse_text(why: &str) -> Option<()> {
    if std::env::var_os("XENON_WMF_TRACE").is_some() {
        eprintln!("wmf: EXTTEXTOUT refused: {why}");
    }
    None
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
pub fn decode_wmf(bytes: &[u8], faces: &dyn WmfFaces) -> Option<ImagePaint> {
    decode_wmf_at(bytes, faces, None)
}

/// [`decode_wmf`] for a metafile that will be shown `device` pixels wide and high: the canvas IS that many pixels, so the metafile is played back at the
/// resolution it is displayed in, which is what GDI does for PowerPoint's own export -- whole-pixel coordinates, integer pen widths, no anti-aliasing
/// (see [`gdi_playback`]). `None` keeps the fixed canvas and the exact (anti-aliased) drawing, which is the only honest model when the destination
/// size is unknown and the canvas will be resampled.
#[must_use]
pub fn decode_wmf_at(
    bytes: &[u8],
    faces: &dyn WmfFaces,
    device: Option<(u32, u32)>,
) -> Option<ImagePaint> {
    // `at` is the record the decode last *entered*, so that a refusal
    // inside an implemented arm (which returns through `?` from deep in a
    // helper) is still attributable. Purely diagnostic: nothing here
    // changes what is decoded or painted.
    let mut at = None;
    // Two kinds of file keep the fixed canvas and the exact drawing. A `META_STRETCHDIB` photograph (`poi_tika-2605`'s Photoshop preview) is stretched by
    // this module's own blit, which does not resample the way PowerPoint does when it SHRINKS a picture: played back at the display size it scored
    // 1.413 -> 1.443. A flipped window (a placeable header's `-1004` extent: `poi_customGeo` slide 28, `poi_aascu` `cooper` slide 11) is not a case the
    // measured rules cover: played back at the display size they scored 1.864 -> 1.871 and 1.880 -> 1.931.
    let device =
        device.filter(|_| !has_record(bytes, META_STRETCHDIB) && !window_is_flipped(bytes));
    let out = decode_wmf_inner(bytes, faces, device, &mut at);
    if out.is_none() {
        match at {
            Some((index, func)) => trace_decline(func, index, "record refused by its own handler"),
            None => trace_decline(0, 0, "malformed or unrecognized metafile header"),
        }
    }
    out
}

fn decode_wmf_inner(
    bytes: &[u8],
    faces: &dyn WmfFaces,
    device: Option<(u32, u32)>,
    at: &mut Option<(usize, u16)>,
) -> Option<ImagePaint> {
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

    let mut dc = DcState {
        device_canvas: device.is_some(),
        ..DcState::default()
    };
    let mut dc_stack: Vec<DcState> = Vec::new();
    let mut objects: Vec<Option<GdiObject>> = Vec::new();
    let mut canvas: Option<Pixmap> = None;
    let mut canvas_w = 0u32;
    let mut canvas_h = 0u32;
    let mut record_index = 0usize;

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
        *at = Some((record_index, rd_function));

        // An active clip region is applied around the record as a whole
        // (see `apply_clip`): the canvas as it stood before the record is
        // kept so that whatever lands outside the region can be put back.
        // `None` inside means the record is about to allocate the canvas,
        // whose "before" is all-transparent.
        let clip_guard = match dc.clip {
            Some(clip) if record_paints(rd_function) && !clip.covers_canvas() => {
                Some((clip, canvas.as_ref().map(|pm| pm.data().to_vec())))
            }
            _ => None,
        };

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
                // META_SETROP2. Only the four binary ops this module
                // actually implements (see `R2_COPYPEN`'s own doc
                // comment); every other one bails rather than being
                // painted as if it were a plain copy.
                let rop2 = WmfCursor::new(params).u16_le()?;
                if !matches!(rop2, R2_COPYPEN | R2_XORPEN | R2_MASKPEN | R2_NOP) {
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
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                stroke_line(pm, canvas_w, canvas_h, &dc, dc.current_pos, to)?;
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
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                if !ellipse && gdi_playback(&dc) {
                    paint_box_gdi(
                        pm,
                        canvas_w,
                        canvas_h,
                        &dc,
                        (
                            i32::from(left),
                            i32::from(top),
                            i32::from(right),
                            i32::from(bottom),
                        ),
                    )?;
                } else if let Some(rect) = box_rect(
                    &dc,
                    canvas_w,
                    canvas_h,
                    i32::from(left),
                    i32::from(top),
                    i32::from(right),
                    i32::from(bottom),
                ) {
                    paint_box(pm, canvas_w, &dc, rect, ellipse)?;
                }
            }
            0x0817 => {
                // META_ARC: YEndArc, XEndArc, YStartArc, XStartArc, then
                // the bounding rectangle as Bottom, Right, Top, Left --
                // every field an i16, radial points (Y, X) like the
                // other scalar setters. Verified against the real corpus
                // record rather than assumed: read in this order, both
                // radial points of all four of
                // `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1`'s arcs
                // land on the ellipse the rectangle inscribes (to within
                // integer rounding), which no transposition of the
                // fields reproduces.
                if !dc.has_window {
                    return None;
                }
                // A window that flips exactly one axis reverses
                // orientation, so "counter-clockwise" in logical space is
                // clockwise on the page. Which of the two GDI means there
                // is not settled by any corpus file (the only one with
                // arcs has both extents positive), so it declines rather
                // than drawing a possibly-complementary sweep -- see
                // `arc_path`.
                if (dc.window_ext.0 < 0) != (dc.window_ext.1 < 0) {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let y_end = i32::from(pc.i16_le()?);
                let x_end = i32::from(pc.i16_le()?);
                let y_start = i32::from(pc.i16_le()?);
                let x_start = i32::from(pc.i16_le()?);
                let bottom = i32::from(pc.i16_le()?);
                let right = i32::from(pc.i16_le()?);
                let top = i32::from(pc.i16_le()?);
                let left = i32::from(pc.i16_le()?);
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                if let Some(rect) = box_rect(&dc, canvas_w, canvas_h, left, top, right, bottom) {
                    let start = map_point(&dc, canvas_w, canvas_h, x_start, y_start);
                    let end = map_point(&dc, canvas_w, canvas_h, x_end, y_end);
                    stroke_arc(pm, canvas_w, &dc, rect, start, end)?;
                }
            }
            0x0416 => {
                // META_INTERSECTCLIPRECT: Bottom, Right, Top, Left (the
                // same order as META_RECTANGLE). The new clip region is
                // the old one intersected with this rectangle, or the
                // rectangle itself when no clip was set (GDI's default
                // region is the whole surface). Applied to every
                // painting record while active -- see `apply_clip`.
                //
                // Verified against the corpus file behind this arm: each
                // of `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1`'s
                // label records is preceded by one of these whose Left
                // and Top read in this order equal that label's own X and
                // Y exactly.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let bottom = i32::from(pc.i16_le()?);
                let right = i32::from(pc.i16_le()?);
                let top = i32::from(pc.i16_le()?);
                let left = i32::from(pc.i16_le()?);
                let rect = ClipRect::from_logical(&dc, left, top, right, bottom)?;
                dc.clip = Some(match dc.clip {
                    Some(old) => old.intersect(rect),
                    None => rect,
                });
            }
            0x012C => {
                // META_SELECTCLIPREGION: its one parameter indexes the
                // object table for a region to become the new clip.
                // Index 0 is the "no region" form -- what GDI records for
                // `SelectClipRgn(hdc, NULL)` -- and resets the clip to
                // the whole surface. That is also how LibreOffice's WMF
                // importer reads a 0 (it resets the clip rather than
                // looking up slot 0), and in the corpus file behind this
                // arm slot 0 holds a brush, which no reading could select
                // as a clip region. Every other index
                // declines: this module creates no region objects
                // (`META_CREATEREGION` itself declines), so a nonzero
                // index can only name a pen, brush or font, which is a
                // malformed file rather than a clip to guess at.
                let index = WmfCursor::new(params).u16_le()?;
                if index != 0 {
                    return None;
                }
                dc.clip = None;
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
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                let at_device = gdi_playback(&dc)
                    && paint_polygon_gdi(pm, canvas_w, canvas_h, &dc, std::slice::from_ref(&pts))
                        .is_some();
                if !at_device {
                    paint_polygon(pm, canvas_w, canvas_h, &dc, std::slice::from_ref(&pts))?;
                }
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
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                stroke_polyline(pm, canvas_w, canvas_h, &dc, &pts)?;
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
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                paint_polygon(pm, canvas_w, canvas_h, &dc, &subpaths)?;
            }
            0x02FA => {
                // META_CREATEPENINDIRECT
                let mut pc = WmfCursor::new(params);
                let style = pc.u16_le()?;
                let width_x = pc.i16_le()?;
                let _width_y = pc.i16_le()?;
                let colorref = pc.u32_le()?;
                let pen = if style == PS_SOLID || style == PS_INSIDEFRAME {
                    let rgb = colorref_to_rgb(colorref)?;
                    PenState::Solid {
                        hairline: width_x == 0,
                        width_logical: i32::from(width_x).abs(),
                        rgb,
                        inside_frame: style == PS_INSIDEFRAME,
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
            0x0142 => {
                // META_DIBCREATEPATTERNBRUSH -- MS-WMF 2.3.4.4: Style
                // (u16), ColorUsage (u16), then a DeviceIndependentBitmap.
                //
                // Unlike a *hatch* brush (which `META_CREATEBRUSHINDIRECT`
                // still refuses) nothing about this is inferred: the file
                // states every pixel of the tile and its own color table,
                // so tiling them is reproduction, not approximation. That
                // is the whole reason this one is implemented and hatch
                // brushes are not.
                //
                // It must take an object-table slot even though it is only
                // usable as a fill: `META_SELECTOBJECT` indexes one shared
                // table by position, so dropping it would renumber every
                // later object and silently select the wrong brush or
                // font. That is the same trap `META_CREATEFONTINDIRECT`'s
                // own comment below describes, and this record is why
                // `poi_45541_Footer`'s preview has 893 SELECTOBJECTs
                // riding on 12 of these landing in the right slots.
                let mut pc = WmfCursor::new(params);
                let style = pc.u16_le()?;
                // BS_PATTERN(3) and BS_DIBPATTERNPT(5) are the two styles
                // that carry a DIB here; anything else names a brush kind
                // whose parameter is not a bitmap at all.
                if style != 3 && style != 5 {
                    return None;
                }
                // ColorUsage: DIB_RGB_COLORS only, for the same reason
                // META_STRETCHDIB restricts it -- a palette-indexed color
                // table has no palette to resolve against here.
                if pc.u16_le()? != 0 {
                    return None;
                }
                let dib = read_dib(params.get(pc.pos..)?)?;
                // GDI fixes a pattern brush at 8x8 device pixels. Any
                // other size would have to be tiled at a period this
                // module would be guessing at, so it bails.
                if dib.width as usize != PATTERN_TILE_SIDE
                    || dib.height as usize != PATTERN_TILE_SIDE
                {
                    return None;
                }
                let mut px = [[0u8; 3]; PATTERN_TILE_SIDE * PATTERN_TILE_SIDE];
                for (i, slot) in px.iter_mut().enumerate() {
                    let s = i * 4;
                    *slot = [dib.rgba[s], dib.rgba[s + 1], dib.rgba[s + 2]];
                }
                push_object(
                    &mut objects,
                    GdiObject::Brush(BrushState::Pattern {
                        tile: PatternTile { px },
                    }),
                );
            }
            0x02FB => {
                // META_CREATEFONTINDIRECT (MS-WMF 2.3.4.2), whose one
                // parameter is a `Font` object (2.2.1.3).
                //
                // It must take an object-table slot: `META_SELECTOBJECT`
                // indexes one shared table by position, so silently
                // dropping the font would shift every later index down
                // and select the wrong brush. The real fixture behind
                // this arm (`lo_sd_control_background_color`'s control
                // previews) creates brush=slot 0 then font=slot 1 and
                // then selects 1: without the slot, that select would
                // either miss the table or land on the brush.
                //
                // Nothing here is *refused*. A metafile may create a
                // font it never draws with, and this module handles
                // several such files perfectly (their ink is all
                // `META_PATBLT`); bailing on an escapement or a face
                // this module could not paint would decline them for a
                // record that never produces a pixel. The refusals live
                // at `paint_ext_text`, where a font is about to be used.
                let mut pc = WmfCursor::new(params);
                let height = i32::from(pc.i16_le()?);
                let _width = pc.i16_le()?;
                let escapement = i32::from(pc.i16_le()?);
                let orientation = i32::from(pc.i16_le()?);
                let weight = i32::from(pc.i16_le()?);
                let italic = pc.u8()?;
                let underline = pc.u8()?;
                let strike_out = pc.u8()?;
                // CharSet is kept; OutPrecision, ClipPrecision, Quality
                // and PitchAndFamily are read for their length only --
                // they are font-mapper hints with no effect on the glyphs
                // a *named* face resolves to.
                //
                // CharSet is stored on the font. It decides how a byte
                // above ASCII is read (`latin1_char`: only the Western
                // charsets are, every other one needs a code-page table
                // this module does not carry), and it is the question
                // `SYMBOL_CHARSET` answers differently from any code page
                // -- GDI's own declaration that the bytes index the named
                // face's internal glyph table -- for which
                // `WmfFaces::symbol_marks` is the caller's chance to say
                // what that face draws.
                let charset = *pc.take(5)?.first()?;
                // Facename is variable-length, null-terminated, at most
                // 32 bytes -- never assumed to be exactly 32, so a
                // record that declares a shorter one still reads.
                let tail = params.get(LOGFONT_FACENAME_OFFSET..)?;
                let tail = &tail[..tail.len().min(LOGFONT_FACENAME_MAX)];
                let name_len = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
                let family = core::str::from_utf8(&tail[..name_len]).ok()?;
                let italic = italic != 0;
                push_object(
                    &mut objects,
                    GdiObject::Font(FontState {
                        height,
                        escapement,
                        orientation,
                        decorated: underline != 0 || strike_out != 0,
                        face: faces.face(family, weight >= FW_BOLD, italic),
                        symbol_marks: faces.symbol_marks(
                            family,
                            charset,
                            weight >= FW_BOLD,
                            italic,
                        ),
                        charset,
                    }),
                );
            }
            0x0102 => {
                // META_SETBKMODE. Tracked, not merely validated: it is
                // what decides whether `META_EXTTEXTOUT` fills each
                // character cell with the background color before
                // painting the glyph, which `paint_ext_text` does not
                // model and therefore refuses.
                let mode = WmfCursor::new(params).u16_le()?;
                if mode != BKMODE_TRANSPARENT && mode != BKMODE_OPAQUE {
                    return None;
                }
                dc.bk_mode = mode;
            }
            0x0201 => {
                // META_SETBKCOLOR: consumed only by text-background and
                // hatch-brush painting, neither of which this module
                // does -- `paint_ext_text` refuses the one background
                // mode that would consume it. Still run through
                // `colorref_to_rgb`, so a palette-relative COLORREF
                // bails here exactly as it does at
                // `META_CREATE{PEN,BRUSH}INDIRECT`.
                let colorref = WmfCursor::new(params).u32_le()?;
                colorref_to_rgb(colorref)?;
            }
            0x0209 => {
                // META_SETTEXTCOLOR: the color `paint_ext_text` fills
                // glyphs with.
                let colorref = WmfCursor::new(params).u32_le()?;
                dc.text_color = colorref_to_rgb(colorref)?;
            }
            0x012E => {
                // META_SETTEXTALIGN: tracked, and checked at
                // `paint_ext_text` rather than here -- a metafile may
                // set an alignment and then never paint text this module
                // handles.
                dc.text_align = WmfCursor::new(params).u16_le()?;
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
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                if let Some(rect) = box_rect(&dc, canvas_w, canvas_h, left, top, right, bottom) {
                    match dc.brush {
                        // The overwhelmingly common case, byte-for-byte
                        // the fill it always was.
                        BrushState::Solid { rgb } => fill_rect_no_outline(pm, rect, rgb),
                        // A pattern brush tiles instead of filling flat.
                        // `PATCOPY` is `D = P`, which `composite_rop2`
                        // expresses as its `R2_COPYPEN` case -- and it is
                        // already non-anti-aliased, which is what a
                        // bit-block fill needs.
                        BrushState::Pattern { tile } => {
                            let mut pb = PathBuilder::new();
                            pb.push_rect(rect);
                            if let Some(path) = pb.finish() {
                                composite_rop2(
                                    pm,
                                    &path,
                                    FillRule::Winding,
                                    R2_COPYPEN,
                                    RopSrc::Pattern(tile),
                                )?;
                            }
                        }
                        BrushState::Null => {}
                    }
                }
            }
            0x0A32 => {
                // META_EXTTEXTOUT -- MS-WMF 2.3.5.2. Field order: Y, X,
                // StringLength, fwOpts, the optional Rectangle, the
                // string (padded to a WORD boundary), then the optional
                // per-character advance array.
                //
                // `ETO_CLIPPED` is required, and it is load-bearing
                // twice over: it is what makes the Rectangle field
                // present at all, and that Rectangle is the record's own
                // declared text cell -- the one input `paint_ext_text`
                // needs that the record does not otherwise state (see
                // that function's own doc comment for the baseline
                // derivation and the measurement behind it). A record
                // carrying no Rectangle would need its cell guessed from
                // font metrics, so it bails. `ETO_OPAQUE` also brings a
                // Rectangle but means something different -- fill it
                // with the background color first -- and occurs nowhere
                // in `Test_Examples`, so it bails rather than being
                // silently treated as a clip.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let y = i32::from(pc.i16_le()?);
                let x = i32::from(pc.i16_le()?);
                let str_len = pc.i16_le()?;
                let opts = pc.u16_le()?;
                // `ETO_OPAQUE` means "fill the rectangle with the
                // background color first", which `paint_ext_text` does
                // not model, so it bails rather than being silently
                // treated as a clip.
                if opts & ETO_OPAQUE != 0 || opts & !ETO_CLIPPED != 0 || str_len <= 0 {
                    return None;
                }
                // The `Rectangle` field is present only when one of the
                // two option bits asks for it. Without it there is no
                // clip and no cell -- which is paintable exactly when
                // the alignment states the baseline outright
                // (`TA_BASELINE`), the check `paint_ext_text` makes.
                let rect = if opts & ETO_CLIPPED != 0 {
                    let left = i32::from(pc.i16_le()?);
                    let top = i32::from(pc.i16_le()?);
                    let right = i32::from(pc.i16_le()?);
                    let bottom = i32::from(pc.i16_le()?);
                    Some((left, top, right, bottom))
                } else {
                    None
                };
                let str_len = str_len as usize;
                let text = pc.take(str_len)?.to_vec();
                // MS-WMF: an odd-length string carries one padding byte
                // so the advance array starts on a WORD boundary.
                if str_len % 2 == 1 {
                    pc.u8()?;
                }
                // The `Dx` array is OPTIONAL (MS-WMF 2.3.5.2). Absent --
                // nothing follows the string -- it stays empty and
                // `paint_ext_text` walks the pen by the face's own
                // advances, as GDI does; 13 corpus records (the OLE icon
                // previews of `poi_bug64693` and `poi_bug62513`) are that
                // shape. Present, it must hold exactly one value per
                // character: a short array is a malformed record, not
                // "advance the rest naturally", and fails the read here.
                let mut dx = Vec::new();
                if pc.pos < params.len() {
                    dx.reserve(str_len);
                    for _ in 0..str_len {
                        dx.push(pc.i16_le()?);
                    }
                }
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                paint_ext_text(pm, canvas_w, canvas_h, &dc, x, y, rect, &text, &dx)?;
            }
            0x0940 => {
                // META_DIBBITBLT -- MS-WMF 2.3.1.2: RasterOperation
                // (u32), YSrc, XSrc, then Height, Width, YDest, XDest,
                // then the DeviceIndependentBitmap itself.
                //
                // Only SRCCOPY is recognized, and that is load-bearing
                // rather than merely conservative: the record carries an
                // extra `Reserved` WORD *only when the raster operation
                // has no source operand*. Pinning the op to one that
                // does keeps both the destination rectangle and the DIB
                // at known offsets, so neither is ever read from
                // misaligned bytes.
                //
                // The blit is whole-bitmap and 1:1 -- `XSrc`/`YSrc` at
                // the origin and `Width`/`Height` equal to the DIB's own
                // dimensions. Every one of the corpus's 34 records is
                // that shape; a partial source rectangle would raise a
                // real question this module has no evidence to answer
                // (a bottom-up DIB's source origin is its own last row,
                // not its first), so it bails rather than guessing which
                // corner `YSrc` counts from.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let rop = pc.u32_le()?;
                if rop != ROP_SRCCOPY {
                    return None;
                }
                let y_src = pc.i16_le()?;
                let x_src = pc.i16_le()?;
                let height = i32::from(pc.i16_le()?);
                let width = i32::from(pc.i16_le()?);
                let y_dest = i32::from(pc.i16_le()?);
                let x_dest = i32::from(pc.i16_le()?);
                let dib = read_dib(params.get(pc.pos..)?)?;
                if (x_src, y_src) != (0, 0)
                    || width <= 0
                    || height <= 0
                    || width as u32 != dib.width
                    || height as u32 != dib.height
                {
                    return None;
                }
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                let rect = box_rect(
                    &dc,
                    canvas_w,
                    canvas_h,
                    x_dest,
                    y_dest,
                    x_dest + width,
                    y_dest + height,
                )?;
                blit_dib(pm, &dib, rect)?;
            }
            0x0107 => {
                // META_SETSTRETCHBLTMODE. Parsed and validated, paints
                // nothing by itself: the mode picks GDI's *downsampling
                // rule* when a blit shrinks its source
                // (`BLACKONWHITE`(1)/`WHITEONBLACK`(2) `AND`/`OR` the
                // dropped rows together, `COLORONCOLOR`(3) simply
                // deletes them, `HALFTONE`(4) averages). This module
                // samples nearest-neighbor throughout, which *is*
                // `COLORONCOLOR` -- the mode set before every corpus
                // blit -- so honoring the value would change no pixel in
                // any file it can decode. An out-of-range value still
                // bails, so "ignored" can never quietly become
                // "misread".
                let mode = WmfCursor::new(params).u16_le()?;
                if !(1..=4).contains(&mode) {
                    return None;
                }
            }
            0x0B41 => {
                // META_DIBSTRETCHBLT -- MS-WMF 2.3.1.3. Same shape as
                // META_DIBBITBLT above with one extra pair of fields:
                // RasterOperation (u32), SrcHeight, SrcWidth, YSrc,
                // XSrc, DestHeight, DestWidth, YDest, XDest, then the
                // DeviceIndependentBitmap. The source-operand
                // requirement is exactly ROP_SRCCOPY's own (a
                // source-less op carries a Reserved word instead, which
                // would shift every field after it), so the three ops
                // accepted here are all source-bearing.
                //
                // The source rectangle may select part of the bitmap, in
                // **top-down image coordinates** -- `XSrc`/`YSrc` name its
                // upper-left corner, counted from the bitmap's own top row
                // even though a `BI_RGB` DIB stores its rows bottom-up
                // ([`crop_dib`]). That is MS-WMF's own wording ("the
                // upper-left corner of the source rectangle"), and it is
                // what the corpus needs: `poi_bug64693` and `poi_bug62513`
                // (10 records) blit the TOP half of a 1-bit mask DIB twice
                // as tall as the rectangle (`YSrc` 0, `SrcHeight` half),
                // and PowerPoint's own render paints the icon from exactly
                // that half -- the bottom half is noise. A rectangle that
                // is not wholly inside the bitmap has no pixels to read,
                // and no evidence for what GDI substitutes, so it still
                // declines. The DESTINATION, unlike META_DIBBITBLT's, is
                // free to differ from the source's own size -- that is the
                // entire point of the record, and three of
                // `lo_sd_activex_picture`'s previews really do stretch a
                // 57x57 icon (to 41x57, 173x112, 112x112).
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let rop = pc.u32_le()?;
                if rop != ROP_SRCCOPY
                    && rop != ROP_SRCAND
                    && rop != ROP_SRCPAINT
                    && rop != ROP_SRCINVERT
                {
                    return None;
                }
                let src_height = i32::from(pc.i16_le()?);
                let src_width = i32::from(pc.i16_le()?);
                let y_src = i32::from(pc.i16_le()?);
                let x_src = i32::from(pc.i16_le()?);
                let dest_height = i32::from(pc.i16_le()?);
                let dest_width = i32::from(pc.i16_le()?);
                let y_dest = i32::from(pc.i16_le()?);
                let x_dest = i32::from(pc.i16_le()?);
                let dib = read_dib(params.get(pc.pos..)?)?;
                if dest_width <= 0 || dest_height <= 0 {
                    return None;
                }
                let whole = (x_src, y_src, src_width, src_height)
                    == (0, 0, dib.width as i32, dib.height as i32);
                let dib = if whole {
                    dib
                } else {
                    crop_dib(&dib, x_src, y_src, src_width, src_height)?
                };
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                let rect = box_rect(
                    &dc,
                    canvas_w,
                    canvas_h,
                    x_dest,
                    y_dest,
                    x_dest + dest_width,
                    y_dest + dest_height,
                )?;
                blit_dib_rop(pm, &dib, rect, rop)?;
            }
            0x0F43 => {
                // META_STRETCHDIB -- MS-WMF 2.3.1.6. Field-for-field
                // `META_DIBSTRETCHBLT` above with **one** extra WORD,
                // `ColorUsage`, between the raster operation and the
                // source height: RasterOperation (u32), ColorUsage (u16),
                // SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth,
                // YDest, XDest, then the DeviceIndependentBitmap. Verified
                // field-by-field against the one real corpus record
                // (`poi_tika-2605`'s Photoshop preview): read at this
                // offset the DIB header lands exactly on a valid
                // `BITMAPINFOHEADER` (40, 700x300, 1 plane, 8bpp, BI_RGB)
                // whose declared 256-entry palette plus padded pixel data
                // account for every remaining byte of the record; read one
                // WORD either side it is garbage. That the source and
                // destination rectangles independently equal the
                // `META_SETWINDOWEXT` extent (700x300) is the second,
                // independent confirmation.
                //
                // Everything after the field layout is deliberately
                // delegated rather than duplicated: the same `read_dib`,
                // the same whole-bitmap-at-the-origin source restriction,
                // and the same `blit_dib_rop` (nearest-neighbor, no
                // anti-aliasing) `META_DIBSTRETCHBLT` already uses. There
                // is no second DIB blitter and no second sampling rule.
                if !dc.has_window {
                    return None;
                }
                let mut pc = WmfCursor::new(params);
                let rop = pc.u32_le()?;
                if rop != ROP_SRCCOPY && rop != ROP_SRCAND && rop != ROP_SRCPAINT {
                    return None;
                }
                // `ColorUsage`: only `DIB_RGB_COLORS`(0), where the DIB's
                // own color table holds literal RGB values.
                // `DIB_PAL_COLORS`(1) makes each table entry an index into
                // the playback device's *currently selected palette*, which
                // this module does not implement (`META_CREATEPALETTE` and
                // the whole palette family bail), so honoring it would mean
                // reading palette indices as if they were colors.
                if pc.u16_le()? != 0 {
                    return None;
                }
                let src_height = i32::from(pc.i16_le()?);
                let src_width = i32::from(pc.i16_le()?);
                let y_src = pc.i16_le()?;
                let x_src = pc.i16_le()?;
                let dest_height = i32::from(pc.i16_le()?);
                let dest_width = i32::from(pc.i16_le()?);
                let y_dest = i32::from(pc.i16_le()?);
                let x_dest = i32::from(pc.i16_le()?);
                let dib = read_dib(params.get(pc.pos..)?)?;
                if (x_src, y_src) != (0, 0)
                    || src_width <= 0
                    || src_height <= 0
                    || src_width as u32 != dib.width
                    || src_height as u32 != dib.height
                    || dest_width <= 0
                    || dest_height <= 0
                {
                    return None;
                }
                let pm = ensure_canvas(
                    &mut canvas,
                    &mut canvas_w,
                    &mut canvas_h,
                    dc.window_ext,
                    device,
                )?;
                let rect = box_rect(
                    &dc,
                    canvas_w,
                    canvas_h,
                    x_dest,
                    y_dest,
                    x_dest + dest_width,
                    y_dest + dest_height,
                )?;
                blit_dib_rop(pm, &dib, rect, rop)?;
            }
            0x00F7 => {
                // META_CREATEPALETTE: a LOGPALETTE, held as an object
                // slot and nothing else -- see [`GdiObject::Palette`].
                check_log_palette(params)?;
                push_object(&mut objects, GdiObject::Palette);
            }
            0x0234 => {
                // META_SELECTPALETTE: an object-table index, which must
                // name a palette (GDI selects a palette only through
                // SelectPalette, and only a palette through it). There
                // is no DC state to set: no colour this module resolves
                // goes through the selected palette.
                let idx = usize::from(WmfCursor::new(params).u16_le()?);
                match objects.get(idx) {
                    Some(Some(GdiObject::Palette)) => {}
                    _ => return None,
                }
            }
            0x0035 => {
                // META_REALIZEPALETTE: no parameters. It maps the selected
                // palette onto the device's system palette, which only
                // changes how a palettized display resolves colours; this
                // surface is true-colour, as is PowerPoint's own.
                if !params.is_empty() {
                    return None;
                }
            }
            0x020A => {
                // META_SETTEXTJUSTIFICATION: BreakCount, BreakExtra (the
                // API's two arguments, stored in reverse). Spreading
                // extra space over a line's break characters would move
                // every later glyph, which `paint_ext_text` does not
                // model, so only the no-op form is accepted -- (0, 0),
                // GDI's own reset, which is what a metafile writes when
                // it draws no justified text at all. Anything else
                // declines rather than place text wrongly.
                let mut pc = WmfCursor::new(params);
                let break_count = pc.i16_le()?;
                let break_extra = pc.i16_le()?;
                if break_count != 0 || break_extra != 0 {
                    return None;
                }
            }
            0x012D => {
                // META_SELECTOBJECT
                let idx = usize::from(WmfCursor::new(params).u16_le()?);
                match objects.get(idx) {
                    Some(Some(GdiObject::Pen(p))) => dc.pen = *p,
                    Some(Some(GdiObject::Brush(b))) => dc.brush = *b,
                    // Copied out of the table, exactly like the pen and
                    // the brush, so a later `META_DELETEOBJECT` on this
                    // slot cannot retroactively change the selection.
                    Some(Some(GdiObject::Font(f))) => dc.font = Some(*f),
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
            _ => {
                trace_decline(rd_function, record_index, "unimplemented record type");
                return None;
            }
        }

        if let (Some((clip, before)), Some(pm)) = (clip_guard, canvas.as_mut()) {
            apply_clip(pm, before.as_deref(), clip)?;
        }

        record_index += 1;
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
        let img = decode_wmf(&wmf, &NoFaces).expect("a well-formed rect WMF must decode");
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
        let img = decode_wmf(&wmf, &NoFaces).expect("must decode");
        // (0,0) in raster space is logical (0,0), outside the rect's own
        // logical [10,90] box on both axes -- never painted.
        assert_eq!(img.premultiplied_rgba[3], 0, "top-left corner must stay transparent");
    }

    #[test]
    fn decoding_the_same_bytes_three_times_is_byte_identical() {
        let wmf = build_solid_rect_wmf([10, 200, 90]);
        let a = decode_wmf(&wmf, &NoFaces).unwrap();
        let b = decode_wmf(&wmf, &NoFaces).unwrap();
        let c = decode_wmf(&wmf, &NoFaces).unwrap();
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
        assert_eq!(
            decode_wmf(&out, &NoFaces),
            None,
            "a hatch brush style must bail, not approximate"
        );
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
            decode_wmf(&out, &NoFaces).is_none(),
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
            decode_wmf(&out, &NoFaces),
            None,
            "even though a real rectangle was already painted, this EXTTEXTOUT must still \
             discard the whole decode -- never a partial canvas. Its `fwOpts` is 0, so it \
             declares no Rectangle: there is no text cell to derive a baseline from, and \
             `paint_ext_text` refuses rather than guessing one from font metrics. The \
             already-painted rectangle is the point of the test -- a decoder that kept what \
             it had and dropped what it could not read would return a canvas that looks \
             complete and is not"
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
        let img = decode_wmf(&out, &NoFaces).expect("must decode");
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
        let img = decode_wmf(&out, &NoFaces).expect("a negative window extent must still decode");
        let cx = (img.width / 2) as usize;
        let cy = (img.height / 2) as usize;
        let i = (cy * img.width as usize + cx) * 4;
        assert_eq!(img.premultiplied_rgba[i + 3], 255, "center must be painted, not empty");
        assert!(img.premultiplied_rgba[i + 2] > 150, "must be the blue brush, not transparent");
    }

    #[test]
    fn rejects_a_real_png_signature() {
        let png_sig: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(decode_wmf(png_sig, &NoFaces), None);
    }

    #[test]
    fn rejects_empty_and_truncated_input() {
        assert_eq!(decode_wmf(&[], &NoFaces), None);
        assert_eq!(decode_wmf(&[1, 0, 9, 0], &NoFaces), None);
    }

    // ---------------------------------------------------------------
    // The ActiveX control preview: `META_PATBLT`, `META_DIBBITBLT` and
    // `META_EXTTEXTOUT`.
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

    /// A [`WmfFaces`] that hands back the same real, well-formed font for
    /// every family. `font_test_data::AHEM`'s glyphs are deliberately
    /// solid full-em boxes, which makes "did the label paint, and where"
    /// answerable from a pixel probe instead of from a shaping argument.
    struct AhemFaces;

    impl WmfFaces for AhemFaces {
        fn face(&self, _family: &str, _bold: bool, _italic: bool) -> Option<&'static [u8]> {
            Some(font_test_data::AHEM)
        }
    }

    /// A `META_CREATEFONTINDIRECT` body (MS-WMF 2.2.1.3 `Font`): the
    /// 18-byte fixed prefix plus a NUL-terminated face name. Defaults
    /// mirror the real control previews -- `Height` negative (an em size),
    /// no escapement, `FW_NORMAL`, upright, undecorated.
    fn pack_font(face: &str) -> Vec<u8> {
        pack_font_full(face, -19, 0, 400, 0, 0, 0)
    }

    /// A rotated `LOGFONT`: `Escapement` **and** `Orientation` both set,
    /// which is how GDI (and every real metafile, including
    /// `poi_45541_Footer`'s own 44 rotated records) writes a rotated
    /// face. `pack_font_full` leaves `Orientation` at 0, so it cannot
    /// build one -- and `paint_ext_text` requires the two to agree.
    fn pack_font_rotated(face: &str, height: i16, angle_tenths: i16, weight: i16) -> Vec<u8> {
        let mut v = Vec::new();
        for n in [height, 0i16, angle_tenths, angle_tenths, weight] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(v.len(), LOGFONT_FACENAME_OFFSET);
        v.extend_from_slice(face.as_bytes());
        v.push(0);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    #[allow(clippy::too_many_arguments)]
    fn pack_font_full(
        face: &str,
        height: i16,
        escapement: i16,
        weight: i16,
        italic: u8,
        underline: u8,
        strike_out: u8,
    ) -> Vec<u8> {
        let mut v = Vec::new();
        for n in [height, 0i16, escapement, 0, weight] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(&[italic, underline, strike_out, 0, 0, 0, 0, 0]);
        assert_eq!(v.len(), LOGFONT_FACENAME_OFFSET);
        v.extend_from_slice(face.as_bytes());
        v.push(0);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    /// `META_EXTTEXTOUT`: Y, X, StringLength, fwOpts, [Rectangle], String
    /// (WORD-padded), then the per-character `Dx` advance array when
    /// `dx_advance` is `Some`.
    fn pack_exttextout(
        y: i16,
        x: i16,
        s: &str,
        opts: u16,
        rect: Option<[i16; 4]>,
        dx_advance: Option<i16>,
    ) -> Vec<u8> {
        pack_exttextout_bytes(y, x, s.as_bytes(), opts, rect, dx_advance)
    }

    /// [`pack_exttextout`] for a string that is **bytes**, not UTF-8 --
    /// which is what a `META_EXTTEXTOUT` string really is: code-page
    /// bytes whose meaning belongs to the selected font's `CharSet`.
    fn pack_exttextout_bytes(
        y: i16,
        x: i16,
        s: &[u8],
        opts: u16,
        rect: Option<[i16; 4]>,
        dx_advance: Option<i16>,
    ) -> Vec<u8> {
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
        v.extend_from_slice(s);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        if let Some(advance) = dx_advance {
            for _ in 0..s.len() {
                v.extend_from_slice(&advance.to_le_bytes());
            }
        }
        v
    }

    /// A `BITMAPINFOHEADER` DIB: `w` x `h`, 24-bit `BI_RGB`, bottom-up,
    /// every pixel `rgb` except the image's own **top-left**, which is
    /// `corner` -- so a test can prove the bottom-up row order was
    /// honored rather than assumed.
    fn pack_dib(w: i32, h: i32, bit_count: u16, compression: u32, rgb: [u8; 3], corner: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes()); // biSize
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&h.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        v.extend_from_slice(&bit_count.to_le_bytes());
        v.extend_from_slice(&compression.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes()); // biSizeImage
        v.extend_from_slice(&0u32.to_le_bytes()); // biXPelsPerMeter
        v.extend_from_slice(&0u32.to_le_bytes()); // biYPelsPerMeter
        v.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
        v.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant
        let width = w.unsigned_abs() as usize;
        let height = h.unsigned_abs() as usize;
        let stride = (width * 3 + 3) & !3usize;
        for row in 0..height {
            // Bottom-up: file row 0 is the image's own LAST row, so the
            // image's top-left pixel lives in the file's last row.
            let is_top = row + 1 == height;
            for x in 0..width {
                let c = if is_top && x == 0 { corner } else { rgb };
                v.extend_from_slice(&[c[2], c[1], c[0]]); // BGR
            }
            v.resize(v.len() + (stride - width * 3), 0);
        }
        v
    }

    /// A 24-bit `BI_RGB` DIB whose pixel at **top-down** image coordinates
    /// `(x, y)` is `f(x, y)` -- for a test that has to tell *which part* of
    /// a bitmap a source rectangle selected, which [`pack_dib`]'s one
    /// odd-pixel-out cannot. Packed bottom-up like every `BI_RGB` DIB, so
    /// file row 0 is `y = h - 1`.
    fn pack_dib_px(w: i32, h: i32, f: impl Fn(i32, i32) -> [u8; 3]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes()); // biSize
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&h.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        v.extend_from_slice(&DIB_BITCOUNT_24.to_le_bytes());
        v.extend_from_slice(&DIB_BI_RGB.to_le_bytes());
        for _ in 0..5 {
            v.extend_from_slice(&0u32.to_le_bytes()); // size/ppm/clr fields
        }
        let stride = (w as usize * 3 + 3) & !3usize;
        for row in 0..h {
            let y = h - 1 - row;
            for x in 0..w {
                let c = f(x, y);
                v.extend_from_slice(&[c[2], c[1], c[0]]); // BGR
            }
            v.resize(v.len() + (stride - w as usize * 3), 0);
        }
        v
    }

    /// [`pack_dib`]'s 32-bit sibling, packed **correctly** -- four bytes
    /// a pixel, `BGR` then the format's own reserved byte, which this
    /// sets to `reserved` so a test can prove it is not read as alpha.
    ///
    /// It exists because `pack_dib` writes 24-bit-sized rows whatever bit
    /// count it is handed, which is fine for proving a *refusal* but
    /// cannot prove an acceptance.
    fn pack_dib_32bpp(w: i32, h: i32, rgb: [u8; 3], corner: [u8; 3], reserved: u8) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes()); // biSize
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&h.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        v.extend_from_slice(&DIB_BITCOUNT_32.to_le_bytes());
        v.extend_from_slice(&DIB_BI_RGB.to_le_bytes());
        for _ in 0..5 {
            v.extend_from_slice(&0u32.to_le_bytes()); // size/ppm/clr fields
        }
        let (width, height) = (w.unsigned_abs() as usize, h.unsigned_abs() as usize);
        for row in 0..height {
            // Bottom-up, exactly as `pack_dib`: file row 0 is the image's
            // own last row, so its top-left pixel is in the file's last.
            let is_top = row + 1 == height;
            for x in 0..width {
                let c = if is_top && x == 0 { corner } else { rgb };
                v.extend_from_slice(&[c[2], c[1], c[0], reserved]);
            }
            // 4 bytes a pixel is already 4-byte aligned: no row padding.
        }
        v
    }

    /// `META_DIBBITBLT`: RasterOperation(u32), YSrc, XSrc, Height, Width,
    /// YDest, XDest, then the `DeviceIndependentBitmap` itself.
    fn pack_dibbitblt(rop: u32, h: i16, w: i16, y_dest: i16, x_dest: i16, dib: &[u8]) -> Vec<u8> {
        pack_dibbitblt_src(rop, 0, 0, h, w, y_dest, x_dest, dib)
    }

    #[allow(clippy::too_many_arguments)]
    fn pack_dibbitblt_src(
        rop: u32,
        y_src: i16,
        x_src: i16,
        h: i16,
        w: i16,
        y_dest: i16,
        x_dest: i16,
        dib: &[u8],
    ) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&rop.to_le_bytes());
        for n in [y_src, x_src, h, w, y_dest, x_dest] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(dib);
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
                &pack_exttextout(
                    16,
                    18,
                    "CheckBox1",
                    ETO_CLIPPED,
                    Some([18, 16, 200, 38]),
                    Some(11),
                ),
            ),
            record(
                0x0940,
                &pack_dibbitblt(
                    ROP_SRCCOPY,
                    13,
                    13,
                    20,
                    1,
                    &pack_dib(13, 13, DIB_BITCOUNT_24, DIB_BI_RGB, [255, 255, 255], [0, 0, 0]),
                ),
            ),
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
        let img = decode_wmf(&build_control_preview_wmf([200, 200, 200]), &AhemFaces)
            .expect("a control-preview WMF must now decode");
        // Probed *below* the label's own cell rectangle (logical y 16..38
        // of a 54-unit window), not at the canvas center: the center now
        // has the painted label over it, which is the point of
        // `a_control_preview_paints_its_label`. This test is about the
        // background fill underneath.
        let sy = f64::from(img.height) / 54.0;
        let mid = px(&img, img.width / 2, (46.0 * sy) as u32);
        assert_eq!(mid, [200, 200, 200, 255], "background must be the brush color");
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
        let img = decode_wmf(&wrap(&recs, 1), &NoFaces).expect("must decode");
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
                decode_wmf(&wrap(&recs, 1), &NoFaces).is_none(),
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
        let img = decode_wmf(&wrap(&recs, 2), &NoFaces).expect("must decode");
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
        let img = decode_wmf(&wrap(&recs, 2), &NoFaces).expect("must decode");
        let mid = px(&img, img.width / 2, img.height / 2);
        assert_eq!(
            [mid[0], mid[1], mid[2]],
            [240, 12, 60],
            "selecting a font must leave the brush selected"
        );
    }

    /// A minimal metafile that blits `dib` over a 100x100 window at
    /// `(dest_x, dest_y)`, `w` x `h`, with no background underneath, so a
    /// probe reads the blit and nothing else.
    fn blit_only_wmf(w: i16, h: i16, dest_x: i16, dest_y: i16, dib: &[u8]) -> Vec<u8> {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0940, &pack_dibbitblt(ROP_SRCCOPY, h, w, dest_y, dest_x, dib)),
            record(0x0000, &[]),
        ];
        wrap(&recs, 0)
    }

    #[test]
    fn a_dib_blit_paints_its_real_pixels_bottom_up() {
        // The checkbox square itself. The DIB is red everywhere except
        // its own top-left pixel, which is blue -- and a DIB's rows are
        // stored bottom-up, so a decoder that replayed the rows in file
        // order would put the blue pixel at the BOTTOM left. Probing for
        // it is what makes this test about orientation rather than about
        // "some pixels appeared".
        //
        // The expected orientation is not this decoder's own opinion: it
        // is PowerPoint's. In its COM render of
        // `lo_sd_control_background_color`, the control preview's 13x13
        // checkbox shows its dark `#a0a0a0` 3-D shadow along the TOP
        // edge, and that row is the metafile's own LAST row of pixel
        // data.
        let dib = pack_dib(8, 8, DIB_BITCOUNT_24, DIB_BI_RGB, [255, 0, 0], [0, 0, 255]);
        let img = decode_wmf(&blit_only_wmf(8, 8, 10, 10, &dib), &NoFaces)
            .expect("a 24bpp BI_RGB blit must decode");
        // Window 100x100 -> a square canvas; logical (10,10)..(18,18)
        // maps to the same fraction of it.
        let s = f64::from(img.width) / 100.0;
        let inside = |lx: f64, ly: f64| px(&img, (lx * s) as u32, (ly * s) as u32);
        let top_left = inside(10.4, 10.4);
        let bottom_left = inside(10.4, 17.6);
        assert_eq!(
            [top_left[0], top_left[1], top_left[2]],
            [0, 0, 255],
            "the DIB's own top-left pixel must land at the top: {top_left:?}"
        );
        assert_eq!(
            [bottom_left[0], bottom_left[1], bottom_left[2]],
            [255, 0, 0],
            "the bottom-left must be the fill color, not the flipped corner: {bottom_left:?}"
        );
        // ...and nothing outside the destination rectangle was touched.
        assert_eq!(px(&img, 0, 0)[3], 0, "outside the blit must stay unpainted");
    }

    #[test]
    fn dib_declines_every_variant_the_corpus_does_not_contain() {
        // Bounded by evidence, on purpose: all 34 `META_DIBBITBLT`
        // records across `Test_Examples` are one shape -- SRCCOPY, a
        // 40-byte `BITMAPINFOHEADER`, 24-bit `BI_RGB`, bottom-up, whole
        // bitmap, 1:1. Each refusal below would otherwise need a color
        // table, a channel-mask set, an RLE decoder or a row-order flip
        // this module has nothing to verify against, and a misread DIB
        // blits confidently wrong pixels rather than failing visibly.
        let ok = pack_dib(8, 8, DIB_BITCOUNT_24, DIB_BI_RGB, [1, 2, 3], [4, 5, 6]);
        assert!(
            decode_wmf(&blit_only_wmf(8, 8, 0, 0, &ok), &NoFaces).is_some(),
            "the one supported variant must decode, or the refusals below prove nothing"
        );

        for (name, dib) in [
            (
                "8bpp paletted",
                pack_dib(8, 8, 8, DIB_BI_RGB, [1, 2, 3], [4, 5, 6]),
            ),
            (
                "16bpp",
                pack_dib(8, 8, 16, DIB_BI_RGB, [1, 2, 3], [4, 5, 6]),
            ),
            (
                "BI_RLE8 compression",
                pack_dib(8, 8, DIB_BITCOUNT_24, 1, [1, 2, 3], [4, 5, 6]),
            ),
            (
                "BI_BITFIELDS compression",
                pack_dib(8, 8, DIB_BITCOUNT_24, 3, [1, 2, 3], [4, 5, 6]),
            ),
        ] {
            assert!(
                decode_wmf(&blit_only_wmf(8, 8, 0, 0, &dib), &NoFaces).is_none(),
                "{name} must decline rather than be blitted as 24-bit BI_RGB"
            );
        }

        // 32-bit `BI_RGB` is deliberately *not* in that list any more,
        // and the shape of these refusals is why it needs a case of its
        // own: `pack_dib` writes 24-bit-sized rows whatever bit count it
        // is handed, so the "32bpp" entry this list used to carry
        // declined because its pixel array was short -- it never proved
        // the depth itself was refused. Packed correctly it decodes:
        // `crate::emf`'s `EMR_STRETCHDIBITS` carries that form (see
        // [`DIB_BITCOUNT_32`]) and the reader is shared, so the rule is
        // the format's rather than the container's.
        let wide = pack_dib_32bpp(8, 8, [1, 2, 3], [4, 5, 6], 0);
        let painted = decode_wmf(&blit_only_wmf(8, 8, 0, 0, &wide), &NoFaces)
            .expect("a correctly packed 32-bit BI_RGB DIB must decode");
        // The reserved byte was 0 in every pixel. Had it been taken for
        // alpha the whole bitmap would be transparent, which is exactly
        // what the corpus EMF would have rendered as.
        assert_eq!(
            painted.premultiplied_rgba[..4],
            [4, 5, 6, 255],
            "the 32-bit form's fourth byte is reserved, not alpha"
        );

        // A top-down DIB (negative Height) is a real, legal form -- and
        // its row order is the opposite of the one form this module has
        // ever seen. Refused rather than flipped on faith.
        let mut top_down = ok.clone();
        top_down[8..12].copy_from_slice(&(-8i32).to_le_bytes());
        assert!(
            decode_wmf(&blit_only_wmf(8, 8, 0, 0, &top_down), &NoFaces).is_none(),
            "a top-down DIB must decline rather than be blitted upside down"
        );

        // A `BITMAPCOREHEADER` (12 bytes) puts the pixel data somewhere
        // else entirely.
        let mut core_header = ok.clone();
        core_header[0..4].copy_from_slice(&12u32.to_le_bytes());
        assert!(
            decode_wmf(&blit_only_wmf(8, 8, 0, 0, &core_header), &NoFaces).is_none(),
            "a BITMAPCOREHEADER must decline rather than be read at BITMAPINFOHEADER offsets"
        );

        // A header that declares more pixels than the record carries.
        let truncated = &ok[..ok.len() - 8];
        assert!(
            decode_wmf(&blit_only_wmf(8, 8, 0, 0, truncated), &NoFaces).is_none(),
            "a DIB whose own declared size overruns its record must decline"
        );

        // A partial source rectangle: `XSrc`/`YSrc` away from the origin,
        // or a destination size that disagrees with the bitmap's own.
        // Both raise a question (which corner does `YSrc` count from in a
        // bottom-up DIB?) with no corpus evidence to answer it.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0940,
                &pack_dibbitblt_src(ROP_SRCCOPY, 2, 2, 4, 4, 0, 0, &ok),
            ),
            record(0x0000, &[]),
        ];
        assert!(
            decode_wmf(&wrap(&recs, 0), &NoFaces).is_none(),
            "a partial-source DIB blit must decline rather than guess the source origin"
        );
    }

    /// `META_DIBSTRETCHBLT` params (MS-WMF 2.3.1.3): RasterOperation
    /// (u32), SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth,
    /// YDest, XDest, then the `DeviceIndependentBitmap`.
    #[allow(clippy::too_many_arguments)]
    fn pack_dibstretchblt(
        rop: u32,
        src_h: i16,
        src_w: i16,
        y_src: i16,
        x_src: i16,
        dest_h: i16,
        dest_w: i16,
        y_dest: i16,
        x_dest: i16,
        dib: &[u8],
    ) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&rop.to_le_bytes());
        for n in [src_h, src_w, y_src, x_src, dest_h, dest_w, y_dest, x_dest] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(dib);
        v
    }

    /// A 1-bit `BI_RGB` DIB with an explicit two-entry color table.
    /// `set` names the palette color a 1 bit resolves to and `clear` the
    /// one a 0 bit does; `ones` is the set of `(x, y)` pixels, in
    /// top-down image coordinates, whose bit is 1.
    fn pack_dib_1bpp(w: i32, h: i32, clear: [u8; 3], set: [u8; 3], ones: &[(i32, i32)]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes()); // biSize
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&h.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        v.extend_from_slice(&DIB_BITCOUNT_1.to_le_bytes());
        v.extend_from_slice(&DIB_BI_RGB.to_le_bytes());
        for _ in 0..5 {
            v.extend_from_slice(&0u32.to_le_bytes()); // sizeImage, ppm x2, clrUsed, clrImportant
        }
        for c in [clear, set] {
            v.extend_from_slice(&[c[2], c[1], c[0], 0]); // RGBQUAD: B, G, R, reserved
        }
        let width = w.unsigned_abs() as usize;
        let height = h.unsigned_abs() as usize;
        let stride = ((width + 7) / 8 + 3) & !3usize;
        for row in 0..height {
            // Bottom-up: file row 0 is the image's own LAST row.
            let img_y = (height - 1 - row) as i32;
            let mut bytes = vec![0u8; stride];
            for x in 0..width {
                if ones.contains(&(x as i32, img_y)) {
                    bytes[x / 8] |= 0x80 >> (x % 8);
                }
            }
            v.extend_from_slice(&bytes);
        }
        v
    }

    #[test]
    fn the_and_mask_or_image_icon_pair_paints_the_icon_and_leaves_the_face_alone() {
        // The whole reason `META_DIBSTRETCHBLT` exists in this module.
        // `lo_sd_activex_picture`'s 16 icon-bearing ActiveX previews each
        // blit an icon twice: a 1-bit mask under SRCAND, then a 24-bit
        // color bitmap under SRCPAINT. Neither half is meaningful alone,
        // and this test is built so that a decoder that painted only one
        // of them fails.
        //
        // 4x4 mask, all bits 0 (black) except the top-left pixel, whose
        // bit is 1 (white). ANDing that over a (0xF0,0xF0,0xF0) button
        // face clears every pixel to black EXCEPT the top-left, which
        // keeps the face. Then a color bitmap that is pure red
        // everywhere except a BLUE top-left is ORed over it.
        //
        // The two probes below are each independently discriminating,
        // which is the point of these particular colors:
        //   * top-left  -> 0xF0F0F0 | 0x0000FF = (240,240,255): the face
        //     survived the mask and the color was ORed, not copied, over
        //     it. A SRCCOPY would have left pure blue.
        //   * any other -> 0x000000 | 0xFF0000 = (255,0,0): a pixel the
        //     mask cleared shows the color bitmap with no trace of the
        //     face. Skip the AND half and this reads (255,240,240).
        let mask = pack_dib_1bpp(4, 4, [0, 0, 0], [255, 255, 255], &[(0, 0)]);
        let color = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [255, 0, 0], [0, 0, 255]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [0xF0, 0xF0, 0xF0], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0107, &(3u16).to_le_bytes()), // SETSTRETCHBLTMODE COLORONCOLOR
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCAND, 4, 4, 0, 0, 40, 40, 20, 20, &mask),
            ),
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCPAINT, 4, 4, 0, 0, 40, 40, 20, 20, &color),
            ),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 1), &NoFaces).expect("the icon pair must decode");
        let s = f64::from(img.width) / 100.0;
        let at = |lx: f64, ly: f64| px(&img, (lx * s) as u32, (ly * s) as u32);
        // The destination is 40x40 logical units for a 4x4 source, so
        // each source texel covers a 10x10 block: (25,25) is the
        // top-left texel and (35,35) the one diagonally next to it.
        let top_left = at(25.0, 25.0);
        assert_eq!(
            [top_left[0], top_left[1], top_left[2]],
            [0xF0, 0xF0, 0xFF],
            "the masked-through pixel must be the surviving face ORed \
             with blue, not replaced by it: {top_left:?}"
        );
        let icon = at(35.0, 35.0);
        assert_eq!(
            [icon[0], icon[1], icon[2]],
            [255, 0, 0],
            "a pixel the mask cleared must show the color bitmap alone, \
             with no trace of the 0xF0 face: {icon:?}"
        );
        let face = at(10.0, 10.0);
        assert_eq!(
            [face[0], face[1], face[2]],
            [0xF0, 0xF0, 0xF0],
            "outside the blit rectangle the button face must be untouched: {face:?}"
        );
    }

    #[test]
    fn a_stretch_blit_really_stretches_rather_than_blitting_one_to_one() {
        // `META_DIBSTRETCHBLT`'s reason for existing, and the one thing
        // `META_DIBBITBLT` refuses: three of `lo_sd_activex_picture`'s
        // previews scale a 57x57 icon to 41x57, 173x112 and 112x112.
        // A 2x2 source blown up to 80x80 logical units puts each source
        // texel in its own quadrant, so a decoder that ignored
        // DestWidth/DestHeight and blitted 2x2 device pixels would leave
        // three of the four probes unpainted.
        let dib = pack_dib(2, 2, DIB_BITCOUNT_24, DIB_BI_RGB, [10, 200, 10], [0, 0, 255]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCCOPY, 2, 2, 0, 0, 80, 80, 10, 10, &dib),
            ),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 0), &NoFaces).expect("a stretched SRCCOPY must decode");
        let s = f64::from(img.width) / 100.0;
        let at = |lx: f64, ly: f64| px(&img, (lx * s) as u32, (ly * s) as u32);
        // `pack_dib` puts `corner` at the image's own TOP-left, so the
        // top-left quadrant is blue and the other three are green.
        for (lx, ly, want, why) in [
            (30.0, 30.0, [0, 0, 255], "top-left quadrant"),
            (70.0, 30.0, [10, 200, 10], "top-right quadrant"),
            (30.0, 70.0, [10, 200, 10], "bottom-left quadrant"),
            (70.0, 70.0, [10, 200, 10], "bottom-right quadrant"),
        ] {
            let got = at(lx, ly);
            assert_eq!([got[0], got[1], got[2]], want, "{why}: {got:?}");
        }
        // Outside the 80x80 destination nothing was touched, which is
        // also what proves the stretch stopped where it was told to.
        assert_eq!(
            px(&img, 0, 0)[3],
            0,
            "outside the destination rectangle must stay unpainted"
        );
    }

    #[test]
    fn stretch_blit_declines_the_forms_it_has_no_evidence_for() {
        let dib = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [1, 2, 3], [4, 5, 6]);
        let one_blit = |blit: Vec<u8>, extra: Option<Vec<u8>>| {
            let mut recs = vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
            ];
            if let Some(e) = extra {
                recs.push(e);
            }
            recs.push(record(0x0B41, &blit));
            recs.push(record(0x0000, &[]));
            decode_wmf(&wrap(&recs, 0), &NoFaces)
        };
        assert!(
            one_blit(
                pack_dibstretchblt(ROP_SRCCOPY, 4, 4, 0, 0, 40, 40, 10, 10, &dib),
                None
            )
            .is_some(),
            "the supported form must decode, or the refusals below prove nothing"
        );
        // A raster op with no source operand carries a Reserved word the
        // fixed fields above would then be read through -- every field
        // after it would come from the wrong offset.
        assert!(
            one_blit(
                pack_dibstretchblt(0x0000_0042, 4, 4, 0, 0, 40, 40, 10, 10, &dib), // BLACKNESS
                None
            )
            .is_none(),
            "a source-less raster op must decline rather than misread the destination"
        );
        // PATINVERT: a source-bearing op this module has no way to
        // reproduce (XOR against the current brush).
        assert!(
            one_blit(
                pack_dibstretchblt(0x005A_0049, 4, 4, 0, 0, 40, 40, 10, 10, &dib),
                None
            )
            .is_none(),
            "an unrecognized ternary raster op must decline rather than blit as a copy"
        );
        // A source rectangle inside the bitmap now decodes -- `YSrc`
        // counts from the top, see
        // `a_stretch_blit_source_rect_is_cut_from_the_bitmaps_top_left`
        // -- but one that is NOT inside it has no pixels to read and no
        // evidence for what GDI substitutes, so each of these declines.
        assert!(
            one_blit(
                pack_dibstretchblt(ROP_SRCCOPY, 2, 2, 1, 1, 40, 40, 10, 10, &dib),
                None
            )
            .is_some(),
            "an in-range partial source is now decoded; the refusals below prove nothing without it"
        );
        for (name, blit) in [
            (
                "a source rectangle running off the bottom edge",
                pack_dibstretchblt(ROP_SRCCOPY, 2, 2, 3, 1, 40, 40, 10, 10, &dib),
            ),
            (
                "a source rectangle running off the right edge",
                pack_dibstretchblt(ROP_SRCCOPY, 2, 2, 1, 3, 40, 40, 10, 10, &dib),
            ),
            (
                "a source rectangle taller than the bitmap",
                pack_dibstretchblt(ROP_SRCCOPY, 5, 4, 0, 0, 40, 40, 10, 10, &dib),
            ),
            (
                "a source rectangle wider than the bitmap",
                pack_dibstretchblt(ROP_SRCCOPY, 4, 5, 0, 0, 40, 40, 10, 10, &dib),
            ),
            (
                "a negative source origin",
                pack_dibstretchblt(ROP_SRCCOPY, 2, 2, -1, 0, 40, 40, 10, 10, &dib),
            ),
            (
                "a negative source width (a mirrored blit)",
                pack_dibstretchblt(ROP_SRCCOPY, 4, -4, 0, 3, 40, 40, 10, 10, &dib),
            ),
            (
                "an empty source rectangle",
                pack_dibstretchblt(ROP_SRCCOPY, 0, 4, 0, 0, 40, 40, 10, 10, &dib),
            ),
        ] {
            assert!(
                one_blit(blit, None).is_none(),
                "{name} must decline rather than read outside the bitmap"
            );
        }
        // A degenerate destination.
        assert!(
            one_blit(
                pack_dibstretchblt(ROP_SRCCOPY, 4, 4, 0, 0, 0, 40, 10, 10, &dib),
                None
            )
            .is_none(),
            "a zero-height destination must decline"
        );
        // `META_SETSTRETCHBLTMODE` is ignored, but only after its value
        // is checked: an out-of-range mode still declines, so "ignored"
        // can never quietly become "misread".
        assert!(
            one_blit(
                pack_dibstretchblt(ROP_SRCCOPY, 4, 4, 0, 0, 40, 40, 10, 10, &dib),
                Some(record(0x0107, &(4u16).to_le_bytes()))
            )
            .is_some(),
            "HALFTONE(4) is a real GDI stretch mode and must not decline"
        );
        assert!(
            one_blit(
                pack_dibstretchblt(ROP_SRCCOPY, 4, 4, 0, 0, 40, 40, 10, 10, &dib),
                Some(record(0x0107, &(9u16).to_le_bytes()))
            )
            .is_none(),
            "an out-of-range stretch mode must decline rather than be silently ignored"
        );
    }

    /// One `META_DIBSTRETCHBLT` into the `(10, 10)` corner of a 100x100
    /// window, then probes at the centre of each destination cell of a
    /// `cols x rows` grid of `cell`-sized texels, row-major.
    fn blit_grid(
        dib: &[u8],
        src: (i16, i16, i16, i16), // (x_src, y_src, w, h)
        cols: i32,
        rows: i32,
        cell: i32,
    ) -> Option<Vec<[u8; 4]>> {
        let (x_src, y_src, w, h) = src;
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0B41,
                &pack_dibstretchblt(
                    ROP_SRCCOPY,
                    h,
                    w,
                    y_src,
                    x_src,
                    (rows * cell) as i16,
                    (cols * cell) as i16,
                    10,
                    10,
                    dib,
                ),
            ),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 0), &NoFaces)?;
        let mut out = Vec::new();
        for j in 0..rows {
            for i in 0..cols {
                let lx = (10 + i * cell + cell / 2) as u32;
                let ly = (10 + j * cell + cell / 2) as u32;
                out.push(px_logical(&img, lx, ly));
            }
        }
        Some(out)
    }

    #[test]
    fn a_stretch_blit_source_rect_is_cut_from_the_bitmaps_top_left() {
        // `poi_bug64693` and `poi_bug62513` (10 records between them)
        // blit a 1-bit AND mask whose DIB is TWICE as tall as the source
        // rectangle: 40x80 bitmap, `SrcHeight` 40, `YSrc` 0. The decoder
        // used to decline the whole file for it, because "which corner
        // does `YSrc` count from in a bottom-up DIB?" had no evidence.
        // It does now: the top half of that bitmap is the real mask
        // (its silhouette matches the colour image's footprint) and the
        // bottom half is noise, and PowerPoint's own render paints the
        // icon with the top half -- so the source rectangle is in
        // top-down image coordinates, as MS-WMF 2.3.1.3 words it ("the
        // upper-left corner of the source rectangle").
        //
        // A 6x8 bitmap whose every texel names its own (x, y) in its
        // colour, so a probe reads back *where* the rectangle was cut,
        // on both axes at once: red = x * 40, green = y * 30.
        let dib = pack_dib_px(6, 8, |x, y| [(x * 40) as u8, (y * 30) as u8, 7]);
        // XSrc 2, YSrc 3, 3 wide and 4 tall, stretched to 30x40 so each
        // source texel covers a 10x10 destination cell.
        let cells = blit_grid(&dib, (2, 3, 3, 4), 3, 4, 10)
            .expect("an in-range partial source must decode");
        for j in 0..4i32 {
            for i in 0..3i32 {
                let got = cells[(j * 3 + i) as usize];
                assert_eq!(
                    [got[0], got[1], got[2]],
                    [((2 + i) * 40) as u8, ((3 + j) * 30) as u8, 7],
                    "destination cell ({i}, {j}) must show source texel ({}, {})",
                    2 + i,
                    3 + j
                );
            }
        }
    }

    #[test]
    fn a_stretch_blit_with_ysrc_zero_and_half_the_height_reads_the_top_half() {
        // The exact shape of the corpus record, reduced: a bitmap that is
        // red in its top half and blue in its bottom half, `YSrc` 0 and
        // `SrcHeight` half of it. The wrong answer -- the bitmap's last
        // rows, which is where a bottom-up file's *first* rows are -- is
        // blue, and is what a decoder that read `YSrc` from the file's
        // own origin would paint.
        let dib = pack_dib_px(4, 8, |_, y| if y < 4 { [255, 0, 0] } else { [0, 0, 255] });
        let top = blit_grid(&dib, (0, 0, 4, 4), 1, 1, 40).expect("the top half decodes");
        assert_eq!(&top[0][..3], &[255, 0, 0], "YSrc 0 is the top half");
        let bottom = blit_grid(&dib, (0, 4, 4, 4), 1, 1, 40).expect("the bottom half decodes");
        assert_eq!(&bottom[0][..3], &[0, 0, 255], "YSrc 4 is the bottom half");
    }

    /// A 100x100 window with the `(0xF0, 0xF0, 0xF0)` button face already
    /// painted -- or **not**, which is the point of `with_face` -- and
    /// then `blits` in order.
    fn blit_probe(with_face: bool, blits: &[(u32, &[u8])]) -> ImagePaint {
        let mut recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
        ];
        if with_face {
            recs.push(record(0x02FC, &pack_brush(0, [0xF0, 0xF0, 0xF0], 0)));
            recs.push(record(0x012D, &(0u16).to_le_bytes()));
            recs.push(record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)));
        }
        for (rop, dib) in blits {
            // 4x4 source onto a 40x40 destination at (20, 20): each
            // source texel is a 10x10 cell, texel (0,0) centred at
            // logical (25, 25).
            recs.push(record(
                0x0B41,
                &pack_dibstretchblt(*rop, 4, 4, 0, 0, 40, 40, 20, 20, dib),
            ));
        }
        recs.push(record(0x0000, &[]));
        decode_wmf(&wrap(&recs, 1), &NoFaces).expect("the blit sequence must decode")
    }

    #[test]
    fn srcinvert_xors_the_bitmap_over_the_destination() {
        // 0xF0 ^ 0x0F = 0xFF, 0xF0 ^ 0x3C = 0xCC, 0xF0 ^ 0xFF = 0x0F.
        // Each of the three ops this module could have confused it with
        // gives a different answer: SRCPAINT (0xFF, 0xFC, 0xFF), SRCAND
        // (0x00, 0x30, 0xF0) and SRCCOPY (0x0F, 0x3C, 0xFF).
        let color = pack_dib(
            4,
            4,
            DIB_BITCOUNT_24,
            DIB_BI_RGB,
            [0x0F, 0x3C, 0xFF],
            [0x0F, 0x3C, 0xFF],
        );
        let img = blit_probe(true, &[(ROP_SRCINVERT, &color)]);
        let got = px_logical(&img, 35, 35);
        assert_eq!(
            [got[0], got[1], got[2], got[3]],
            [0xFF, 0xCC, 0x0F, 255],
            "SRCINVERT is D ^ S over the button face: {got:?}"
        );
        let face = px_logical(&img, 10, 10);
        assert_eq!(
            [face[0], face[1], face[2]],
            [0xF0, 0xF0, 0xF0],
            "outside the blit the face is untouched"
        );
    }

    #[test]
    fn the_and_mask_xor_image_icon_pair_leaves_the_canvas_transparent_outside_the_icon() {
        // `poi_bug64693`'s own shape: no button face underneath at all.
        // The OLE icon's preview blits straight onto an unpainted canvas,
        // a 1-bit mask under SRCAND and then the colour image under
        // SRCINVERT. GDI has a backdrop for that; this canvas does not --
        // alpha 0 means "no record has painted here yet" -- so every
        // pixel must be decided by what the PAIR leaves, independent of
        // whatever the backdrop was.
        //
        // Mask: bit 1 (white = "keep the backdrop") at the top-left texel
        // only; bit 0 (black = "this is the icon") everywhere else.
        // Colour: red where the mask is 0 and black where it is 1 -- the
        // idiom's own contract, which is what makes XOR over the kept
        // backdrop an identity.
        let mask = pack_dib_1bpp(4, 4, [0, 0, 0], [255, 255, 255], &[(0, 0)]);
        let color = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [255, 0, 0], [0, 0, 0]);
        let img = blit_probe(false, &[(ROP_SRCAND, &mask), (ROP_SRCINVERT, &color)]);
        let icon = px_logical(&img, 35, 35);
        assert_eq!(
            [icon[0], icon[1], icon[2], icon[3]],
            [255, 0, 0, 255],
            "an icon pixel: AND with 0 clears the backdrop whatever it was, \
             then XOR with the colour leaves exactly the colour: {icon:?}"
        );
        let kept = px_logical(&img, 25, 25);
        assert_eq!(
            kept[3], 0,
            "a pixel the mask keeps and the colour leaves black is an identity \
             on the backdrop, so it must stay transparent: {kept:?}"
        );
    }

    #[test]
    fn a_pixel_whose_result_depends_on_an_unknown_backdrop_is_left_unpainted() {
        // The same pair, but the colour image breaks the idiom's
        // contract: at the pixel the mask KEEPS, the colour is blue, so
        // the final value is `backdrop ^ blue` -- a function of a
        // backdrop this canvas does not have. Painting any particular
        // colour there would be a guess; the pixel stays unpainted, which
        // is the rule SRCAND/SRCPAINT already follow on bare canvas.
        let mask = pack_dib_1bpp(4, 4, [0, 0, 0], [255, 255, 255], &[(0, 0)]);
        let color = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [255, 0, 0], [0, 0, 255]);
        let img = blit_probe(false, &[(ROP_SRCAND, &mask), (ROP_SRCINVERT, &color)]);
        assert_eq!(
            px_logical(&img, 25, 25)[3],
            0,
            "XOR with a nonzero source over an unknown backdrop must not be guessed"
        );
        let icon = px_logical(&img, 35, 35);
        assert_eq!(
            [icon[0], icon[1], icon[2], icon[3]],
            [255, 0, 0, 255],
            "the rest of the icon is still decided: {icon:?}"
        );
    }

    #[test]
    fn and_and_or_on_bare_canvas_paint_exactly_when_the_result_ignores_the_backdrop() {
        // `D & 0 = 0` and `D | 1 = 1` for ANY `D`, so a source of all
        // zero bits under SRCAND, or all one bits under SRCPAINT, has a
        // determined result on a canvas with no backdrop. The opposite
        // source (all ones under AND, all zeros under OR) is an identity,
        // so the canvas is left as it was. Anything in between mixes the
        // two per channel and is a function of the backdrop.
        let black = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [0, 0, 0], [0, 0, 0]);
        let white = pack_dib(
            4,
            4,
            DIB_BITCOUNT_24,
            DIB_BI_RGB,
            [255, 255, 255],
            [255, 255, 255],
        );
        let mixed = pack_dib(
            4,
            4,
            DIB_BITCOUNT_24,
            DIB_BI_RGB,
            [255, 0, 255],
            [255, 0, 255],
        );
        for (name, rop, dib, want) in [
            ("SRCAND with black", ROP_SRCAND, &black, Some([0u8, 0, 0])),
            (
                "SRCPAINT with white",
                ROP_SRCPAINT,
                &white,
                Some([255, 255, 255]),
            ),
            ("SRCAND with white", ROP_SRCAND, &white, None),
            ("SRCPAINT with black", ROP_SRCPAINT, &black, None),
            ("SRCAND with a mixed colour", ROP_SRCAND, &mixed, None),
            ("SRCPAINT with a mixed colour", ROP_SRCPAINT, &mixed, None),
            ("SRCINVERT with black", ROP_SRCINVERT, &black, None),
            ("SRCINVERT with white", ROP_SRCINVERT, &white, None),
        ] {
            let img = blit_probe(false, &[(rop, dib)]);
            let got = px_logical(&img, 35, 35);
            match want {
                Some(rgb) => assert_eq!(
                    [got[0], got[1], got[2], got[3]],
                    [rgb[0], rgb[1], rgb[2], 255],
                    "{name} has a backdrop-independent result and must paint it: {got:?}"
                ),
                None => assert_eq!(
                    got[3], 0,
                    "{name} is an identity or backdrop-dependent and must leave the canvas unpainted: {got:?}"
                ),
            }
        }
    }

    #[test]
    fn a_ternary_op_over_a_partly_covered_edge_pixel_still_decides_what_the_backdrop_cannot_change()
    {
        // An anti-aliased vector edge leaves alpha strictly between 0 and
        // 255, which is not "painted" (the backdrop under the uncovered
        // part is unknown) and not "unpainted" either. SRCAND with black
        // is still determined there -- `D & 0 = 0` -- so the pixel
        // becomes opaque black rather than keeping a half-covered fill.
        // This pins the boundary: only alpha 255 takes the real op.
        let black = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [0, 0, 0], [0, 0, 0]);
        let render = |with_blit: bool| {
            let mut recs = vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
                record(0x02FC, &pack_brush(0, [200, 100, 50], 0)),
                record(0x012D, &(0u16).to_le_bytes()),
                // No outline: a hairline would add opaque pixels of its own.
                record(0x02FA, &pack_pen(5, 0, [0, 0, 0])), // PS_NULL -> slot 1
                record(0x012D, &(1u16).to_le_bytes()),
                // A diagonal triangle: its hypotenuse crosses pixels, and
                // the fill is anti-aliased, so those pixels have
                // 0 < alpha < 255.
                record(0x0324, &{
                    let mut v = Vec::new();
                    v.extend_from_slice(&3u16.to_le_bytes());
                    for (x, y) in [(20i16, 20i16), (60, 20), (20, 60)] {
                        v.extend_from_slice(&x.to_le_bytes());
                        v.extend_from_slice(&y.to_le_bytes());
                    }
                    v
                }),
            ];
            if with_blit {
                recs.push(record(
                    0x0B41,
                    &pack_dibstretchblt(ROP_SRCAND, 4, 4, 0, 0, 40, 40, 20, 20, &black),
                ));
            }
            recs.push(record(0x0000, &[]));
            decode_wmf(&wrap(&recs, 2), &NoFaces).expect("a fill then a blit decodes")
        };
        // The precondition, measured rather than assumed: without the
        // blit this fill really does leave partly covered pixels.
        let before = render(false);
        let partial = (0..before.height)
            .flat_map(|y| (0..before.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let a = px(&before, x, y)[3];
                a != 0 && a != 255
            })
            .count();
        assert!(
            partial > 20,
            "the fill must leave partly covered edge pixels: {partial}"
        );
        let img = render(true);
        // Every pixel inside the blit square that any record painted must
        // now be opaque black or untouched-transparent -- never the
        // un-ANDed fill colour, and never a translucent blend.
        let mut checked = 0usize;
        for y in (img.height * 20 / 100)..(img.height * 60 / 100) {
            for x in (img.width * 20 / 100)..(img.width * 60 / 100) {
                let p = px(&img, x, y);
                if p[3] != 0 {
                    checked += 1;
                    assert_eq!(
                        [p[0], p[1], p[2], p[3]],
                        [0, 0, 0, 255],
                        "pixel ({x}, {y}) kept some of the fill: {p:?}"
                    );
                }
            }
        }
        assert!(checked > 0, "the probe must have covered painted pixels");
    }

    #[test]
    fn a_one_bit_dib_reads_its_own_color_table_rather_than_assuming_black_and_white() {
        // The mask palette is read from the file, not assumed. Here it
        // is deliberately *not* black/white and deliberately inverted
        // relative to the usual convention (bit 0 -> a bright color,
        // bit 1 -> a dark one), so a decoder that hard-coded either the
        // colors or the polarity paints the wrong pixels.
        let dib = pack_dib_1bpp(2, 2, [200, 100, 50], [7, 8, 9], &[(0, 0)]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCCOPY, 2, 2, 0, 0, 80, 80, 10, 10, &dib),
            ),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 0), &NoFaces).expect("a 1bpp SRCCOPY must decode");
        let s = f64::from(img.width) / 100.0;
        let at = |lx: f64, ly: f64| px(&img, (lx * s) as u32, (ly * s) as u32);
        let set = at(30.0, 30.0);
        assert_eq!(
            [set[0], set[1], set[2]],
            [7, 8, 9],
            "the 1 bit must resolve to the SECOND color-table entry: {set:?}"
        );
        let clear = at(70.0, 70.0);
        assert_eq!(
            [clear[0], clear[1], clear[2]],
            [200, 100, 50],
            "the 0 bit must resolve to the FIRST color-table entry: {clear:?}"
        );
    }

    #[test]
    fn a_control_preview_paints_its_label() {
        // The label, painted -- not skipped. `AhemFaces` hands back a
        // font whose every glyph is a solid full-em box, so "the label
        // painted, inside its own declared rectangle" is a pixel probe.
        let img = decode_wmf(&build_control_preview_wmf([200, 200, 200]), &AhemFaces)
            .expect("a control preview with a resolvable face must decode");
        let sx = f64::from(img.width) / 203.0;
        let sy = f64::from(img.height) / 54.0;
        // The text color (240,240,240) over the (200,200,200) background:
        // a solid Ahem box inside the label's own cell must read as the
        // text color, not the background.
        let inside = px(&img, (25.0 * sx) as u32, (30.0 * sy) as u32);
        assert_eq!(
            [inside[0], inside[1], inside[2]],
            [240, 240, 240],
            "the label must paint inside its own rectangle: {inside:?}"
        );
        // Left of the record's own X (18) is the checkbox's own strip and
        // must stay background -- proof the pen started where the record
        // said, not at the window origin.
        let before = px(&img, (16.5 * sx) as u32, (30.0 * sy) as u32);
        assert_eq!(
            [before[0], before[1], before[2]],
            [200, 200, 200],
            "nothing may paint left of the record's own X: {before:?}"
        );
        // `ETO_CLIPPED` is honored: past the rectangle's own right edge
        // (200) the label must be clipped away even though nine glyphs at
        // an 11-unit advance would otherwise still be running.
        let past = px(&img, (201.5 * sx) as u32, (30.0 * sy) as u32);
        assert_eq!(
            [past[0], past[1], past[2]],
            [200, 200, 200],
            "text must be clipped to its own ETO_CLIPPED rectangle: {past:?}"
        );
    }

    #[test]
    fn a_label_whose_face_cannot_be_resolved_declines_the_whole_file() {
        // The all-or-nothing contract, at the one place a caller can
        // influence it. `NoFaces` resolves nothing, so there is no way to
        // paint the label -- and painting the background alone would be a
        // partial canvas presented as a complete one.
        assert!(
            decode_wmf(&build_control_preview_wmf([200, 200, 200]), &NoFaces).is_none(),
            "an unresolvable face must decline the file, not silently drop the label"
        );
    }

    #[test]
    fn exttextout_declines_every_form_it_cannot_paint_faithfully() {
        // Each entry below is a real, legal `META_EXTTEXTOUT` or
        // `LOGFONT` form whose ink this module cannot reproduce. Every
        // one declines the whole file rather than painting the
        // background and quietly dropping the text, which is what the
        // module's own all-or-nothing contract requires now that the
        // record is implemented at all.
        let base_rect = Some([10i16, 10, 90, 32]);
        //
        // A `TA_TOP` record with no Rectangle used to be the first case
        // here. It is no longer refused -- it takes GDI's own `TA_TOP`
        // definition instead, see `paint_ext_text` -- and is pinned by
        // `top_aligned_text_without_a_rectangle_hangs_from_its_own_y`.
        let cases: Vec<(&str, Vec<Vec<u8>>)> = vec![
            (
                "ETO_OPAQUE (fill the rectangle first -- a different record)",
                vec![
                    record(0x02FB, &pack_font("Arial")),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout(10, 10, "hi", ETO_OPAQUE, base_rect, Some(8)),
                    ),
                ],
            ),
            // "No Dx advance array" and "a non-ASCII byte" used to be the
            // second and third entries here. Neither is refused any more:
            // a Dx-less record walks the face's own advances, and a byte
            // `0xA0..=0xFF` under a Western charset is read as Latin-1 --
            // pinned by `text_without_a_dx_array_advances_by_the_faces_own_
            // widths` and `bytes_above_ascii_read_as_windows_1252_under_
            // ansi_and_default_charsets`. What stays refused is in the
            // entries below and in `the_latin1_reading_is_only_the_range_
            // every_western_code_page_agrees_on`.
            (
                "a Dx array shorter than the string",
                vec![
                    record(0x02FB, &pack_font("Arial")),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(0x0A32, &{
                        let mut r = pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8));
                        r.truncate(r.len() - 2);
                        r
                    }),
                ],
            ),
            (
                "a byte in 0x80..=0x9F, where Windows-1252 and Latin-1 disagree",
                vec![
                    record(0x02FB, &pack_font("Arial")),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout_bytes(10, 10, b"h\x85", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
            (
                "a high byte under a double-byte charset (GB2312), whose table this module lacks",
                vec![
                    record(0x02FB, &pack_font_charset("Arial", -19, 134)),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout_bytes(10, 10, b"h\xD0", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
            (
                "no font ever selected (GDI would use SYSTEM_FONT)",
                vec![record(
                    0x0A32,
                    &pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8)),
                )],
            ),
            (
                "a positive LOGFONT.Height (cell height, not an em size)",
                vec![
                    record(0x02FB, &pack_font_full("Arial", 19, 0, 400, 0, 0, 0)),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
            (
                "rotated text (nonzero LOGFONT.Escapement)",
                vec![
                    record(0x02FB, &pack_font_full("Arial", -19, 900, 400, 0, 0, 0)),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
            (
                "an underlined LOGFONT (GDI draws a rule this module does not)",
                vec![
                    record(0x02FB, &pack_font_full("Arial", -19, 0, 400, 0, 1, 0)),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
            (
                "OPAQUE background mode (per-character cell fill)",
                vec![
                    record(0x0102, &(BKMODE_OPAQUE).to_le_bytes()),
                    record(0x02FB, &pack_font("Arial")),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
            (
                "TA_CENTER with an explicit Dx array (only the face's own advances are evidenced)",
                vec![
                    record(0x012E, &(6u16).to_le_bytes()),
                    record(0x02FB, &pack_font("Arial")),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(
                        0x0A32,
                        &pack_exttextout(10, 10, "hi", ETO_CLIPPED, base_rect, Some(8)),
                    ),
                ],
            ),
        ];
        for (name, tail) in cases {
            let mut recs = vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
                record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
                record(0x012E, &(TA_DEFAULT).to_le_bytes()),
            ];
            recs.extend(tail);
            recs.push(record(0x0000, &[]));
            assert!(
                decode_wmf(&wrap(&recs, 1), &AhemFaces).is_none(),
                "{name} must decline the whole file"
            );
        }
    }

    #[test]
    fn a_text_only_metafile_no_longer_needs_a_coverage_gate_to_decline() {
        // Historical note kept deliberately: this file used to be caught
        // by the omitted-ink gate's "something must have been painted
        // underneath" arm. It now decodes on its own merits -- the label
        // really paints -- so the gate that used to be load-bearing here
        // is gone. What must still hold is that the canvas is not empty.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x02FB, &pack_font("Arial")),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0209, &0x0000_00FFu32.to_le_bytes()), // red text
            record(
                0x0A32,
                &pack_exttextout(10, 10, "hello", ETO_CLIPPED, Some([10, 10, 90, 32]), Some(15)),
            ),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 1), &AhemFaces)
            .expect("a text-only metafile whose text can be painted must decode");
        let s = f64::from(img.width) / 100.0;
        let ink = px(&img, (14.0 * s) as u32, (24.0 * s) as u32);
        assert_eq!(
            [ink[0], ink[1], ink[2], ink[3]],
            [255, 0, 0, 255],
            "the text must be the only thing on the canvas, and it must be there: {ink:?}"
        );
        // The same file with no resolvable face has nothing at all to
        // paint, and declines -- the case the coverage arm used to catch.
        assert!(
            decode_wmf(&wrap(&recs, 1), &NoFaces).is_none(),
            "text that cannot be painted must decline, not decode to an empty canvas"
        );
    }

    #[test]
    fn dibbitblt_declines_a_raster_op_whose_field_layout_would_differ() {
        // Only SRCCOPY is recognized, and that is load-bearing rather
        // than merely conservative: a raster op with no source operand
        // carries an extra `Reserved` WORD, which would shift both the
        // destination rectangle and the DIB itself. Reading them at the
        // wrong offset would blit whatever bytes happened to sit there.
        let dib = pack_dib(8, 8, DIB_BITCOUNT_24, DIB_BI_RGB, [1, 2, 3], [4, 5, 6]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [255, 255, 255], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x0940, &pack_dibbitblt(0x0000_0042, 8, 8, 0, 0, &dib)), // BLACKNESS: no source
            record(0x0000, &[]),
        ];
        assert!(
            decode_wmf(&wrap(&recs, 1), &NoFaces).is_none(),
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
        assert!(decode_wmf(&wrap(&recs, 0), &NoFaces).is_none());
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
                decode_wmf(&wrap(&recs, 0), &NoFaces).is_none(),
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
            let _ = decode_wmf(&m, &AhemFaces);
        }
    }

    /// The real `lo_sd_activex_picture` preview shape: a filled button
    /// face, then the AND-mask/OR-image icon pair, then a stretched
    /// `SRCCOPY` -- every field the `META_DIBSTRETCHBLT` and
    /// `META_SETSTRETCHBLTMODE` arms read.
    ///
    /// The window is deliberately a thin `200x12` rather than the square
    /// `100x100` the other tests use. [`canvas_dims`] scales the long
    /// side to [`MAX_CANVAS_SIDE`], so a square window costs a full
    /// [`MAX_CANVAS_SIDE`]-squared pixmap allocated, cleared and blitted
    /// on *every* mutation that still decodes -- which in an unoptimized
    /// test build dominates the run and buys nothing, since what this
    /// fuzz exercises is the parsing and bounds-checking branches, not
    /// rasterizer throughput. The thin window keeps every one of those
    /// branches reachable at ~1/16th the pixel cost.
    fn build_stretch_blit_wmf() -> Vec<u8> {
        let mask = pack_dib_1bpp(4, 4, [0, 0, 0], [255, 255, 255], &[(0, 0), (3, 3)]);
        let color = pack_dib(4, 4, DIB_BITCOUNT_24, DIB_BI_RGB, [255, 0, 0], [0, 0, 255]);
        let recs = vec![
            record(0x0103, &(8u16).to_le_bytes()),
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(12, 200)), // (Y, X)
            record(0x001E, &[]),
            record(0x02FC, &pack_brush(0, [0xF0, 0xF0, 0xF0], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 12, 200, 0, 0)),
            record(0x0107, &(3u16).to_le_bytes()),
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCAND, 4, 4, 0, 0, 8, 8, 2, 4, &mask),
            ),
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCPAINT, 4, 4, 0, 0, 8, 8, 2, 4, &color),
            ),
            record(
                0x0B41,
                &pack_dibstretchblt(ROP_SRCCOPY, 4, 4, 0, 0, 6, 20, 3, 40, &color),
            ),
            record(0x0107, &(1u16).to_le_bytes()),
            record(0x0127, &(-1i16).to_le_bytes()),
            record(0x0000, &[]),
        ];
        wrap(&recs, 1)
    }

    #[test]
    fn no_mutation_of_a_stretch_blit_preview_can_panic_the_decoder() {
        // `no_mutation_of_a_control_preview_can_panic_the_decoder` above
        // seeds from `build_control_preview_wmf`, which contains no
        // `META_DIBSTRETCHBLT` at all -- so it never reaches the arm
        // added for `lo_sd_activex_picture`, nor `read_dib`'s color
        // table, nor `blit_dib_rop`'s index arithmetic. This is the same
        // fuzz over a seed that does.
        //
        // What it is actually protecting: the stretch arm reads nine
        // fixed fields and then a DIB whose own declared width, height,
        // bit depth and `biClrUsed` all steer later indexing, and
        // `blit_dib_rop` then walks a destination rectangle derived from
        // file-supplied coordinates while sampling a source position
        // derived from file-supplied dimensions. Corrupting those bytes
        // is exactly how a real hostile preview would try to walk this
        // out of bounds. Malformed input must degrade to "paint
        // nothing", never to a panic.
        //
        // Deterministic (fixed xorshift, no `rand` dependency) so a
        // failure is reproducible rather than a flake.
        let base = build_stretch_blit_wmf();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..2000 {
            let mut m = base.clone();
            for _ in 0..(1 + next() as usize % 8) {
                let i = next() as usize % m.len();
                m[i] = (next() % 256) as u8;
            }
            if next() % 3 == 0 {
                let keep = next() as usize % m.len();
                m.truncate(keep);
            }
            // Must return, either way -- the assertion is simply that
            // this call does not unwind.
            let _ = decode_wmf(&m, &AhemFaces);
        }
    }

    #[test]
    fn every_control_preview_in_the_real_fixture_shape_is_deterministic() {
        let wmf = build_control_preview_wmf([51, 153, 255]);
        let a = decode_wmf(&wmf, &AhemFaces).unwrap();
        let b = decode_wmf(&wmf, &AhemFaces).unwrap();
        assert_eq!(a.premultiplied_rgba, b.premultiplied_rgba);
        assert_eq!((a.width, a.height), (b.width, b.height));
    }

    // ---- poi_45541_Footer slide 8's own record shapes ----------------

    /// An 8bpp paletted `BITMAPINFOHEADER` DIB. `colors_used` is written
    /// as declared rather than derived, so a test can hand it a *short*
    /// table and prove the per-pixel index bound is real.
    fn pack_dib_8bpp(w: i32, h: i32, palette: &[[u8; 3]], colors_used: u32, indices: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes());
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&h.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8u16.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&colors_used.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        for c in palette {
            v.extend_from_slice(&[c[2], c[1], c[0], 0]); // RGBQUAD: B,G,R,pad
        }
        let width = w.unsigned_abs() as usize;
        let height = h.unsigned_abs() as usize;
        let stride = (width + 3) & !3usize;
        for row in 0..height {
            // Bottom-up, exactly like `pack_dib`.
            let src = height - 1 - row;
            for x in 0..width {
                v.push(indices[src * width + x]);
            }
            v.resize(v.len() + (stride - width), 0);
        }
        v
    }

    /// `META_STRETCHDIB`: RasterOperation(u32), **ColorUsage(u16)**, then
    /// META_DIBSTRETCHBLT's own nine fields, then the DIB.
    #[allow(clippy::too_many_arguments)]
    fn pack_stretchdib(
        rop: u32,
        color_usage: u16,
        src_h: i16,
        src_w: i16,
        y_src: i16,
        x_src: i16,
        dest_h: i16,
        dest_w: i16,
        y_dest: i16,
        x_dest: i16,
        dib: &[u8],
    ) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&rop.to_le_bytes());
        v.extend_from_slice(&color_usage.to_le_bytes());
        for n in [src_h, src_w, y_src, x_src, dest_h, dest_w, y_dest, x_dest] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(dib);
        v
    }

    /// `META_DIBCREATEPATTERNBRUSH`: Style(u16), ColorUsage(u16), DIB.
    fn pack_dib_pattern_brush(style: u16, color_usage: u16, dib: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&style.to_le_bytes());
        v.extend_from_slice(&color_usage.to_le_bytes());
        v.extend_from_slice(dib);
        v
    }

    /// The 8x8 1bpp black/white checkerboard `poi_45541_Footer`'s preview
    /// really carries: palette entry 0 white, entry 1 black, rows
    /// alternating `0x55`/`0xAA`.
    fn checkerboard_tile() -> Vec<u8> {
        let ones: Vec<(i32, i32)> = (0..8)
            .flat_map(|y| (0..8).map(move |x| (x, y)))
            .filter(|(x, y)| (x + y) % 2 == 1)
            .collect();
        pack_dib_1bpp(8, 8, [255, 255, 255], [0, 0, 0], &ones)
    }

    #[test]
    fn stretch_dib_paints_an_8bpp_paletted_bitmap() {
        // A 2x2 image: index 1 everywhere except the top-left, which is
        // index 0 -- so this proves the palette lookup AND the bottom-up
        // row order together.
        let dib = pack_dib_8bpp(
            2,
            2,
            &[[255, 0, 0], [0, 0, 255]],
            2,
            &[0, 1, 1, 1],
        );
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0F43,
                &pack_stretchdib(ROP_SRCCOPY, 0, 2, 2, 0, 0, 100, 100, 0, 0, &dib),
            ),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 1), &NoFaces).expect("an 8bpp STRETCHDIB must decode");
        let q = img.width / 4;
        let top_left = px(&img, q, q);
        let bottom_right = px(&img, img.width - q, img.height - q);
        assert_eq!(top_left[3], 255);
        assert!(
            top_left[0] > 200 && top_left[2] < 60,
            "image top-left must be palette entry 0 (red): {top_left:?}"
        );
        assert!(
            bottom_right[2] > 200 && bottom_right[0] < 60,
            "elsewhere must be palette entry 1 (blue): {bottom_right:?}"
        );
    }

    #[test]
    fn stretch_dib_declines_dib_pal_colors() {
        // ColorUsage 1 (DIB_PAL_COLORS) makes each table entry an index
        // into the playback device's palette, which this module has not
        // got. Reading those as literal colors would paint confidently
        // wrong pixels, so the file must decline.
        let dib = pack_dib_8bpp(2, 2, &[[255, 0, 0], [0, 0, 255]], 2, &[0, 1, 1, 1]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0F43,
                &pack_stretchdib(ROP_SRCCOPY, 1, 2, 2, 0, 0, 100, 100, 0, 0, &dib),
            ),
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 1), &NoFaces), None);
    }

    #[test]
    fn an_eight_bit_dib_declines_an_index_past_its_own_color_table() {
        // Two declared entries, but a pixel naming index 7. Resolving
        // that to whatever sat in the array would paint a fabricated
        // color; it must decline instead. This is the bounds check that
        // makes 8bpp safe on adversarial input.
        let dib = pack_dib_8bpp(2, 2, &[[255, 0, 0], [0, 0, 255]], 2, &[0, 1, 7, 1]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(
                0x0F43,
                &pack_stretchdib(ROP_SRCCOPY, 0, 2, 2, 0, 0, 100, 100, 0, 0, &dib),
            ),
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 1), &NoFaces), None);
    }

    /// `TA_BASELINE` text with **no `Rectangle`** -- the shape all 136 of
    /// `poi_45541_Footer` slide 8's text records take, and the one the
    /// arm used to refuse outright for want of a cell to derive a
    /// baseline from.
    fn baseline_text_wmf(align: u16, opts: u16, rect: Option<[i16; 4]>) -> Vec<u8> {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x012E, &align.to_le_bytes()),
            record(0x02FB, &pack_font_full("Arial", -20, 0, 400, 0, 0, 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0209, &0x0000_0000u32.to_le_bytes()),
            record(0x0A32, &pack_exttextout(50, 10, "AA", opts, rect, Some(20))),
            record(0x0000, &[]),
        ];
        wrap(&recs, 1)
    }

    #[test]
    fn baseline_aligned_text_without_a_rectangle_paints_on_the_records_own_y() {
        let img = decode_wmf(&baseline_text_wmf(TA_BASELINE, 0, None), &AhemFaces)
            .expect("TA_BASELINE text needs no Rectangle");
        // Ahem's glyphs are solid full-em boxes sitting on the baseline,
        // so ink must appear just ABOVE logical y=50 and not below it.
        let above = px(&img, img.width * 15 / 100, img.height * 45 / 100);
        let below = px(&img, img.width * 15 / 100, img.height * 60 / 100);
        assert_eq!(above[3], 255, "glyph ink must sit above the baseline");
        assert_eq!(below[3], 0, "nothing may paint well below the baseline");
    }

    #[test]
    fn top_aligned_text_without_a_rectangle_hangs_from_its_own_y() {
        // TA_TOP with no Rectangle: GDI's own definition puts the record's
        // Y at the top of the cell, so the baseline is one ascent below
        // it. Ahem is ascent 0.8 / descent 0.2 of a full-em box, so a
        // 20-unit em at Y=50 inks exactly logical 50..70 -- where the
        // TA_BASELINE reading of the same record would ink 34..54.
        let img = decode_wmf(&baseline_text_wmf(TA_DEFAULT, 0, None), &AhemFaces)
            .expect("TA_TOP text with no Rectangle now paints");
        let x = img.width * 15 / 100;
        assert_eq!(px(&img, x, img.height * 45 / 100)[3], 0, "nothing above the cell top");
        assert_eq!(px(&img, x, img.height * 55 / 100)[3], 255, "ink just below Y");
        assert_eq!(px(&img, x, img.height * 68 / 100)[3], 255, "ink down to the descent");
        assert_eq!(px(&img, x, img.height * 72 / 100)[3], 0, "nothing below the cell");
    }

    /// One `META_EXTTEXTOUT` on a 100x100 window in an Ahem `LOGFONT` of
    /// em 20 and the given `CharSet` -- so one advance is 20 logical units
    /// and a `TA_TOP` cell at `Y` inks `Y .. Y + 20` (Ahem's ascent is
    /// 0.8 em, its descent 0.2). The string is raw **bytes**, which is what
    /// the record really carries.
    #[allow(clippy::too_many_arguments)]
    fn text_record_wmf(
        align: u16,
        charset: u8,
        bytes: &[u8],
        x: i16,
        y: i16,
        opts: u16,
        rect: Option<[i16; 4]>,
        dx: Option<i16>,
    ) -> Vec<u8> {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x012E, &align.to_le_bytes()),
            record(0x02FB, &pack_font_charset("Arial", -20, charset)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0209, &0x0000_0000u32.to_le_bytes()),
            record(0x0A32, &pack_exttextout_bytes(y, x, bytes, opts, rect, dx)),
            record(0x0000, &[]),
        ];
        wrap(&recs, 1)
    }

    /// Whether logical `(lx, ly)` of a 100x100 window carries glyph ink.
    fn inked(img: &ImagePaint, lx: u32, ly: u32) -> bool {
        px_logical(img, lx, ly)[3] == 255
    }

    #[test]
    fn text_without_a_dx_array_advances_by_the_faces_own_widths() {
        // `poi_bug64693` and `poi_bug62513` (13 records) carry NO `Dx`
        // array -- MS-WMF makes it optional -- so there is no file-stated
        // advance to walk. GDI then advances by the font's own character
        // widths, and this module now does the same, per glyph, with no
        // kerning (GDI applies none here). Ahem's glyphs are all one em
        // wide, so "AA" at em 20 starting at X=20 inks 20..60.
        let img = decode_wmf(
            &text_record_wmf(TA_DEFAULT, 0, b"AA", 20, 10, 0, None, None),
            &AhemFaces,
        )
        .expect("a Dx-less record paints with the face's own advances");
        assert!(inked(&img, 25, 20), "first glyph (20..40)");
        assert!(
            inked(&img, 45, 20),
            "second glyph (40..60) -- the advance is one em"
        );
        assert!(!inked(&img, 65, 20), "nothing past the second glyph");
        assert!(!inked(&img, 15, 20), "nothing before the pen start");
    }

    #[test]
    fn a_dx_array_that_is_present_still_wins_over_the_faces_widths() {
        // The same "AA", but the file states a 30-unit advance. The
        // second glyph must land at 50..70, not at the face's own 40..60:
        // x=45 is inside the gap between 40 (end of the first glyph) and
        // 50.
        let img = decode_wmf(
            &text_record_wmf(TA_DEFAULT, 0, b"AA", 20, 10, 0, None, Some(30)),
            &AhemFaces,
        )
        .expect("an explicit Dx decodes as it always did");
        assert!(inked(&img, 25, 20), "first glyph (20..40)");
        assert!(
            !inked(&img, 45, 20),
            "the file's 30-unit advance leaves a gap here"
        );
        assert!(inked(&img, 55, 20), "second glyph (50..70)");
    }

    #[test]
    fn a_partial_dx_array_declines() {
        // MS-WMF: when present the array holds one value per character.
        // Two of three is a malformed record, not "advance the rest
        // naturally".
        let mut rec = pack_exttextout_bytes(10, 20, b"AAA", 0, None, Some(20));
        rec.truncate(rec.len() - 2);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x02FB, &pack_font("Arial")),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0A32, &rec),
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 1), &AhemFaces), None);
    }

    #[test]
    fn a_centered_run_is_centered_on_the_records_x() {
        // `TA_CENTER` (6) puts the record's X at the middle of the text
        // cell, so a run's pen starts half its extent to the left of X.
        // Four one-em glyphs at em 20 are 80 wide: centred on X=50 they
        // ink 10..90, where the left-aligned reading would ink 50..130.
        let img = decode_wmf(
            &text_record_wmf(6, 0, b"AAAA", 50, 10, 0, None, None),
            &AhemFaces,
        )
        .expect("TA_CENTER text with the face's own advances decodes");
        assert!(!inked(&img, 8, 20), "nothing left of the centred extent");
        assert!(inked(&img, 12, 20), "ink starts at X - extent / 2");
        assert!(inked(&img, 88, 20), "ink runs to X + extent / 2");
        assert!(!inked(&img, 92, 20), "nothing right of the centred extent");
    }

    #[test]
    fn a_centered_run_takes_the_baseline_alignment_independently() {
        // The vertical and horizontal reference points are independent
        // bits of the one alignment word: TA_CENTER | TA_BASELINE centres
        // on X and puts the baseline ON Y. Ahem inks 0.8 em above the
        // baseline: at Y=50, em 20 that is 34..54.
        let img = decode_wmf(
            &text_record_wmf(6 | TA_BASELINE, 0, b"AA", 50, 50, 0, None, None),
            &AhemFaces,
        )
        .expect("TA_CENTER | TA_BASELINE decodes");
        assert!(inked(&img, 35, 40), "centred two-glyph extent is 30..70");
        assert!(inked(&img, 65, 40));
        assert!(!inked(&img, 25, 40), "left of the extent");
        assert!(inked(&img, 50, 36), "ink reaches 0.8 em above the baseline");
        assert!(!inked(&img, 50, 58), "and stops just below it");
    }

    #[test]
    fn horizontal_alignment_forms_without_corpus_evidence_still_decline() {
        // TA_CENTER is evidenced only with the face's own advances (all 13
        // corpus records). The extent GDI centres on when the file states
        // its OWN advances has no record to be measured against, and
        // TA_RIGHT occurs nowhere; both stay refused, as does TA_UPDATECP
        // (the record's X is then not where the text goes).
        for (name, align, dx) in [
            ("TA_CENTER with an explicit Dx array", 6u16, Some(20i16)),
            ("TA_RIGHT", 2, None),
            ("TA_RIGHT with an explicit Dx array", 2, Some(20)),
            ("TA_UPDATECP", 1, None),
            ("TA_CENTER | TA_UPDATECP", 7, None),
        ] {
            assert_eq!(
                decode_wmf(
                    &text_record_wmf(align, 0, b"AA", 50, 10, 0, None, dx),
                    &AhemFaces
                ),
                None,
                "{name} must decline"
            );
        }
    }

    #[test]
    fn bytes_above_ascii_read_as_windows_1252_under_ansi_and_default_charsets() {
        // `poi_bug64693`'s label is twelve GBK bytes ("新建文本文档")
        // in a LOGFONT whose CharSet is DEFAULT_CHARSET (1). PowerPoint,
        // on the Western host that produced the ground truth, painted
        // them as Windows-1252 text -- the mojibake `ÐÂ½¨ÎÄ±¾ÎÄµµ` -- not
        // as Chinese. From 0xA0 up Windows-1252 IS Latin-1, so a byte is
        // the Unicode scalar of the same value. Ahem maps all of
        // 0xA0..=0xFF, and "three glyphs, one em each" proves the three
        // bytes were taken as three characters.
        for charset in [0u8, 1] {
            let img = decode_wmf(
                &text_record_wmf(
                    TA_DEFAULT,
                    charset,
                    &[0xD0, 0xC2, 0xB5],
                    20,
                    10,
                    0,
                    None,
                    None,
                ),
                &AhemFaces,
            )
            .unwrap_or_else(|| panic!("charset {charset} high bytes must decode"));
            assert!(inked(&img, 25, 20), "charset {charset}: first byte");
            assert!(inked(&img, 45, 20), "charset {charset}: second byte");
            assert!(
                inked(&img, 65, 20),
                "charset {charset}: third byte (60..80)"
            );
            assert!(
                !inked(&img, 85, 20),
                "charset {charset}: exactly three characters"
            );
        }
    }

    #[test]
    fn the_latin1_reading_is_only_the_range_every_western_code_page_agrees_on() {
        // Everything outside "0x20..0x7F, plus 0xA0..=0xFF under a Western
        // charset" still declines, because each needs a table this module
        // does not carry or a font the caller cannot resolve:
        //  * 0x80..=0x9F are Windows-1252 punctuation (but C1 controls in
        //    Latin-1), where the two readings differ;
        //  * a double-byte or Cyrillic/Greek/... charset gives the same
        //    bytes a different meaning entirely;
        //  * SYMBOL_CHARSET bytes index the face's own glyph table.
        for (name, charset, byte) in [
            ("0x80 under ANSI", 0u8, 0x80u8),
            ("0x85 (cp1252 ellipsis) under ANSI", 0, 0x85),
            ("0x9F under DEFAULT", 1, 0x9F),
            ("0x7F (DEL) under ANSI", 0, 0x7F),
            ("0x1F (a control) under ANSI", 0, 0x1F),
            ("a high byte under GB2312_CHARSET", 134, 0xD0),
            ("a high byte under SHIFTJIS_CHARSET", 128, 0xD0),
            ("a high byte under RUSSIAN_CHARSET", 204, 0xD0),
            ("a high byte under SYMBOL_CHARSET", 2, 0xD0),
        ] {
            assert_eq!(
                decode_wmf(
                    &text_record_wmf(TA_DEFAULT, charset, &[byte], 20, 10, 0, None, Some(20)),
                    &AhemFaces
                ),
                None,
                "{name} must decline the whole file"
            );
        }
        // The boundary itself decodes: 0xA0 is the first Latin-1 scalar.
        assert!(decode_wmf(
            &text_record_wmf(TA_DEFAULT, 0, &[0xA0], 20, 10, 0, None, Some(20)),
            &AhemFaces
        )
        .is_some());
        assert!(decode_wmf(
            &text_record_wmf(TA_DEFAULT, 0, &[0xFF], 20, 10, 0, None, Some(20)),
            &AhemFaces
        )
        .is_some());
    }

    #[test]
    fn a_clip_rectangle_that_is_not_the_text_cell_does_not_place_the_baseline() {
        // The baseline rule splits the record's Rectangle by the face's
        // ascent:descent ratio ONLY because, in every control preview,
        // that Rectangle IS the text cell (its top equals the record's Y).
        // `poi_bug64693`'s Rectangle is the whole 120x104 window with Y=44
        // -- a pure clip -- and splitting it put the label 36 units too
        // low. When Top != Y the Rectangle is a clip only, and TA_TOP
        // takes GDI's own definition: Y is the top of the cell, the
        // baseline one ascent below it.
        //
        // Ahem, em 20, Y=40: baseline 56, ink 40..60. The cell-split
        // reading of a 0..100 rectangle would put the baseline at 80.
        let img = decode_wmf(
            &text_record_wmf(
                TA_DEFAULT,
                0,
                b"A",
                20,
                40,
                ETO_CLIPPED,
                Some([0, 0, 100, 100]),
                Some(20),
            ),
            &AhemFaces,
        )
        .expect("a clip rectangle that is not the cell decodes");
        assert!(!inked(&img, 30, 35), "nothing above the cell top");
        assert!(inked(&img, 30, 45), "ink just below Y");
        assert!(inked(&img, 30, 58), "ink down to the descent");
        assert!(!inked(&img, 30, 63), "nothing below the cell");
    }

    #[test]
    fn a_rectangle_whose_top_is_the_records_y_is_still_the_text_cell() {
        // The unchanged half of the rule, which every control preview
        // depends on: Top == Y means the Rectangle IS the cell, and the
        // baseline is its top plus its height times ascent/(ascent +
        // descent). A 30-unit cell at Y=40 puts Ahem's 0.8 split at 64, so
        // ink spans 48..68 -- where the Y + ascent reading (baseline 56,
        // ink 40..60) would have y=44 inked and y=64 empty.
        let img = decode_wmf(
            &text_record_wmf(
                TA_DEFAULT,
                0,
                b"A",
                20,
                40,
                ETO_CLIPPED,
                Some([20, 40, 80, 70]),
                Some(20),
            ),
            &AhemFaces,
        )
        .expect("a cell rectangle decodes");
        assert!(!inked(&img, 30, 44), "above the split cell's ink");
        assert!(inked(&img, 30, 50), "ink from 48");
        assert!(
            inked(&img, 30, 66),
            "ink to 68 -- past where Y + ascent would stop"
        );
    }

    #[test]
    fn the_canvas_resolves_a_full_slide_ole_frame_at_scale_one() {
        // A `p:oleObj` frame can be the whole slide, and one real fixture
        // is exactly that: `poi_45541_Footer.pptx` slide 8's frame is the
        // full `9144000 x 6858000` EMU page, which this engine's own
        // scale-1 grid puts at 960 x 720 device px. The canvas the
        // metafile is rasterized into has to be at least that, or every
        // edge in it arrives upsampled -- which is what 512 did.
        //
        // 4:3, the aspect of that fixture's own `META_SETWINDOWEXT`.
        let (w, h) = canvas_dims((4000, 3000)).expect("a 4:3 window has a canvas");
        assert!(
            w >= 960 && h >= 720,
            "a 4:3 canvas ({w}x{h}) must cover a full-slide frame's own 960x720"
        );
        // Aspect preserved, so the stretch onto the quad is uniform --
        // and at this constant's own value that stretch is the identity.
        assert_eq!((w, h), (MAX_CANVAS_SIDE, MAX_CANVAS_SIDE * 3 / 4));
        assert_eq!((w, h), (960, 720), "one canvas pixel per device pixel");
    }

    /// A `LOGFONT` whose `CharSet` byte is set -- `pack_font_full` leaves
    /// it at `0` (`ANSI_CHARSET`), so it cannot build the
    /// `SYMBOL_CHARSET` records every real symbol-encoded metafile
    /// writes.
    fn pack_font_charset(face: &str, height: i16, charset: u8) -> Vec<u8> {
        let mut v = Vec::new();
        for n in [height, 0i16, 0, 0, 400i16] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        // Italic, Underline, StrikeOut, CharSet, then the four
        // font-mapper hint bytes.
        v.extend_from_slice(&[0, 0, 0, charset, 0, 0, 0, 0]);
        assert_eq!(v.len(), LOGFONT_FACENAME_OFFSET);
        v.extend_from_slice(face.as_bytes());
        v.push(0);
        if v.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    /// This module's own test vocabulary for [`WmfFaces::symbol_marks`].
    ///
    /// Bytes `0x67` and `0x6E` carry the two em-square marks
    /// `poi_45541_Footer`'s own `Webdings` records really draw -- the
    /// filled square and the filled disc, both spanning `x = 0..2048`
    /// and `y = -410..1638` of the em, the measurements
    /// `xenon_core::fonts::known_symbol_font_metafile_marks` carries for
    /// real.
    ///
    /// Byte `0x72` carries a **deliberately off-em** rectangle that no
    /// glyph could produce: the upper-right quadrant's top half, sitting
    /// entirely above the baseline. `font_test_data::AHEM`'s glyphs are
    /// all the same solid full-em box, so a probe cannot tell a painted
    /// `FilledRect` from a painted Ahem glyph when the two occupy the
    /// same box -- this row is what makes the rectangle arm's own test
    /// discriminating rather than merely descriptive.
    const TEST_SYMBOL_MARKS: SymbolMarks = &[
        (
            0x67,
            SymbolMark::FilledRect {
                x0: 0,
                y0: -410,
                x1: 2048,
                y1: 1638,
            },
        ),
        (
            0x6E,
            SymbolMark::FilledEllipse {
                x0: 0,
                y0: -410,
                x1: 2048,
                y1: 1638,
            },
        ),
        (
            0x72,
            SymbolMark::FilledRect {
                x0: 1024,
                y0: 410,
                x1: 2048,
                y1: 1229,
            },
        ),
    ];

    /// [`AhemFaces`] plus a symbol-mark table for `Webdings` on
    /// `SYMBOL_CHARSET` only -- the same two-question shape
    /// `xenon_core::render::WmfControlFaces` really implements.
    struct MarkFaces;

    impl WmfFaces for MarkFaces {
        fn face(&self, _family: &str, _bold: bool, _italic: bool) -> Option<&'static [u8]> {
            Some(font_test_data::AHEM)
        }

        fn symbol_marks(
            &self,
            family: &str,
            charset: u8,
            _bold: bool,
            _italic: bool,
        ) -> Option<SymbolMarks> {
            (charset == 2 && family.eq_ignore_ascii_case("Webdings")).then_some(TEST_SYMBOL_MARKS)
        }
    }

    /// One `TA_BASELINE` symbol-font character at logical `(50, 50)` on a
    /// 100x100 window, em 40 -- so the mark's own em box is logical
    /// `x = 50..90`, `y = 18.0..58.0`, and its centre is `(70, 38)`.
    fn symbol_mark_wmf(face: &str, charset: u8, s: &str) -> Vec<u8> {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x012E, &TA_BASELINE.to_le_bytes()),
            record(0x02FB, &pack_font_charset(face, -40, charset)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0209, &0x0000_0000u32.to_le_bytes()),
            record(0x0A32, &pack_exttextout(50, 50, s, 0, None, Some(40))),
            record(0x0000, &[]),
        ];
        wrap(&recs, 1)
    }

    /// Probe `img` at a point given in the fixture's own 100x100 logical
    /// window.
    fn px_logical(img: &ImagePaint, lx: u32, ly: u32) -> [u8; 4] {
        px(img, img.width * lx / 100, img.height * ly / 100)
    }

    #[test]
    fn a_symbol_charset_byte_with_a_mark_paints_that_mark_not_its_latin1_letter() {
        // `poi_45541_Footer` slide 8's own defect, reduced: `Webdings`
        // on `SYMBOL_CHARSET`, byte 0x6E. The byte numerically equals
        // 'n', but it indexes Webdings' own glyph table, where it is a
        // disc filling the em square.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 2, "n"), &MarkFaces)
            .expect("a symbol-marked record still decodes");
        // Centre of the em box: inside the disc.
        assert_eq!(
            px_logical(&img, 70, 38)[3],
            255,
            "the disc must ink its own centre"
        );
        // Top-left of the em box: inside the box, outside the disc. An
        // Ahem 'n' -- a solid full-em box -- would ink here, and so
        // would a FilledRect, so this is what proves the ellipse is an
        // ellipse.
        assert_eq!(
            px_logical(&img, 52, 20)[3],
            0,
            "the disc must leave its own bounding box's corner blank"
        );
        // Just outside the em box: nothing, in any reading.
        assert_eq!(px_logical(&img, 95, 38)[3], 0, "nothing past the em box");
    }

    #[test]
    fn a_filled_rect_mark_inks_exactly_its_own_em_box() {
        // Byte 0x72's table row is the off-em rectangle `x = 1024..2048`,
        // `y = 410..1229` of the em -- at em 40 from a pen at (50, 50),
        // logical `x = 70..90`, `y = 26..42`. An Ahem glyph would ink the
        // whole `x = 50..90`, `y = 18..58` box instead, so every probe
        // below tells the two apart.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 2, "r"), &MarkFaces)
            .expect("a symbol-marked record still decodes");
        assert_eq!(px_logical(&img, 80, 34)[3], 255, "the rect's own centre");
        assert_eq!(
            px_logical(&img, 55, 34)[3],
            0,
            "nothing left of the rect's own left edge"
        );
        assert_eq!(
            px_logical(&img, 80, 50)[3],
            0,
            "nothing between the rect's bottom edge and the baseline"
        );
        assert_eq!(
            px_logical(&img, 80, 20)[3],
            0,
            "nothing above the rect's own top edge"
        );
    }

    #[test]
    fn the_legend_swatch_byte_inks_its_whole_em_box() {
        // Byte 0x67, the real legend swatch: the full em box, filled --
        // including the part below the baseline, which is where a mark
        // measured as `y = -410..1638` differs from one measured as
        // `0..2048`.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 2, "g"), &MarkFaces)
            .expect("a symbol-marked record still decodes");
        assert_eq!(px_logical(&img, 70, 38)[3], 255, "centre inked");
        assert_eq!(
            px_logical(&img, 52, 20)[3],
            255,
            "a filled rect inks the corner the disc leaves blank"
        );
        assert_eq!(
            px_logical(&img, 52, 56)[3],
            255,
            "and the part of the box that sits below the baseline"
        );
        assert_eq!(
            px_logical(&img, 52, 62)[3],
            0,
            "but no further below it than the measured -0.2 em"
        );
    }

    #[test]
    fn a_symbol_font_byte_with_no_mark_still_paints_as_a_glyph() {
        // The table is per-byte, not per-face: an unmapped byte in the
        // same `Webdings` `LOGFONT` keeps the pre-existing behavior
        // rather than vanishing. Ahem's 'A' is a solid full-em box, so
        // the bounding box's corner inks -- which the disc's own test
        // above proves is not what a mark does.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 2, "A"), &MarkFaces)
            .expect("an unmapped symbol byte still decodes");
        assert_eq!(
            px_logical(&img, 52, 20)[3],
            255,
            "an unmapped byte is still painted as its own glyph"
        );
    }

    #[test]
    fn a_symbol_named_face_on_a_text_charset_is_taken_at_its_word() {
        // Same face name, `ANSI_CHARSET`: the `LOGFONT` is declaring its
        // bytes to be ordinary characters, and the resolver is asked
        // with the charset so it can say so. Nothing is overridden from
        // the face name alone.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 0, "n"), &MarkFaces)
            .expect("a text-charset record decodes as it always did");
        assert_eq!(
            px_logical(&img, 52, 20)[3],
            255,
            "an ANSI-charset byte stays a glyph, corner and all"
        );
    }

    #[test]
    fn a_run_mixing_marked_and_unmarked_bytes_paints_both() {
        // Two characters, 40 logical units apart: a marked disc at
        // x = 50..90 and an Ahem 'A' box at x = 90..130 (clipped by the
        // window at 100). Each must be painted in its own way in one
        // record.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 2, "nA"), &MarkFaces)
            .expect("a mixed record decodes");
        assert_eq!(px_logical(&img, 70, 38)[3], 255, "the disc painted");
        assert_eq!(
            px_logical(&img, 52, 20)[3],
            0,
            "and it is still a disc, not the glyph's box"
        );
        assert_eq!(
            px_logical(&img, 95, 20)[3],
            255,
            "the unmarked second character painted as a glyph"
        );
    }

    #[test]
    fn a_resolver_with_no_symbol_marks_is_unchanged() {
        // `WmfFaces::symbol_marks` defaults to `None`, so every
        // pre-existing implementor -- including `NoFaces` and this
        // module's own `AhemFaces` -- keeps painting the Latin-1 letter.
        let img = decode_wmf(&symbol_mark_wmf("Webdings", 2, "n"), &AhemFaces)
            .expect("the default resolver decodes as it always did");
        assert_eq!(
            px_logical(&img, 52, 20)[3],
            255,
            "the default `symbol_marks` changes nothing"
        );
    }

    #[test]
    fn horizontal_and_update_cp_text_alignments_still_decline() {
        for align in [
            2u16,               // TA_RIGHT
            6,                  // TA_CENTER
            1,                  // TA_UPDATECP
            TA_BASELINE | 2,    // TA_BASELINE | TA_RIGHT
        ] {
            assert_eq!(
                decode_wmf(&baseline_text_wmf(align, 0, None), &AhemFaces),
                None,
                "alignment {align} moves the point X names and must decline"
            );
        }
    }

    #[test]
    fn rotated_text_runs_up_the_page_rather_than_across_it() {
        // Escapement 900 = 90 degrees counterclockwise, so the advance
        // chain must climb (logical -y) instead of running right (+x).
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x012E, &TA_BASELINE.to_le_bytes()),
            record(0x02FB, &pack_font_rotated("Arial", -8, 900, 400)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0209, &0x0000_0000u32.to_le_bytes()),
            // Five glyphs advancing 10 logical units each from (50, 80).
            record(0x0A32, &pack_exttextout(80, 50, "AAAAA", 0, None, Some(10))),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 1), &AhemFaces).expect("rotated text must decode");
        // Ink must reach well above the start point.
        //
        // **Asked as "how far up the column does ink reach", not as one
        // pixel probe.** The record advances 10 logical units per
        // character but Ahem's box is only 8 tall, so the rotated run is
        // five 8-unit boxes with 2-unit gaps between them, and a single
        // probe at a fixed percentage of the canvas can land in a gap --
        // or exactly on a box edge -- for one canvas size and inside the
        // ink for another. It did: at `40%` of the height this probe sat
        // exactly on the topmost box's own bottom edge, which survived
        // [`MAX_CANVAS_SIDE`] at 512 and 1024 and not at 960. The
        // property the test is about is unchanged and is what is
        // asserted now. `> 100` rather than `== 255`: the rotated glyph
        // edge lands mid-pixel, so even Ahem's solid box is anti-aliased
        // there.
        let col = img.width * 47 / 100;
        let topmost = (0..img.height).find(|&y| px(&img, col, y)[3] > 100);
        assert!(
            topmost.is_some_and(|y| y < img.height * 45 / 100),
            "rotated run must climb the page: topmost ink in the pen's own \
             column was {topmost:?} of {}",
            img.height
        );
        // ...and must NOT run to the right of it, which is where an
        // ignored escapement would have put it.
        let right = px(&img, img.width * 85 / 100, img.height * 79 / 100);
        assert_eq!(right[3], 0, "an ignored escapement would paint here");
    }

    /// A 100x100 window with a solid pen of logical width `pen_w`
    /// (color pure green) and whatever `body` records follow, then EOF.
    fn arc_wmf(pen_w: i16, window_ext: (i16, i16), body: Vec<Vec<u8>>) -> Vec<u8> {
        let mut recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(window_ext.1, window_ext.0)),
            record(0x02FA, &pack_pen(PS_SOLID, pen_w, [0, 200, 0])),
            record(0x012D, &(0u16).to_le_bytes()),
        ];
        recs.extend(body);
        recs.push(record(0x0000, &[]));
        wrap(&recs, 1)
    }

    /// `META_ARC` params: YEnd, XEnd, YStart, XStart, Bottom, Right, Top,
    /// Left -- the order the corpus record was verified in.
    fn pack_arc(rect: [i16; 4], start: (i16, i16), end: (i16, i16)) -> Vec<u8> {
        let [left, top, right, bottom] = rect;
        let mut v = Vec::new();
        for n in [end.1, end.0, start.1, start.0, bottom, right, top, left] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v
    }

    /// Strongest alpha within `r` canvas pixels of logical `(x, y)` in a
    /// 100x100 window -- a stroke's centre line lands mid-pixel, so a
    /// single-pixel probe would be testing anti-aliasing, not placement.
    fn ink_near(img: &ImagePaint, x: f64, y: f64, r: i64) -> u8 {
        let cx = (x * f64::from(img.width) / 100.0) as i64;
        let cy = (y * f64::from(img.height) / 100.0) as i64;
        let mut best = 0;
        for yy in cy - r..=cy + r {
            for xx in cx - r..=cx + r {
                if xx >= 0 && yy >= 0 && (xx as u32) < img.width && (yy as u32) < img.height {
                    best = best.max(px(img, xx as u32, yy as u32)[3]);
                }
            }
        }
        best
    }

    #[test]
    fn an_arc_sweeps_counter_clockwise_from_its_start_radial_to_its_end_radial() {
        // Circle of radius 40 about (50,50). Start ray points right, end
        // ray points up: counter-clockwise on the page is the short
        // upper-right quarter. The reversed (clockwise) reading would be
        // the other three quarters -- exactly the failure that would turn
        // a small angle mark into a near-full loop.
        let arc = record(0x0817, &pack_arc([10, 10, 90, 90], (95, 50), (50, 3)));
        let img = decode_wmf(&arc_wmf(2, (100, 100), vec![arc]), &NoFaces).expect("an arc decodes");
        let d = 40.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(ink_near(&img, 50.0 + d, 50.0 - d, 2) > 200, "upper-right quarter is the arc");
        assert!(ink_near(&img, 90.0, 50.0, 2) > 100, "the arc starts on the start ray");
        assert!(ink_near(&img, 50.0, 10.0, 2) > 100, "and ends on the end ray");
        for (x, y) in [
            (50.0 - d, 50.0 - d),
            (10.0, 50.0),
            (50.0 - d, 50.0 + d),
            (50.0, 90.0),
            (50.0 + d, 50.0 + d),
        ] {
            assert_eq!(ink_near(&img, x, y, 2), 0, "({x:.0},{y:.0}) is on the clockwise complement");
        }
    }

    #[test]
    fn an_arc_ends_where_its_ray_crosses_a_non_circular_ellipse() {
        // An 80x40 box: an endpoint is where the radial RAY crosses the
        // ellipse, not the point at the ray's angle on a circle. The end
        // ray here points at (90, 10), 45 degrees up-right on the page;
        // it crosses this flat ellipse at (50 + 40/sqrt5, 50 - 40/sqrt5)
        // = (67.9, 32.1), where a circle-angle reading would put it at
        // (78.3, 35.9).
        let arc = record(0x0817, &pack_arc([10, 30, 90, 70], (95, 50), (90, 10)));
        let img = decode_wmf(&arc_wmf(1, (100, 100), vec![arc]), &NoFaces).expect("an arc decodes");
        let r5 = 40.0 / 5f64.sqrt();
        assert!(ink_near(&img, 50.0 + r5, 50.0 - r5, 3) > 100, "end point on the flat ellipse");
        // Past the end point the sweep stops: the top of the ellipse is
        // outside it.
        assert_eq!(ink_near(&img, 45.0, 30.0, 2), 0, "the sweep stops at the end ray");
        // A point on the ellipse mid-sweep: parameter 30 degrees up.
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        assert!(ink_near(&img, 50.0 + 40.0 * c, 50.0 - 20.0 * s, 2) > 100, "mid-sweep on the ellipse");
        assert_eq!(ink_near(&img, 50.0, 70.0, 2), 0, "the bottom is outside the sweep");
    }

    #[test]
    fn coincident_radials_draw_the_whole_ellipse() {
        let arc = record(0x0817, &pack_arc([10, 10, 90, 90], (95, 50), (95, 50)));
        let img = decode_wmf(&arc_wmf(2, (100, 100), vec![arc]), &NoFaces).expect("a full-ellipse arc decodes");
        for (x, y) in [(90.0, 50.0), (50.0, 10.0), (10.0, 50.0), (50.0, 90.0)] {
            assert!(ink_near(&img, x, y, 2) > 100, "({x},{y}) must be on the full ellipse");
        }
        assert_eq!(ink_near(&img, 50.0, 50.0, 3), 0, "an arc is never filled");
    }

    #[test]
    fn degenerate_arcs_paint_nothing_and_never_panic() {
        for rect in [[50, 10, 50, 90], [10, 50, 90, 50], [50, 50, 50, 50]] {
            let arc = record(0x0817, &pack_arc(rect, (50, 50), (50, 50)));
            let img = decode_wmf(&arc_wmf(1, (100, 100), vec![arc]), &NoFaces)
                .expect("a zero-size arc is still well-formed");
            assert!(img.premultiplied_rgba.iter().all(|&b| b == 0), "{rect:?} must paint nothing");
        }
        // A radial point at the exact center has no direction; it must
        // still decode to a finite arc, not NaN geometry or a panic.
        let arc = record(0x0817, &pack_arc([10, 10, 90, 90], (50, 50), (50, 10)));
        assert!(decode_wmf(&arc_wmf(1, (100, 100), vec![arc]), &NoFaces).is_some());
    }

    #[test]
    fn an_arc_refuses_what_it_cannot_draw_faithfully() {
        let arc = || record(0x0817, &pack_arc([10, 10, 90, 90], (95, 50), (50, 3)));
        // Under a binary raster op other than NOP: declines like every
        // other stroke.
        let xor = arc_wmf(1, (100, 100), vec![record(0x0104, &R2_XORPEN.to_le_bytes()), arc()]);
        assert_eq!(decode_wmf(&xor, &NoFaces), None);
        // R2_NOP paints nothing, exactly.
        let nop = arc_wmf(1, (100, 100), vec![record(0x0104, &R2_NOP.to_le_bytes()), arc()]);
        let img = decode_wmf(&nop, &NoFaces).expect("NOP is exact");
        assert!(img.premultiplied_rgba.iter().all(|&b| b == 0));
        // A window flipping exactly one axis reverses what
        // counter-clockwise means on the page; no corpus evidence says
        // which reading GDI takes there, so it declines ...
        for ext in [(100, -100), (-100, 100)] {
            assert_eq!(decode_wmf(&arc_wmf(1, ext, vec![arc()]), &NoFaces), None, "{ext:?}");
        }
        // ... while flipping both axes preserves orientation and draws.
        assert!(decode_wmf(&arc_wmf(1, (-100, -100), vec![arc()]), &NoFaces).is_some());
        // A truncated record declines rather than reading past its end.
        let full = pack_arc([10, 10, 90, 90], (95, 50), (50, 3));
        let short = arc_wmf(1, (100, 100), vec![record(0x0817, &full[..14])]);
        assert_eq!(decode_wmf(&short, &NoFaces), None);
    }

    /// A 100x100 window whose `clip` records run before one opaque
    /// full-window red `META_PATBLT`.
    fn clipped_patblt_wmf(clip: Vec<Vec<u8>>) -> Vec<u8> {
        let mut recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(BS_SOLID, [255, 0, 0], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
        ];
        recs.extend(clip);
        recs.push(record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)));
        recs.push(record(0x0000, &[]));
        wrap(&recs, 1)
    }

    /// `META_INTERSECTCLIPRECT` params: Bottom, Right, Top, Left.
    fn clip_rect(left: i16, top: i16, right: i16, bottom: i16) -> Vec<u8> {
        record(0x0416, &pack_i16_quad(bottom, right, top, left))
    }

    fn alpha_at(img: &ImagePaint, x: u32, y: u32) -> u8 {
        px(img, img.width * x / 100, img.height * y / 100)[3]
    }

    fn all_red(img: &ImagePaint) -> bool {
        img.premultiplied_rgba.chunks_exact(4).all(|p| p == [255, 0, 0, 255])
    }

    fn all_clear(img: &ImagePaint) -> bool {
        img.premultiplied_rgba.iter().all(|&b| b == 0)
    }

    #[test]
    fn intersect_clip_rect_keeps_ink_inside_and_removes_it_outside() {
        // Set before the first painting record, i.e. before the canvas
        // even exists -- the normalized clip must still land right.
        let img = decode_wmf(&clipped_patblt_wmf(vec![clip_rect(25, 25, 75, 75)]), &NoFaces).unwrap();
        assert_eq!(px(&img, img.width / 2, img.height / 2), [255, 0, 0, 255]);
        for (x, y) in [(10, 50), (90, 50), (50, 10), (50, 90), (10, 10), (90, 90)] {
            assert_eq!(alpha_at(&img, x, y), 0, "({x},{y}) is outside the clip");
        }
    }

    #[test]
    fn nested_clip_rects_intersect_and_disjoint_ones_clip_everything() {
        let img = decode_wmf(
            &clipped_patblt_wmf(vec![clip_rect(0, 0, 60, 60), clip_rect(40, 40, 100, 100)]),
            &NoFaces,
        )
        .unwrap();
        assert_eq!(alpha_at(&img, 50, 50), 255, "inside both");
        assert_eq!(alpha_at(&img, 30, 30), 0, "inside only the first");
        assert_eq!(alpha_at(&img, 70, 70), 0, "inside only the second");
        let img = decode_wmf(
            &clipped_patblt_wmf(vec![clip_rect(0, 0, 40, 40), clip_rect(60, 60, 100, 100)]),
            &NoFaces,
        )
        .unwrap();
        assert!(all_clear(&img), "disjoint rectangles leave an empty clip");
        // The corpus file's own idiom: an all-zero rectangle, an empty
        // clip under which nothing paints.
        let img = decode_wmf(&clipped_patblt_wmf(vec![clip_rect(0, 0, 0, 0)]), &NoFaces).unwrap();
        assert!(all_clear(&img));
    }

    #[test]
    fn select_clip_region_zero_and_restore_dc_both_lift_the_clip() {
        let reset = decode_wmf(
            &clipped_patblt_wmf(vec![clip_rect(0, 0, 0, 0), record(0x012C, &(0u16).to_le_bytes())]),
            &NoFaces,
        )
        .unwrap();
        assert!(all_red(&reset));
        let restored = decode_wmf(
            &clipped_patblt_wmf(vec![
                record(0x001E, &[]),
                clip_rect(0, 0, 0, 0),
                record(0x0127, &(-1i16).to_le_bytes()),
            ]),
            &NoFaces,
        )
        .unwrap();
        assert!(all_red(&restored));
        // ...and a clip set before SAVEDC survives it.
        let kept = decode_wmf(
            &clipped_patblt_wmf(vec![clip_rect(0, 0, 0, 0), record(0x001E, &[])]),
            &NoFaces,
        )
        .unwrap();
        assert!(all_clear(&kept));
    }

    #[test]
    fn clip_records_refuse_what_they_cannot_honor() {
        // A nonzero region index can only name a pen/brush/font here.
        assert_eq!(
            decode_wmf(&clipped_patblt_wmf(vec![record(0x012C, &(1u16).to_le_bytes())]), &NoFaces),
            None
        );
        // No window yet: a clip rectangle has no mapping to live in.
        let recs = vec![clip_rect(0, 0, 10, 10), record(0x0000, &[])];
        assert_eq!(decode_wmf(&wrap(&recs, 0), &NoFaces), None);
        // Truncated parameters decline rather than read past the record.
        assert_eq!(
            decode_wmf(&clipped_patblt_wmf(vec![record(0x0416, &pack_i16_pair(10, 10))]), &NoFaces),
            None
        );
        assert_eq!(decode_wmf(&clipped_patblt_wmf(vec![record(0x012C, &[])]), &NoFaces), None);
    }

    #[test]
    fn every_painting_record_honors_an_empty_clip() {
        // One well-formed instance of every opcode `record_paints` lists.
        // Each is decoded twice: without a clip it must paint something
        // (so the check below is not vacuous), and under an empty clip it
        // must paint nothing at all. A painting arm missing from
        // `record_paints` paints straight through the clip and fails
        // here -- once it is added to this list.
        let dib = pack_dib(2, 2, 24, 0, [0, 0, 255], [0, 0, 255]);
        let mut pts = Vec::new();
        pts.extend_from_slice(&3u16.to_le_bytes());
        for (x, y) in [(10i16, 10i16), (90, 10), (50, 90)] {
            pts.extend_from_slice(&x.to_le_bytes());
            pts.extend_from_slice(&y.to_le_bytes());
        }
        let mut polypoly = Vec::new();
        polypoly.extend_from_slice(&1u16.to_le_bytes());
        polypoly.extend_from_slice(&pts);
        let painters: Vec<(u16, Vec<u8>)> = vec![
            (0x0213, pack_i16_pair(90, 90)),
            (0x041B, pack_i16_quad(90, 90, 10, 10)),
            (0x0418, pack_i16_quad(90, 90, 10, 10)),
            (0x0817, pack_arc([10, 10, 90, 90], (95, 50), (50, 3))),
            (0x0324, pts.clone()),
            (0x0325, pts.clone()),
            (0x0538, polypoly),
            (0x061D, pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            (0x0A32, pack_exttextout(50, 10, "AA", 0, None, Some(20))),
            (0x0940, pack_dibbitblt(ROP_SRCCOPY, 2, 2, 40, 40, &dib)),
            (0x0B41, pack_dibstretchblt(ROP_SRCCOPY, 2, 2, 0, 0, 50, 50, 25, 25, &dib)),
            (0x0F43, pack_stretchdib(ROP_SRCCOPY, 0, 2, 2, 0, 0, 50, 50, 25, 25, &dib)),
        ];
        for (op, params) in painters {
            assert!(record_paints(op), "{op:#06x} must be in record_paints");
            let build = |clipped: bool| {
                let mut recs = vec![
                    record(0x020B, &pack_i16_pair(0, 0)),
                    record(0x020C, &pack_i16_pair(100, 100)),
                    record(0x02FA, &pack_pen(PS_SOLID, 2, [0, 0, 0])),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(0x02FC, &pack_brush(BS_SOLID, [255, 0, 0], 0)),
                    record(0x012D, &(1u16).to_le_bytes()),
                    record(0x02FB, &pack_font_full("Arial", -20, 0, 400, 0, 0, 0)),
                    record(0x012D, &(2u16).to_le_bytes()),
                    record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
                    record(0x012E, &TA_BASELINE.to_le_bytes()),
                ];
                if clipped {
                    recs.push(clip_rect(0, 0, 0, 0));
                }
                recs.push(record(op, &params));
                recs.push(record(0x0000, &[]));
                wrap(&recs, 3)
            };
            let open = decode_wmf(&build(false), &AhemFaces)
                .unwrap_or_else(|| panic!("{op:#06x} fixture must decode unclipped"));
            assert!(!all_clear(&open), "{op:#06x} must paint unclipped");
            let clipped = decode_wmf(&build(true), &AhemFaces)
                .unwrap_or_else(|| panic!("{op:#06x} fixture must decode clipped"));
            assert!(all_clear(&clipped), "{op:#06x} painted through an empty clip");
        }
    }

    /// A metafile shaped like `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1`'s
    /// own diagram (`image5.wmf`, not rights-cleared so not embedded),
    /// record for record in kind and order: a leading `META_ESCAPE`, a
    /// null-brush green-pen `META_ARC` angle mark, then a label drawn
    /// inside the file's own clip idiom (reset, empty rectangle, reset,
    /// TRANSPARENT, reset, the label's box, a `TA_TOP` `META_EXTTEXTOUT`
    /// with no Rectangle, reset), then a navy `META_POLYLINE` and a red
    /// `META_ELLIPSE` dot.
    fn build_geometry_diagram_wmf() -> Vec<u8> {
        let mut line = Vec::new();
        line.extend_from_slice(&2u16.to_le_bytes());
        for n in [5i16, 60, 95, 55] {
            line.extend_from_slice(&n.to_le_bytes());
        }
        let recs = vec![
            record(0x0626, &[0x0F, 0x00, 0x04, 0x00, 1, 2, 3, 4]),
            record(0x0103, &(8u16).to_le_bytes()),
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(80, 100)),
            record(0x02FC, &pack_brush(BS_NULL, [0, 0, 0], 0)), // slot 0
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x02FA, &pack_pen(PS_SOLID, 1, [0, 128, 0])), // slot 1
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x0817, &pack_arc([20, 30, 60, 70], (62, 48), (52, 32))),
            record(0x02FB, &pack_font_full("Arial", -10, 0, 400, 0, 0, 0)), // slot 2
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x0209, &0u32.to_le_bytes()),
            record(0x012C, &(0u16).to_le_bytes()),
            clip_rect(0, 0, 0, 0),
            record(0x012C, &(0u16).to_le_bytes()),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x012C, &(0u16).to_le_bytes()),
            clip_rect(55, 30, 80, 42),
            record(0x0A32, &pack_exttextout(30, 55, "Int 1", 0, None, Some(6))),
            record(0x012C, &(0u16).to_le_bytes()),
            record(0x0102, &(BKMODE_OPAQUE).to_le_bytes()),
            record(0x02FA, &pack_pen(PS_SOLID, 1, [0, 0, 128])), // slot 3
            record(0x012D, &(3u16).to_le_bytes()),
            record(0x0325, &line),
            record(0x0104, &R2_COPYPEN.to_le_bytes()),
            record(0x02FC, &pack_brush(BS_SOLID, [255, 0, 0], 0)), // slot 4
            record(0x012D, &(4u16).to_le_bytes()),
            record(0x0418, &pack_i16_quad(52, 42, 48, 38)),
            record(0x0000, &[]),
        ];
        wrap(&recs, 5)
    }

    #[test]
    fn the_geometry_diagram_record_shape_decodes_and_clips_its_label() {
        // Guards the fuzz below against the trap that silently wasted an
        // earlier one: a seed that does not decode never reaches the new
        // arms, because every mutation of it bails before them.
        let img = decode_wmf(&build_geometry_diagram_wmf(), &AhemFaces)
            .expect("the fuzz seed must really exercise META_ARC and both clip records");
        let again = decode_wmf(&build_geometry_diagram_wmf(), &AhemFaces).unwrap();
        assert_eq!(img.premultiplied_rgba, again.premultiplied_rgba, "deterministic");
        // "Int 1" is five 10-unit Ahem boxes (the space is blank) on
        // 6-unit advances from x=55, so unclipped its last box would run
        // to x=89. Its clip box stops at x=80.
        let at = |x: u32, y: u32| px(&img, img.width * x / 100, img.height * y / 80)[3];
        assert_eq!(at(60, 35), 255, "label ink inside its clip box");
        assert_eq!(at(84, 35), 0, "nothing right of the clip box");
    }

    #[test]
    fn no_mutation_of_a_geometry_diagram_can_panic_the_decoder() {
        // The existing fuzzes seed from files containing none of
        // META_ARC, META_INTERSECTCLIPRECT or META_SELECTCLIPREGION, so
        // none reaches the arc geometry, the clip intersection or the
        // clip restore. This one seeds from a file that contains all
        // three (asserted to decode by the test above). Deterministic
        // xorshift, as in the others, so a failure reproduces.
        let base = build_geometry_diagram_wmf();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..3000 {
            let mut m = base.clone();
            for _ in 0..(1 + next() as usize % 8) {
                let i = next() as usize % m.len();
                m[i] = (next() % 256) as u8;
            }
            if next() % 3 == 0 {
                let keep = next() as usize % m.len();
                m.truncate(keep);
            }
            let _ = decode_wmf(&m, &AhemFaces);
        }
    }

    /// A polygon covering the whole window, painted over an opaque
    /// `META_PATBLT` ground, under raster op `rop2` with brush `rgb`.
    fn rop2_polygon_wmf(rop2: u16, rgb: [u8; 3], ground: [u8; 3]) -> Vec<u8> {
        let mut pts = Vec::new();
        pts.extend_from_slice(&4u16.to_le_bytes());
        for (x, y) in [(10i16, 10i16), (90, 10), (90, 90), (10, 90)] {
            pts.extend_from_slice(&x.to_le_bytes());
            pts.extend_from_slice(&y.to_le_bytes());
        }
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, ground, 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])), // PS_NULL -> slot 1
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x02FC, &pack_brush(0, rgb, 0)), // -> slot 2
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x0104, &rop2.to_le_bytes()),
            record(0x0324, &pts),
            record(0x0000, &[]),
        ];
        wrap(&recs, 3)
    }

    #[test]
    fn nop_raster_op_paints_neither_fill_nor_outline() {
        let img = decode_wmf(&rop2_polygon_wmf(R2_NOP, [0, 0, 0], [200, 100, 50]), &NoFaces)
            .expect("R2_NOP is a decodable op");
        let c = px(&img, img.width / 2, img.height / 2);
        assert_eq!(
            [c[0], c[1], c[2]],
            [200, 100, 50],
            "R2_NOP writes the destination back unchanged"
        );
    }

    #[test]
    fn xor_raster_op_combines_with_the_destination_and_is_involutive() {
        let ground = [200u8, 100, 50];
        let brush = [128u8, 128, 128];
        let once = decode_wmf(&rop2_polygon_wmf(R2_XORPEN, brush, ground), &NoFaces).unwrap();
        let c = px(&once, once.width / 2, once.height / 2);
        assert_eq!(
            [c[0], c[1], c[2]],
            [ground[0] ^ brush[0], ground[1] ^ brush[1], ground[2] ^ brush[2]],
            "R2_XORPEN must be a real per-channel XOR"
        );
        // Whole-pixel coverage is what makes XOR involutive: XOR-ing the
        // same region twice must restore the original pixels exactly. A
        // fractional/anti-aliased blend could not.
        let mut pts = Vec::new();
        pts.extend_from_slice(&4u16.to_le_bytes());
        for (x, y) in [(10i16, 10i16), (90, 10), (90, 90), (10, 90)] {
            pts.extend_from_slice(&x.to_le_bytes());
            pts.extend_from_slice(&y.to_le_bytes());
        }
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, ground, 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])),
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x02FC, &pack_brush(0, brush, 0)),
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x0104, &R2_XORPEN.to_le_bytes()),
            record(0x0324, &pts),
            record(0x0324, &pts),
            record(0x0000, &[]),
        ];
        let twice = decode_wmf(&wrap(&recs, 3), &NoFaces).unwrap();
        let d = px(&twice, twice.width / 2, twice.height / 2);
        assert_eq!(
            [d[0], d[1], d[2]],
            ground,
            "XOR-ing the same region twice must restore the destination"
        );
    }

    #[test]
    fn mask_raster_op_ands_a_pattern_brush_into_the_destination() {
        // The real idiom: an 8x8 black/white checkerboard AND-ed over an
        // opaque ground. White tile pixels leave the ground alone; black
        // ones force it to black. So the result must contain BOTH.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [200, 200, 200], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])), // slot 1, PS_NULL
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x0142, &pack_dib_pattern_brush(5, 0, &checkerboard_tile())), // slot 2
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x0104, &R2_MASKPEN.to_le_bytes()),
            record(0x041B, &pack_i16_quad(90, 90, 10, 10)),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 3), &NoFaces).expect("pattern MASKPEN must decode");
        let mut kept = 0;
        let mut masked = 0;
        for y in (img.height * 3 / 10)..(img.height * 7 / 10) {
            for x in (img.width * 3 / 10)..(img.width * 7 / 10) {
                let c = px(&img, x, y);
                if c[0] == 200 {
                    kept += 1;
                } else if c[0] == 0 {
                    masked += 1;
                }
            }
        }
        assert!(
            kept > 0 && masked > 0,
            "a 50% checkerboard AND must both keep and mask pixels: kept {kept}, masked {masked}"
        );
    }

    #[test]
    fn a_pattern_brush_takes_an_object_table_slot() {
        // If META_DIBCREATEPATTERNBRUSH did not occupy a slot, the
        // SELECTOBJECT below would land on the pattern rather than the
        // solid brush created after it, and the interior would not be the
        // solid color. This is the renumbering trap the arm exists to
        // avoid.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0142, &pack_dib_pattern_brush(5, 0, &checkerboard_tile())), // slot 0
            record(0x02FC, &pack_brush(0, [10, 220, 30], 0)),                    // slot 1
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])), // slot 2, PS_NULL
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x041B, &pack_i16_quad(90, 90, 10, 10)),
            record(0x0000, &[]),
        ];
        let img = decode_wmf(&wrap(&recs, 3), &NoFaces).expect("must decode");
        let c = px(&img, img.width / 2, img.height / 2);
        assert_eq!(
            [c[0], c[1], c[2]],
            [10, 220, 30],
            "slot 1 must still be the solid brush created after the pattern"
        );
    }

    #[test]
    fn a_pattern_brush_that_is_not_eight_by_eight_declines() {
        let tile = pack_dib_1bpp(4, 4, [255, 255, 255], [0, 0, 0], &[(0, 0)]);
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0142, &pack_dib_pattern_brush(5, 0, &tile)),
            record(0x0000, &[]),
        ];
        assert_eq!(
            decode_wmf(&wrap(&recs, 1), &NoFaces),
            None,
            "GDI fixes a pattern brush at 8x8; any other period would be guessed"
        );
    }

    #[test]
    fn stroking_under_a_binary_raster_op_declines_rather_than_painting_a_plain_copy() {
        // Same polygon, but with a real (non-NULL) pen selected under
        // R2_XORPEN. Compositing a stroke is not implemented, and
        // painting it as an ordinary copy would draw a solid border where
        // GDI XOR-ed one.
        let mut pts = Vec::new();
        pts.extend_from_slice(&4u16.to_le_bytes());
        for (x, y) in [(10i16, 10i16), (90, 10), (90, 90), (10, 90)] {
            pts.extend_from_slice(&x.to_le_bytes());
            pts.extend_from_slice(&y.to_le_bytes());
        }
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [200, 100, 50], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 100, 100, 0, 0)),
            record(0x02FA, &pack_pen(0, 0, [0, 0, 0])), // PS_SOLID -> slot 1
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x0104, &R2_XORPEN.to_le_bytes()),
            record(0x0324, &pts),
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 2), &NoFaces), None);
    }

    #[test]
    fn every_raster_op_this_module_does_not_implement_still_declines() {
        for rop2 in [1u16, 2, 3, 4, 5, 6, 8, 10, 12, 14, 99] {
            let recs = vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
                record(0x0104, &rop2.to_le_bytes()),
                record(0x0000, &[]),
            ];
            assert_eq!(
                decode_wmf(&wrap(&recs, 1), &NoFaces),
                None,
                "R2 op {rop2} is unimplemented and must decline, not approximate"
            );
        }
    }

    #[test]
    fn palette_rgb_colorrefs_resolve_but_palette_index_still_declines() {
        // PALETTERGB (0x02) carries its own literal RGB and only means
        // "snap to the nearest palette entry" on a palettized display, so
        // on this true-color canvas its bytes are exactly right.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FC, &pack_brush(0, [0, 0, 0], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0000, &[]),
        ];
        let mut with_palrgb = recs.clone();
        // 0x02BBGGRR with (R,G,B) = (30, 60, 90).
        with_palrgb[2] = {
            let mut v = Vec::new();
            v.extend_from_slice(&0u16.to_le_bytes()); // BS_SOLID
            v.extend_from_slice(&0x0205_A3C1u32.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            record(0x02FC, &v)
        };
        with_palrgb.insert(4, record(0x02FA, &pack_pen(5, 0, [0, 0, 0])));
        with_palrgb.insert(5, record(0x012D, &(1u16).to_le_bytes()));
        with_palrgb.insert(6, record(0x041B, &pack_i16_quad(90, 90, 10, 10)));
        let img = decode_wmf(&wrap(&with_palrgb, 2), &NoFaces)
            .expect("a PALETTERGB COLORREF states its own color and must decode");
        let c = px(&img, img.width / 2, img.height / 2);
        assert_eq!([c[0], c[1], c[2]], [0xC1, 0xA3, 0x05]);

        // PALETTEINDEX (0x01) carries an INDEX, not a color, and there is
        // no palette here to resolve it against.
        let mut with_palindex = recs.clone();
        with_palindex[2] = {
            let mut v = Vec::new();
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(&0x0100_0007u32.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            record(0x02FC, &v)
        };
        assert_eq!(decode_wmf(&wrap(&with_palindex, 1), &NoFaces), None);
    }

    /// The real `poi_45541_Footer` slide 8 preview shape, reduced: a
    /// PATBLT ground, a pattern-brushed MASKPEN rectangle, an XOR polygon,
    /// a rotated baseline-aligned label with no Rectangle, and an 8bpp
    /// STRETCHDIB -- i.e. **every arm this branch added**, in one file.
    fn build_feasibility_map_wmf() -> Vec<u8> {
        let mut pts = Vec::new();
        pts.extend_from_slice(&4u16.to_le_bytes());
        for (x, y) in [(20i16, 6i16), (60, 6), (60, 12), (20, 12)] {
            pts.extend_from_slice(&x.to_le_bytes());
            pts.extend_from_slice(&y.to_le_bytes());
        }
        // `colors_used` must match the table actually written: 0 would
        // declare the full 256 entries and `read_dib` would (correctly)
        // decline for the 1016 bytes that are then missing.
        let dib = pack_dib_8bpp(2, 2, &[[255, 0, 0], [0, 0, 255]], 2, &[0, 1, 1, 1]);
        let recs = vec![
            record(0x0103, &(8u16).to_le_bytes()),
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(12, 200)), // thin, see build_stretch_blit_wmf
            record(0x001E, &[]),
            record(0x02FC, &pack_brush(0, [240, 240, 240], 0)), // slot 0
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x061D, &pack_patblt(ROP_PATCOPY, 12, 200, 0, 0)),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])), // slot 1, PS_NULL
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x0142, &pack_dib_pattern_brush(5, 0, &checkerboard_tile())), // slot 2
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x0104, &R2_MASKPEN.to_le_bytes()),
            record(0x041B, &pack_i16_quad(10, 40, 2, 4)),
            record(0x02FC, &pack_brush(0, [128, 128, 128], 0)), // slot 3
            record(0x012D, &(3u16).to_le_bytes()),
            record(0x0104, &R2_XORPEN.to_le_bytes()),
            record(0x0324, &pts),
            record(0x0104, &R2_NOP.to_le_bytes()),
            record(0x0324, &pts),
            record(0x0104, &R2_COPYPEN.to_le_bytes()),
            record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
            record(0x012E, &TA_BASELINE.to_le_bytes()),
            record(0x0209, &0x0212_3456u32.to_le_bytes()), // PALETTERGB
            record(0x02FB, &pack_font_rotated("Arial", -6, 900, 700)), // slot 4
            record(0x012D, &(4u16).to_le_bytes()),
            record(0x0A32, &pack_exttextout(11, 90, "Ab", 0, None, Some(4))),
            record(0x0107, &(3u16).to_le_bytes()),
            record(
                0x0F43,
                &pack_stretchdib(ROP_SRCCOPY, 0, 2, 2, 0, 0, 6, 20, 3, 120, &dib),
            ),
            record(0x0127, &(-1i16).to_le_bytes()),
            record(0x0000, &[]),
        ];
        wrap(&recs, 5)
    }

    #[test]
    fn the_feasibility_map_record_shape_decodes_at_all() {
        // Guards the fuzz below against the trap that silently wasted an
        // earlier one: if the seed does not actually decode, every
        // mutation of it bails in the header and the new arms are never
        // reached, so the fuzz proves nothing while looking green.
        assert!(
            decode_wmf(&build_feasibility_map_wmf(), &AhemFaces).is_some(),
            "the fuzz seed must really exercise the new arms"
        );
    }

    #[test]
    fn no_mutation_of_a_feasibility_map_preview_can_panic_the_decoder() {
        // The two fuzzes above seed from metafiles containing none of
        // this branch's records, so neither reaches META_STRETCHDIB's
        // field layout, read_dib's 8bpp palette indexing,
        // META_DIBCREATEPATTERNBRUSH's tile copy, composite_rop2's mask
        // walk, or paint_ext_text's rotation and Rectangle-less path.
        // This is the same fuzz over a seed that reaches all of them.
        //
        // What it protects: every one of those reads a length, a count or
        // a coordinate out of the file and then indexes with it.
        // Corrupting those bytes is how a hostile preview would try to
        // walk the decoder out of bounds; malformed input must degrade to
        // "paint nothing", never to a panic.
        //
        // Deterministic (fixed xorshift, no `rand` dependency) so a
        // failure is reproducible rather than a flake.
        let base = build_feasibility_map_wmf();
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..3000 {
            let mut m = base.clone();
            for _ in 0..(1 + next() as usize % 8) {
                let i = next() as usize % m.len();
                m[i] = (next() % 256) as u8;
            }
            if next() % 3 == 0 {
                let keep = next() as usize % m.len();
                m.truncate(keep);
            }
            // Must return, either way -- the assertion is simply that
            // this call does not unwind.
            let _ = decode_wmf(&m, &AhemFaces);
        }
    }

    #[test]
    fn the_feasibility_map_record_shape_is_deterministic() {
        let wmf = build_feasibility_map_wmf();
        let a = decode_wmf(&wmf, &AhemFaces).unwrap();
        let b = decode_wmf(&wmf, &AhemFaces).unwrap();
        assert_eq!(a.premultiplied_rgba, b.premultiplied_rgba);
        assert_eq!((a.width, a.height), (b.width, b.height));
    }

    #[test]
    fn restore_fast_path_matches_the_mask_path() {
        // The whole-pixel fast path must be the mask path, byte for byte,
        // for every rectangle it takes -- including ones hanging off the
        // canvas -- or sharing it with `crate::emf` would have changed
        // pixels. Canvases are filled with arbitrary premultiplied-valid
        // bytes so that "kept" and "put back" are distinguishable.
        let (w, h) = (37u32, 23u32);
        let mut seed = 0x51F1_5EED_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut canvas = |salt: u64| {
            let mut pm = Pixmap::new(w, h).unwrap();
            for px in pm.data_mut().chunks_exact_mut(4) {
                let a = ((next() ^ salt) % 256) as u8;
                for c in &mut px[..3] {
                    *c = (next() % (u64::from(a) + 1)) as u8;
                }
                px[3] = a;
            }
            pm
        };
        let rects = [
            (0.0, 0.0, 37.0, 23.0),
            (3.0, 4.0, 20.0, 11.0),
            (-5.0, -2.0, 10.0, 30.0),
            (30.0, 20.0, 60.0, 40.0),
            (0.0, 5.0, 1.0, 6.0),
        ];
        for (i, &(l, t, r, b)) in rects.iter().enumerate() {
            let rect = Rect::from_ltrb(l, t, r, b);
            let before = canvas(i as u64).data().to_vec();
            for snapshot in [Some(before.as_slice()), None] {
                let after = canvas(100 + i as u64);
                let mut fast = after.clone();
                let mut masked = after.clone();
                restore_outside_clip(&mut fast, snapshot, rect).unwrap();
                restore_outside_clip_masked(&mut masked, snapshot, rect).unwrap();
                assert_eq!(fast.data(), masked.data(), "rect {i} ({l},{t})-({r},{b})");
            }
        }
    }

    // ---------------------------------------------------------------
    // GDI playback at the display's own resolution (`decode_wmf_at`).
    //
    // Every number below is read from PowerPoint's own 960 x 720 export
    // of `Test_Examples/pptx/poi_45541_Header.pptx` slide 8, whose
    // preview metafile has a 2938 x 2203 window: 0.32675 px per logical
    // unit across, 0.32683 down.
    // ---------------------------------------------------------------

    /// `records` between a `2938 x 2203` window and `META_EOF`, the real preview's own extent.
    fn gdi_wmf(records: &[Vec<u8>], n_objects: u16) -> Vec<u8> {
        let mut all = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(2203, 2938)), // SETWINDOWEXT (Y, X)
        ];
        all.extend(records.iter().cloned());
        all.push(record(0x0000, &[]));
        wrap(&all, n_objects)
    }

    fn gdi_decode(wmf: &[u8], faces: &dyn WmfFaces) -> ImagePaint {
        decode_wmf_at(wmf, faces, Some((960, 720))).expect("decodes at the display size")
    }

    /// `META_POLYLINE` / `META_POLYGON` params: the count, then `(x, y)` pairs.
    fn pack_points(points: &[(i16, i16)]) -> Vec<u8> {
        let mut v = (points.len() as i16).to_le_bytes().to_vec();
        for &(x, y) in points {
            v.extend_from_slice(&x.to_le_bytes());
            v.extend_from_slice(&y.to_le_bytes());
        }
        v
    }

    /// Whether pixel `(x, y)` was painted at all.
    fn painted(img: &ImagePaint, x: u32, y: u32) -> bool {
        px(img, x, y)[3] != 0
    }

    /// GDI maps a logical coordinate to a device pixel by rounding it, halves up; a flipped or empty extent is not mapped.
    #[test]
    fn gdi_device_rounds_half_up_and_leaves_a_flipped_axis_to_the_exact_path() {
        // The real window: 1384 -> 452.2, 1383 -> 451.9, 1230 -> 401.9.
        assert_eq!(gdi_device(1384, 0, 960, 2938), Some(452));
        assert_eq!(gdi_device(1383, 0, 960, 2938), Some(452));
        assert_eq!(gdi_device(1230, 0, 960, 2938), Some(402));
        assert_eq!(gdi_device(1228, 0, 960, 2938), Some(401));
        // Exactly half: 2.5 -> 3, 7.5 -> 8, -2.5 -> -2.
        assert_eq!(gdi_device(1, 0, 10, 4), Some(3));
        assert_eq!(gdi_device(3, 0, 10, 4), Some(8));
        assert_eq!(gdi_device(-1, 0, 10, 4), Some(-2));
        assert_eq!(gdi_device(900, 1000, 960, -2000), None);
        assert_eq!(gdi_device(0, 0, 960, 0), None);
    }

    /// The table's 1 px rules are polylines with a 4-unit pen (1.3 px): PowerPoint draws each as ONE pure-black row, at the ROUNDED device coordinate
    /// (`y = 823` is 268.98 and its rule is row 269, `y = 929` is 303.62 and its rule row 304). The exact path smears the same line over two rows.
    #[test]
    fn a_polyline_with_a_four_unit_pen_is_one_crisp_row_at_the_rounded_device_coordinate() {
        let wmf = gdi_wmf(
            &[
                record(0x02FA, &pack_pen(0, 4, [0, 0, 0])),
                record(0x012D, &(0u16).to_le_bytes()),
                record(0x0325, &pack_points(&[(520, 823), (2846, 823)])),
                record(0x0325, &pack_points(&[(520, 929), (2846, 929)])),
            ],
            1,
        );
        let img = gdi_decode(&wmf, &NoFaces);
        assert_eq!((img.width, img.height), (960, 720));
        for row in [269, 304] {
            assert_eq!(
                px(&img, 500, row),
                [0, 0, 0, 255],
                "the rule's own row {row}"
            );
            assert!(!painted(&img, 500, row - 1), "nothing above row {row}");
            assert!(!painted(&img, 500, row + 1), "nothing below row {row}");
        }
        // Without a display size the same bytes keep the exact, anti-aliased line: row 268 carries some of it.
        let exact = decode_wmf(&wmf, &NoFaces).expect("decodes");
        assert!(
            painted(&exact, 500, 268),
            "the exact line spills onto the row above"
        );
    }

    /// The 12-unit red frame (`Rectangle (1082, 814, 1690, 1745)`, hollow brush) is 4 px wide on every side in PowerPoint's export: the corners round to the
    /// device pixels (354, 266) and (552, 570), the pen is centred on `L`, `T`, `R - 1` and `B - 1`, and an even width puts its extra pixel on the LOW side
    /// (`c - 2 ..= c + 1`): columns 352..=355 and 549..=552, rows 264..=267 and 567..=570.
    #[test]
    fn a_four_pixel_pen_rectangle_is_centred_on_its_rounded_corners_with_the_far_edges_one_pixel_in(
    ) {
        let wmf = gdi_wmf(
            &[
                record(0x02FC, &pack_brush(1, [0, 0, 0], 0)), // BS_HOLLOW
                record(0x012D, &(0u16).to_le_bytes()),
                record(0x02FA, &pack_pen(0, 12, [255, 0, 0])),
                record(0x012D, &(1u16).to_le_bytes()),
                record(0x041B, &pack_i16_quad(1745, 1690, 814, 1082)),
            ],
            2,
        );
        let img = gdi_decode(&wmf, &NoFaces);
        for (x0, x1) in [(352, 355), (549, 552)] {
            assert!(!painted(&img, x0 - 1, 400), "left of the band {x0}..={x1}");
            for x in x0..=x1 {
                assert_eq!(px(&img, x, 400), [255, 0, 0, 255], "band column {x}");
            }
            assert!(!painted(&img, x1 + 1, 400), "right of the band {x0}..={x1}");
        }
        for (y0, y1) in [(264, 267), (567, 570)] {
            assert!(!painted(&img, 450, y0 - 1), "above the band {y0}..={y1}");
            for y in y0..=y1 {
                assert_eq!(px(&img, 450, y), [255, 0, 0, 255], "band row {y}");
            }
            assert!(!painted(&img, 450, y1 + 1), "below the band {y0}..={y1}");
        }
        // The interior is the hollow brush's: nothing.
        assert!(!painted(&img, 450, 400));
    }

    /// A `PS_NULL`-pen polygon (the table's right-hand 3 px border: vertices x = 2842..2851 -> 928.6 and 931.6) fills the whole pixel columns 929..=931, as
    /// PowerPoint's export has it, not 928..=931 with soft edges.
    #[test]
    fn a_null_pen_polygon_fills_whole_pixel_columns() {
        let wmf = gdi_wmf(
            &[
                record(0x02FC, &pack_brush(0, [0, 0, 0], 0)),
                record(0x012D, &(0u16).to_le_bytes()),
                record(0x02FA, &pack_pen(5, 1, [0, 0, 0])), // PS_NULL
                record(0x012D, &(1u16).to_le_bytes()),
                record(
                    0x0324,
                    &pack_points(&[(2851, 661), (2842, 661), (2842, 1700), (2851, 1700)]),
                ),
            ],
            2,
        );
        let img = gdi_decode(&wmf, &NoFaces);
        assert!(!painted(&img, 928, 432));
        for x in 929..=931 {
            assert_eq!(px(&img, x, 432), [0, 0, 0, 255], "column {x}");
        }
        assert!(!painted(&img, 932, 432));
    }

    /// A `Webdings` disc at 13 ppem (`lfHeight -41` is 13.4 px, and GDI draws a font of 13): on the whole baseline row 542 (`y = 1658` is 541.9) its rows run
    /// 532..=544 (10 above the baseline row, 2 below it and the row of the baseline itself), the box starts at the reference point `x = 420` (`1286` is
    /// 420.2) and is 14.63 px wide -- ClearType's coverage on the right -- where an exact em would be 13.4.
    #[test]
    fn a_webdings_disc_has_whole_pixel_rows_and_the_measured_width() {
        let wmf = gdi_wmf(
            &[
                record(0x0102, &(BKMODE_TRANSPARENT).to_le_bytes()),
                record(0x012E, &TA_BASELINE.to_le_bytes()),
                record(0x02FB, &pack_font_charset("Webdings", -41, 2)),
                record(0x012D, &(0u16).to_le_bytes()),
                record(0x0209, &0x0099_3333u32.to_le_bytes()), // RGB (51, 51, 153)
                record(0x0A32, &pack_exttextout(1658, 1286, "n", 0, None, Some(41))),
            ],
            1,
        );
        let img = gdi_decode(&wmf, &MarkFaces);
        assert!(!painted(&img, 427, 531), "above the disc");
        assert!(painted(&img, 427, 532), "the disc's first row");
        assert!(painted(&img, 427, 544), "the disc's last row");
        assert!(!painted(&img, 427, 545), "below the disc");
        // The middle row is solid through the box and ends on a partial pixel: [420.0, 434.63).
        assert!(!painted(&img, 419, 538));
        for x in 421..=433 {
            assert_eq!(
                px(&img, x, 538),
                [51, 51, 153, 255],
                "column {x} of the middle row"
            );
        }
        let edge = px(&img, 434, 538)[3];
        assert!(
            0 < edge && edge < 255,
            "column 434 holds the last 0.63 px: alpha {edge}"
        );
        assert!(!painted(&img, 435, 538));
    }

    /// A metafile whose preview is a photograph (`META_STRETCHDIB`) or whose window is flipped keeps the fixed canvas even when asked for the display size:
    /// the photograph's own blit does not resample like PowerPoint's when it shrinks (`poi_tika-2605` slide 5 scored 1.413 -> 1.443 played back at the display
    /// size), and the measured rules do not cover a flipped window (`poi_customGeo` slide 28 and `cooper` slide 11 got worse).
    #[test]
    fn a_metafile_with_a_stretchdib_photograph_or_a_flipped_window_keeps_the_fixed_canvas() {
        let mut recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
        ];
        recs.push(record(0x0F43, &[0u8; 22]));
        recs.push(record(0x0000, &[]));
        let wmf = wrap(&recs, 0);
        assert!(has_record(&wmf, META_STRETCHDIB));
        assert!(!has_record(
            &build_solid_rect_wmf([1, 2, 3]),
            META_STRETCHDIB
        ));
        assert!(!has_record(&[], META_STRETCHDIB), "junk is no record");
        assert!(!window_is_flipped(&gdi_wmf(&[], 0)));
        let flipped = wrap(
            &[
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(-1004, 871)), // (Y, X): a negative height
                record(0x0000, &[]),
            ],
            0,
        );
        assert!(window_is_flipped(&flipped));
        // The same polyline decodes to the exact, anti-aliased line when the window is flipped, even asked for the display size.
        let line = |y_ext: i16| {
            wrap(
                &[
                    record(0x020B, &pack_i16_pair(0, 0)),
                    record(0x020C, &pack_i16_pair(y_ext, 100)),
                    record(0x02FA, &pack_pen(0, 4, [0, 0, 0])),
                    record(0x012D, &(0u16).to_le_bytes()),
                    record(0x0325, &pack_points(&[(10, 50), (90, 50)])),
                    record(0x0000, &[]),
                ],
                1,
            )
        };
        let at_display = decode_wmf_at(&line(100), &NoFaces, Some((200, 200))).expect("decodes");
        assert_eq!(
            (at_display.width, at_display.height),
            (200, 200),
            "an unflipped window plays at the display size"
        );
        let kept = decode_wmf_at(&line(-100), &NoFaces, Some((200, 200))).expect("decodes");
        assert_eq!(
            (kept.width, kept.height),
            (MAX_CANVAS_SIDE, MAX_CANVAS_SIDE),
            "a flipped one keeps the fixed canvas"
        );
    }

    // ---------------------------------------------------------------
    // The logical-palette records -- `META_CREATEPALETTE`,
    // `META_SELECTPALETTE`, `META_REALIZEPALETTE` -- and the inert
    // form of `META_SETTEXTJUSTIFICATION`.
    //
    // Shapes below mirror `poi_alterman_security.pptx`'s `image5.wmf`, a
    // 776-record vector drawing (polygons and ellipses in PALETTERGB
    // brushes) whose only records outside the allowlist were these four:
    // it opens SAVEDC, a run of ESCAPEs, SETWINDOWORG/EXT, then a
    // 52-entry CREATEPALETTE, SELECTPALETTE 0 and REALIZEPALETTE.
    // ---------------------------------------------------------------

    /// `META_CREATEPALETTE` params: a `LOGPALETTE` -- `palVersion`,
    /// `palNumEntries`, then that many `PALETTEENTRY` (`peRed`,
    /// `peGreen`, `peBlue`, `peFlags`) -- MS-WMF 2.2.2.13.
    fn pack_logpalette(version: u16, entries: &[[u8; 3]]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&version.to_le_bytes());
        v.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for e in entries {
            v.extend_from_slice(&[e[0], e[1], e[2], 0]);
        }
        v
    }

    /// `META_CREATEBRUSHINDIRECT` params for a solid brush whose
    /// `COLORREF` is stated whole -- `pack_brush` only builds the plain
    /// `0x00BBGGRR` form, and these tests are about the other forms.
    fn pack_brush_colorref(colorref: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&0u16.to_le_bytes()); // BS_SOLID
        v.extend_from_slice(&colorref.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes()); // hatch, unused
        v
    }

    /// A palette-using drawing in `image5.wmf`'s shape: a palette is
    /// created (object slot 0), selected and realized, then one solid
    /// brush from `brush_colorref` (slot 1) and a `PS_NULL` pen (slot 2)
    /// draw a rectangle. `select_palette` is the slot `SELECTPALETTE`
    /// names.
    fn build_palette_rect_wmf(
        palette: Vec<u8>,
        select_palette: u16,
        brush_colorref: u32,
    ) -> Vec<u8> {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x00F7, &palette), // CREATEPALETTE -> slot 0
            record(0x0234, &select_palette.to_le_bytes()), // SELECTPALETTE
            record(0x0035, &[]),      // REALIZEPALETTE
            record(0x02FC, &pack_brush_colorref(brush_colorref)), // brush -> slot 1
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])), // PS_NULL pen -> slot 2
            record(0x012D, &(2u16).to_le_bytes()),
            record(0x041B, &pack_i16_quad(90, 90, 10, 10)),
            record(0x0000, &[]),
        ];
        wrap(&recs, 3)
    }

    /// `PALETTERGB(200, 100, 50)`.
    const PALETTE_RGB_200_100_50: u32 = 0x0232_64C8;

    fn some_palette() -> Vec<u8> {
        pack_logpalette(
            0x0300,
            &[[0, 0, 0], [127, 0, 0], [200, 100, 50], [255, 255, 255]],
        )
    }

    #[test]
    fn a_logical_palette_is_created_selected_and_realized_without_declining() {
        let img = decode_wmf(
            &build_palette_rect_wmf(some_palette(), 0, PALETTE_RGB_200_100_50),
            &NoFaces,
        )
        .expect(
            "image5.wmf declined at CREATEPALETTE and fell to the hatch placeholder; a \
             palette this module never consults must not be what decides that",
        );
        // The brush is a PALETTERGB, which carries its literal RGB; the
        // palette changes nothing about it on a true-colour surface.
        assert_eq!(px(&img, img.width / 2, img.height / 2), [200, 100, 50, 255]);
    }

    #[test]
    fn a_palette_holds_its_object_table_slot_so_the_brush_after_it_is_slot_one() {
        // If CREATEPALETTE took no slot, the brush would land in slot 0
        // and `SELECTOBJECT 1` would find the pen instead of it, or
        // nothing. The decode succeeding with the brush's own colour is
        // the proof the slot was held.
        let img = decode_wmf(
            &build_palette_rect_wmf(some_palette(), 0, PALETTE_RGB_200_100_50),
            &NoFaces,
        )
        .expect("palette + brush + pen must decode");
        assert_eq!(px(&img, img.width / 2, img.height / 2)[..3], [200, 100, 50]);
    }

    #[test]
    fn select_palette_on_a_slot_that_is_not_a_palette_declines() {
        // Slot 1 is the brush here, not the palette.
        assert_eq!(
            decode_wmf(
                &build_palette_rect_wmf(some_palette(), 1, PALETTE_RGB_200_100_50),
                &NoFaces
            ),
            None,
            "SELECTPALETTE naming a brush is a malformed file, not a no-op"
        );
        // And a slot that does not exist at all.
        assert_eq!(
            decode_wmf(
                &build_palette_rect_wmf(some_palette(), 9, PALETTE_RGB_200_100_50),
                &NoFaces
            ),
            None
        );
    }

    #[test]
    fn select_object_on_the_palette_slot_declines() {
        // GDI selects a palette with SelectPalette, never SelectObject;
        // a SELECTOBJECT that names one is not a pen/brush/font and the
        // module must not pretend it selected something.
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x00F7, &some_palette()),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 1), &NoFaces), None);
    }

    #[test]
    fn a_palette_relative_colorref_still_declines_with_a_palette_selected() {
        // PALETTEINDEX(2): an index into the realized palette. This
        // module reads the palette's *shape*, not its entries, so it has
        // nothing to resolve the index against -- reading the low bytes
        // as RGB would paint a confidently wrong colour.
        assert_eq!(
            decode_wmf(
                &build_palette_rect_wmf(some_palette(), 0, 0x0100_0002),
                &NoFaces
            ),
            None
        );
    }

    #[test]
    fn a_malformed_logpalette_declines() {
        for (why, bad) in [
            ("wrong palVersion", pack_logpalette(0x0200, &[[1, 2, 3]])),
            ("no entries", pack_logpalette(0x0300, &[])),
            ("truncated header", vec![0x00, 0x03]),
        ] {
            assert_eq!(
                decode_wmf(
                    &build_palette_rect_wmf(bad, 0, PALETTE_RGB_200_100_50),
                    &NoFaces
                ),
                None,
                "{why}"
            );
        }
        // Declared 4 entries, carries 3.
        let mut short = pack_logpalette(0x0300, &[[1, 2, 3], [4, 5, 6], [7, 8, 9]]);
        short[2] = 4;
        assert_eq!(
            decode_wmf(
                &build_palette_rect_wmf(short, 0, PALETTE_RGB_200_100_50),
                &NoFaces
            ),
            None,
            "palNumEntries larger than the bytes present"
        );
        // More entries than a palette can hold.
        let big = pack_logpalette(0x0300, &vec![[1, 2, 3]; 257]);
        assert_eq!(
            decode_wmf(
                &build_palette_rect_wmf(big, 0, PALETTE_RGB_200_100_50),
                &NoFaces
            ),
            None,
            "257 entries"
        );
    }

    #[test]
    fn realize_palette_carrying_parameters_declines() {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x0035, &[0, 0]),
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 0), &NoFaces), None);
    }

    /// `META_SETTEXTJUSTIFICATION` params: `BreakCount`, `BreakExtra`
    /// (MS-WMF stores the API's arguments in reverse).
    fn pack_text_justification(break_count: i16, break_extra: i16) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&break_count.to_le_bytes());
        v.extend_from_slice(&break_extra.to_le_bytes());
        v
    }

    fn rect_wmf_with_justification(params: &[u8]) -> Vec<u8> {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x020A, params),
            record(0x02FC, &pack_brush(0, [9, 8, 7], 0)),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x02FA, &pack_pen(5, 0, [0, 0, 0])),
            record(0x012D, &(1u16).to_le_bytes()),
            record(0x041B, &pack_i16_quad(90, 90, 10, 10)),
            record(0x0000, &[]),
        ];
        wrap(&recs, 2)
    }

    #[test]
    fn text_justification_that_spreads_nothing_is_inert() {
        // `image5.wmf` writes (0, 0) -- the documented reset -- once, and
        // draws no text at all. With no extra space to distribute there
        // is nothing for it to change.
        let img = decode_wmf(
            &rect_wmf_with_justification(&pack_text_justification(0, 0)),
            &NoFaces,
        )
        .expect("a zero justification must not decline the file");
        assert_eq!(px(&img, img.width / 2, img.height / 2), [9, 8, 7, 255]);
    }

    #[test]
    fn text_justification_that_spreads_space_declines() {
        // Extra space on break characters would move every later glyph;
        // this module's text path does not model it, so a file that
        // asks for it falls back rather than draw text in the wrong place.
        for (count, extra) in [(3, 12), (0, 5), (4, -2)] {
            assert_eq!(
                decode_wmf(
                    &rect_wmf_with_justification(&pack_text_justification(count, extra)),
                    &NoFaces
                ),
                None,
                "BreakCount {count}, BreakExtra {extra}"
            );
        }
        // And a record too short to say.
        assert_eq!(
            decode_wmf(&rect_wmf_with_justification(&[0, 0]), &NoFaces),
            None
        );
    }

    // ---------------------------------------------------------------
    // `PS_INSIDEFRAME` pens. `image5.wmf` draws three polylines with one
    // (style 6, width 7, a PALETTERGB black) and nothing else in it
    // uses a style outside `PS_SOLID`/`PS_NULL`.
    //
    // For a figure with no bounding rectangle -- a polyline, a polygon,
    // a line -- the style is a plain solid pen. For a figure *with* one
    // (rectangle, ellipse, arc) GDI shrinks the figure so the pen's own
    // width stays inside the rectangle; this module does not model
    // that, so those combinations decline.
    // ---------------------------------------------------------------

    const PS_INSIDEFRAME_STYLE: u16 = 6;

    /// One horizontal polyline across the middle of a 100x100 window,
    /// drawn with a pen of the given style and logical width.
    fn polyline_wmf_with_pen(style: u16, width: i16) -> Vec<u8> {
        let mut pts = Vec::new();
        pts.extend_from_slice(&2i16.to_le_bytes()); // NumberOfPoints
        for (x, y) in [(10i16, 50i16), (90, 50)] {
            pts.extend_from_slice(&x.to_le_bytes());
            pts.extend_from_slice(&y.to_le_bytes());
        }
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FA, &pack_pen(style, width, [20, 40, 60])),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0325, &pts), // META_POLYLINE
            record(0x0000, &[]),
        ];
        wrap(&recs, 1)
    }

    #[test]
    fn an_inside_frame_pen_strokes_a_polyline_exactly_as_a_solid_pen_does() {
        let inside = decode_wmf(&polyline_wmf_with_pen(PS_INSIDEFRAME_STYLE, 7), &NoFaces).expect(
            "image5.wmf declined at its first PS_INSIDEFRAME pen, so the whole drawing fell \
                 back to the hatch placeholder over a style that changes nothing for a polyline",
        );
        let solid = decode_wmf(&polyline_wmf_with_pen(0, 7), &NoFaces).unwrap();
        assert_eq!(
            inside.premultiplied_rgba, solid.premultiplied_rgba,
            "no bounding rectangle, so the frame the pen sits inside is not a thing"
        );
        // And it really did stroke: the line's own centre carries the pen colour.
        assert_eq!(
            px(&inside, inside.width / 2, inside.height / 2)[..3],
            [20, 40, 60]
        );
    }

    #[test]
    fn an_inside_frame_pen_declines_a_rectangle_because_gdi_would_shrink_the_figure() {
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FA, &pack_pen(PS_INSIDEFRAME_STYLE, 7, [0, 0, 0])),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x041B, &pack_i16_quad(90, 90, 10, 10)),
            record(0x0000, &[]),
        ];
        assert_eq!(
            decode_wmf(&wrap(&recs, 1), &NoFaces),
            None,
            "a 7-unit inside-frame pen on a rectangle moves the outline in by half its width"
        );
        let recs = vec![
            record(0x020B, &pack_i16_pair(0, 0)),
            record(0x020C, &pack_i16_pair(100, 100)),
            record(0x02FA, &pack_pen(PS_INSIDEFRAME_STYLE, 7, [0, 0, 0])),
            record(0x012D, &(0u16).to_le_bytes()),
            record(0x0418, &pack_i16_quad(90, 90, 10, 10)), // META_ELLIPSE
            record(0x0000, &[]),
        ];
        assert_eq!(decode_wmf(&wrap(&recs, 1), &NoFaces), None, "ellipse");
    }

    #[test]
    fn a_hairline_inside_frame_pen_has_nothing_to_shrink_by() {
        // Width 0 is GDI's one-device-pixel cosmetic pen; the inside-frame
        // rule applies to geometric pens only, so a rectangle drawn with
        // it is the ordinary solid-pen rectangle.
        let recs = |style: u16| {
            vec![
                record(0x020B, &pack_i16_pair(0, 0)),
                record(0x020C, &pack_i16_pair(100, 100)),
                record(0x02FA, &pack_pen(style, 0, [0, 0, 0])),
                record(0x012D, &(0u16).to_le_bytes()),
                record(0x041B, &pack_i16_quad(90, 90, 10, 10)),
                record(0x0000, &[]),
            ]
        };
        let inside = decode_wmf(&wrap(&recs(PS_INSIDEFRAME_STYLE), 1), &NoFaces)
            .expect("a hairline inside-frame pen must decode");
        let solid = decode_wmf(&wrap(&recs(0), 1), &NoFaces).unwrap();
        assert_eq!(inside.premultiplied_rgba, solid.premultiplied_rgba);
    }

    #[test]
    fn pen_styles_beyond_solid_null_and_inside_frame_still_decline() {
        // PS_DASH (1), PS_DOT (2), PS_DASHDOT (3), PS_DASHDOTDOT (4) and
        // PS_ALTERNATE (8), which this module still draws no pattern for.
        for style in [1u16, 2, 3, 4, 7, 8] {
            assert_eq!(
                decode_wmf(&polyline_wmf_with_pen(style, 0), &NoFaces),
                None,
                "pen style {style}"
            );
        }
    }
}
