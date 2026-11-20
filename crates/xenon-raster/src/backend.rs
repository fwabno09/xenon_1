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

use tiny_skia::{
    Color, ColorU8, FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, PixmapRef, Point,
    PremultipliedColorU8, Rect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

use xenon_layout::affine::{sincos_60kdeg, FX_ONE};
use xenon_layout::math::SUBPX_UNITS_PER_PX;
use xenon_layout::shape::ShapedGlyphEmu;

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

/// One glyph outline path segment — a one-to-one mirror of `skrifa::
/// outline::OutlinePen`'s own five callbacks (`crate::glyph`'s pen impl
/// streams a skrifa outline straight into a `Vec` of these, no curve
/// fitting/approximation/re-interpretation at this layer). All
/// coordinates are already fully resolved device px, same posture as
/// [`RectPath`]/[`QuadPath`] — this type carries no font/EMU/scale
/// knowledge, it is purely "draw this path".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlyphPathCommand {
    /// Begin a new subpath at `(x, y)`.
    MoveTo(f32, f32),
    /// A straight segment from the current point to `(x, y)`.
    LineTo(f32, f32),
    /// A quadratic bezier from the current point, control `(cx, cy)`,
    /// ending at `(x, y)`.
    QuadTo(f32, f32, f32, f32),
    /// A cubic bezier from the current point, controls `(cx0, cy0)`/
    /// `(cx1, cy1)`, ending at `(x, y)`.
    CurveTo(f32, f32, f32, f32, f32, f32),
    /// Close the current subpath.
    Close,
}

/// One glyph's full outline (a real `a:t` character's shape, already
/// scaled to its own render size and translated to its own device-space
/// paint position — RN-REQ-18 extended to glyphs, same "backend receives
/// fully-resolved geometry, never font/EMU knowledge" posture as `fill_
/// quad`). Typically several `MoveTo`/…/`Close` subpaths (each contour of
/// a multi-contour glyph like `"o"` or `"e"`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlyphPath {
    /// In emission order — exactly the order `skrifa`'s own `draw` call
    /// invoked the pen callbacks.
    pub commands: Vec<GlyphPathCommand>,
}

/// `a:rPr@u`/`@strike`'s own raster-facing collapse (App G's own
/// `a:rPr` table row: "single underline class rendered; 17 ECMA styles
/// collapse to \{none, single, double\} with per-value diagnostic; full
/// set preserved" for `@u`; `@strike`'s row: "single/double rendered;
/// noStrike modeled") — this is the *already-collapsed* three-way answer
/// this crate paints, not the model's own full-fidelity enum
/// (`xenon_model::tree::{UnderlineKind,StrikeKind}` keep all 18/3 real
/// values; `xenon_core::text` is what collapses one onto this type, the
/// same "model keeps fidelity, this crate paints an already-decided small
/// enum" split [`LineCap`]/[`LineJoin`]/[`DashPattern`] already establish
/// for their own ECMA choice groups). Shared between underline and
/// strikethrough (both [`GlyphRunPaint::underline`] and [`GlyphRunPaint::
/// strike`] use this one type) since both collapse onto the identical
/// `{none, single, double}` set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDecoration {
    /// `u="none"`/`strike="noStrike"`, or the attribute absent — no line
    /// painted.
    #[default]
    None,
    /// Every non-`none`, non-`dbl`/`dblStrike` ECMA value (`sng`, `words`,
    /// `heavy`, `dotted`, `wavy`, … for `@u`; `sngStrike` for `@strike`) —
    /// App G's own "17 ECMA styles collapse to \{none, single, double\}"
    /// instruction, applied: one line painted.
    Single,
    /// `u="dbl"`/`strike="dblStrike"` — two parallel lines painted (see
    /// `xenon_raster::render::paint_glyph_run`'s own doc comment for the
    /// exact fixed spacing policy).
    Double,
}

/// The **vertical zones** of the typeface a run was authored in: the whole-pixel heights
/// PowerPoint's grid-fitted text rendering reaches for a flat-topped capital (`H`), a
/// lower-case `x`, an ascender stem (`l`) and a descender tail (`p`) at every integer em
/// size from [`Self::FIRST_PPEM`] to [`Self::HINTED_BELOW_PPEM`], and the face's natural
/// heights, in `1/2048` em, for every size above it.
///
/// Below [`Self::HINTED_BELOW_PPEM`] PowerPoint exports text rendered with the font's own
/// TrueType hinting, so at an integer em size in pixels each of those four heights is a
/// whole number of rows with a crisp edge, and the baseline sits on a pixel row. This
/// engine draws unhinted outlines of a *substitute* face whose own heights differ by a few
/// percent (Carlito's capitals are 0.6417 em against Calibri's 0.6347), so on an 18 pt
/// line the capitals come out 15.5 rows tall and soft where PowerPoint's are 15 rows and
/// crisp. From that size up PowerPoint stops hinting: the real face's outlines are drawn
/// as they are, at the baseline's quarter-pixel position, so the heights to aim for are
/// the unrounded ones (`units * ppem / 2048`, [`Self::natural_height_px`]).
///
/// Carried on a run, and only when the authored typeface is one whose zones were
/// measured (`xenon_core::glyph_zones`' own table); `None` leaves the run exactly as it
/// was drawn before this existed. When present, [`crate::glyph::vertical_fit`] maps the
/// substitute's own zones onto these heights and [`crate::render`] sets the line's
/// baseline on a whole pixel -- the two only pay together: either alone measured worse
/// over the corpus (the baseline alone moves the bottom edge toward the export and the
/// top edge away).
///
/// **Encoding**, which is data measured once from the real face's own hinting and
/// recorded here so no font is read at run time: `units` is each zone's unhinted
/// height in `1/2048` em, exact; `deltas[zone]` has one byte per integer size, and the
/// byte is `b'3'` plus the difference between the hinted whole-pixel height and
/// `floor(units * size / 2048)` (`b'3'` is "the floor", `b'4'` "one row more").
/// Outside the covered sizes the height is the unhinted one rounded. (The table was
/// measured up to 135 px to the em, before it was known that PowerPoint hints only below
/// [`Self::HINTED_BELOW_PPEM`]; the bytes above that size are kept but not consulted.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphZones {
    /// `[cap height, x-height, ascender, descender depth]`, each in `1/2048` em.
    pub units: [u16; 4],
    /// The face's own underline and strikethrough strokes, `[underline position, underline thickness,
    /// strikeout position, strikeout size]`, each in `1/2048` em: `post.underlinePosition` (as a distance BELOW the
    /// baseline to the stroke's top), `post.underlineThickness`, OS/2 `yStrikeoutPosition` (ABOVE the baseline, to the
    /// stroke's top) and `yStrikeoutSize`. PowerPoint draws both strokes as whole pixel rows from them
    /// ([`Self::underline_rows`], [`Self::strikeout_rows`]); the bundled substitutes' own tables differ a good deal
    /// (Liberation Sans' underline sits 0.033 em below the baseline where Arial's is 0.106, Carlito's is 0.095 em thick
    /// where Calibri's is 0.065), which is why the real faces' numbers are carried here.
    pub decoration: [u16; 4],
    /// Per zone, one byte per integer em size from [`Self::FIRST_PPEM`]: `b'3'` plus
    /// the hinted height's difference from `floor(units * size / 2048)`.
    pub deltas: [&'static str; 4],
    /// The authored face has ONE weight and PowerPoint bolds it itself (Lucida Sans Unicode): a bold run keeps the regular's outlines, and each
    /// glyph is drawn together with a copy of itself shifted right (`crate::render::synthetic_bold_smear`: 1.5 px below
    /// [`Self::HINTED_BELOW_PPEM`], a 64th of the em from there up), so every stem grows to the right while the left edges and the pen stay
    /// where they were. Measured on PowerPoint's own exports (`tools/ppt-calibration/report_synth_style.py`).
    pub synthetic_bold: bool,
}

impl GlyphZones {
    /// The smallest em size, in device pixels, the tables cover. Below it the
    /// authored fonts' own hinting is off and PowerPoint's heights are not whole
    /// numbers, so a run that small is neither fitted nor snapped.
    pub const FIRST_PPEM: u32 = 8;
    /// How many consecutive integer em sizes the tables cover.
    pub const PPEMS: u32 = 128;
    /// The em size, in device pixels, from which PowerPoint no longer hints. Measured over
    /// 22.0 to 22.5 pt in tenths of a point, in Arial, Times New Roman and Calibri alike: an
    /// em of 29.47 px (22.1 pt) still has its baseline on a pixel row and whole-pixel heights,
    /// one of 29.60 px (22.2 pt) has its baseline on a quarter pixel and the real face's
    /// unrounded heights -- the rounded em, 30, is where the switch is. At and above it a run
    /// is aimed at [`Self::natural_height_px`] at its exact em and its baseline is not
    /// snapped to a row.
    pub const HINTED_BELOW_PPEM: f32 = 29.5;

    /// The authored face's UNHINTED height of `zone` (`0` cap height, `1` x-height, `2`
    /// ascender, `3` descender depth) at an em of `ppem` pixels, any real size: `units *
    /// ppem / 2048`, not rounded. What PowerPoint draws from [`Self::HINTED_BELOW_PPEM`] up.
    ///
    /// # Panics
    ///
    /// If `zone` is not in `0..4`.
    #[must_use]
    pub fn natural_height_px(&self, zone: usize, ppem: f32) -> f32 {
        f32::from(self.units[zone]) * ppem / 2048.0
    }

    /// An underline's whole-pixel geometry at an integer em of `ppem` pixels: `(rows from the baseline row down to its
    /// top, rows thick)`. The face's own table value scaled to the em and rounded half up, at least one row thick -- what
    /// PowerPoint draws at every size, hinted or not.
    ///
    /// Read from its export of `tools/ppt-calibration/gen_underline_decks.py` (every whole em from 8 to 80 px in Arial,
    /// Calibri, Times New Roman, Courier New and Cambria, regular and bold, two vertical phases): the bands are whole rows
    /// at all of the sizes and equal Windows' own GDI-compatible metrics (`otmsUnderscorePosition` and `Size`) at all 150
    /// (face, weight, em) points compared. They deviate in 2 em sizes of Arial Bold (15 and 24 px, one row higher), one of
    /// Courier New regular (11 px) and most of Courier New Bold (one row higher, 96 of 146 points), which this does not model.
    ///
    /// The em is the ROUNDED one (a 44 pt run is 58.67 px and draws as 59), like the unhinted heights.
    #[must_use]
    pub fn underline_rows(&self, ppem: u32) -> (u32, u32) {
        (
            decoration_rows(self.decoration[0], ppem),
            decoration_rows(self.decoration[1], ppem).max(1),
        )
    }

    /// A strikethrough's whole-pixel geometry at an integer em of `ppem` pixels: `(rows from the baseline row UP to its top,
    /// rows thick)`, by the same rule as [`Self::underline_rows`] from the OS/2 strikeout position and size (all 150
    /// points compared agree with the export).
    #[must_use]
    pub fn strikeout_rows(&self, ppem: u32) -> (u32, u32) {
        (
            decoration_rows(self.decoration[2], ppem),
            decoration_rows(self.decoration[3], ppem).max(1),
        )
    }

    /// The whole-pixel height of `zone` (`0` cap height, `1` x-height, `2` ascender,
    /// `3` descender depth) at an integer em size of `ppem` pixels, where PowerPoint
    /// hints (below [`Self::HINTED_BELOW_PPEM`]).
    ///
    /// # Panics
    ///
    /// If `zone` is not in `0..4`.
    #[must_use]
    pub fn height_px(&self, zone: usize, ppem: u32) -> f32 {
        let scaled = u64::from(self.units[zone]) * u64::from(ppem);
        let floor = i64::try_from(scaled / 2048).unwrap_or(i64::MAX);
        let hinted = ppem
            .checked_sub(Self::FIRST_PPEM)
            .filter(|&i| i < Self::PPEMS)
            .and_then(|i| self.deltas[zone].as_bytes().get(i as usize))
            .map(|&b| floor + i64::from(b) - i64::from(b'3'));
        let rows = hinted.unwrap_or(floor + i64::from(scaled % 2048 >= 1024));
        #[allow(clippy::cast_precision_loss)] // whole pixels, far below 2^24
        let rows = rows as f32;
        rows
    }
}

/// Nodes per glyph in an [`OutlineFit`].
pub const OUTLINE_FIT_NODES: usize = 13;

/// Columns (across x) and rows (up the height) of a glyph's 2-D residual grid in an [`OutlineFit`], and the nodes in it.
pub const OUTLINE_GRID_NX: usize = 8;
/// See [`OUTLINE_GRID_NX`].
pub const OUTLINE_GRID_NY: usize = 10;
/// See [`OUTLINE_GRID_NX`].
pub const OUTLINE_GRID_NODES: usize = OUTLINE_GRID_NX * OUTLINE_GRID_NY;

/// A bundled face's per-glyph warp onto the authored face it stands in for. The substitutes are metric-compatible, so every glyph has the real
/// face's advance, and they are not outline-identical: Calibri's `f` stands 24 font units right of Carlito's (13 at its left edge, 35 at its right),
/// Carlito's `@` is 14% narrower (1429 against 1656 font units), and inside a glyph a stem, a bowl or a crossbar sits a few hundredths of an em off.
/// A glyph's ink is moved along each axis on its own: `x` by a shift that is linear between [`OUTLINE_FIT_NODES`] nodes placed at the substitute's
/// own ink-mass quantiles of its columns, and the height above the baseline by one that is linear between nodes at the quantiles of its rows, each
/// constant beyond the first and the last node (`tools/ppt-calibration/gen_outline_fit.py` has the method and the data's source; nothing of the real
/// face is shipped but these numbers). The height warp comes BEFORE the run's face-level vertical fit ([`crate::glyph::VerticalFit`]), which it was
/// fitted under.
///
/// A glyph may also carry a small 2-D **residual grid** ([`OUTLINE_GRID_NX`] x [`OUTLINE_GRID_NY`] nodes over its ink box): what is left of the shape
/// difference once the two separate warps have done what separable warps can (a crossbar that sits higher in the left half than the right, a bowl that
/// leans). It is applied LAST, to a point already moved by the x warp and the vertical fit, as a bilinear shift in both directions.
///
/// Parallel arrays keyed by the SUBSTITUTE's glyph id, `gids` ascending; a glyph that is not listed is not moved.
#[derive(Debug, PartialEq, Eq)]
pub struct OutlineFit {
    /// The substitute's glyph ids, ascending.
    pub gids: &'static [u16],
    /// Each glyph's x node positions, in 2048ths of an em from its origin, strictly ascending.
    pub nodes: &'static [[i16; OUTLINE_FIT_NODES]],
    /// The shift of each x node, in 2048ths of an em.
    pub shifts: &'static [[i16; OUTLINE_FIT_NODES]],
    /// Each glyph's height node positions, in 2048ths of an em above the baseline, strictly ascending.
    pub y_nodes: &'static [[i16; OUTLINE_FIT_NODES]],
    /// The shift of each height node (up positive), in 2048ths of an em.
    pub y_shifts: &'static [[i16; OUTLINE_FIT_NODES]],
    /// Each glyph's 2-D residual grid box `[x0, x1, h0, h1]` in 2048ths of an em (`x` from the origin, `h` the height above the baseline). The
    /// slice may be shorter than `gids` or empty; a box with `x1 <= x0` or `h1 <= h0` means the glyph has no grid.
    pub grid_box: &'static [[i16; 4]],
    /// The x shift of each grid node, row-major from the LOWEST row up, in 2048ths of an em.
    pub grid_dx: &'static [[i8; OUTLINE_GRID_NODES]],
    /// The height shift of each grid node (up positive), laid out like `grid_dx`, in 2048ths of an em.
    pub grid_dy: &'static [[i8; OUTLINE_GRID_NODES]],
}

impl OutlineFit {
    /// The warp of a glyph, in em, or `None` for a glyph the table does not move.
    #[must_use]
    pub fn get(&self, glyph_id: u16) -> Option<GlyphWarp> {
        let k = self.gids.binary_search(&glyph_id).ok()?;
        let em = |row: &[i16; OUTLINE_FIT_NODES]| row.map(|v| f32::from(v) / 2048.0);
        Some(GlyphWarp {
            nodes: em(self.nodes.get(k)?),
            shifts: em(self.shifts.get(k)?),
            y_nodes: em(self.y_nodes.get(k)?),
            y_shifts: em(self.y_shifts.get(k)?),
            grid: self.grid_at(k),
        })
    }

    /// The residual grid of the glyph at table index `k`, in em, or `None` when the table carries none for it.
    fn grid_at(&self, k: usize) -> Option<GridWarp> {
        let b = self.grid_box.get(k)?;
        let (dx, dy) = (self.grid_dx.get(k)?, self.grid_dy.get(k)?);
        if b[1] <= b[0] || b[3] <= b[2] {
            return None;
        }
        let em = |v: i16| f32::from(v) / 2048.0;
        Some(GridWarp {
            x0: em(b[0]),
            x1: em(b[1]),
            h0: em(b[2]),
            h1: em(b[3]),
            dx: dx.map(|v| em(i16::from(v))),
            dy: dy.map(|v| em(i16::from(v))),
        })
    }
}

/// One glyph's 2-D residual grid ([`OutlineFit::grid_box`]): a box and a shift at each node of an [`OUTLINE_GRID_NX`] x [`OUTLINE_GRID_NY`] lattice
/// spread evenly over it, row-major from the lowest row up; a point's shift is the bilinear blend of the four nodes around it, and outside the box the
/// nearest border node's. Units are those of the outline being moved (em from `get`, device pixels after scaling).
#[derive(Debug, Clone, Copy, PartialEq)]
struct GridWarp {
    x0: f32,
    x1: f32,
    h0: f32,
    h1: f32,
    dx: [f32; OUTLINE_GRID_NODES],
    dy: [f32; OUTLINE_GRID_NODES],
}

impl GridWarp {
    fn scaled(&self, scale: f32) -> Self {
        Self {
            x0: self.x0 * scale,
            x1: self.x1 * scale,
            h0: self.h0 * scale,
            h1: self.h1 * scale,
            dx: self.dx.map(|v| v * scale),
            dy: self.dy.map(|v| v * scale),
        }
    }

    /// `(x, h)` plus the grid's bilinear shift there.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )] // node counts are tiny; the clamp keeps `u`, `v` >= 0
    fn map(&self, x: f32, h: f32) -> (f32, f32) {
        let u =
            ((x - self.x0) / (self.x1 - self.x0)).clamp(0.0, 1.0) * (OUTLINE_GRID_NX - 1) as f32;
        let v =
            ((h - self.h0) / (self.h1 - self.h0)).clamp(0.0, 1.0) * (OUTLINE_GRID_NY - 1) as f32;
        let i = (u.floor() as usize).min(OUTLINE_GRID_NX - 2);
        let j = (v.floor() as usize).min(OUTLINE_GRID_NY - 2);
        let (fx, fy) = (u - i as f32, v - j as f32);
        let blend = |a: &[f32; OUTLINE_GRID_NODES]| {
            let at = |row: usize, col: usize| a[row * OUTLINE_GRID_NX + col];
            at(j, i) * (1.0 - fx) * (1.0 - fy)
                + at(j, i + 1) * fx * (1.0 - fy)
                + at(j + 1, i) * (1.0 - fx) * fy
                + at(j + 1, i + 1) * fx * fy
        };
        (x + blend(&self.dx), h + blend(&self.dy))
    }
}

/// One glyph's warp ([`OutlineFit::get`]): positions and shifts in whatever unit the outline is measured in (em from `get`, device pixels after
/// [`Self::scaled`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphWarp {
    nodes: [f32; OUTLINE_FIT_NODES],
    shifts: [f32; OUTLINE_FIT_NODES],
    y_nodes: [f32; OUTLINE_FIT_NODES],
    y_shifts: [f32; OUTLINE_FIT_NODES],
    grid: Option<GridWarp>,
}

/// `v + D(v)`, with `D` linear between `nodes` (strictly ascending) and constant beyond the first and the last.
fn warp_axis(nodes: &[f32; OUTLINE_FIT_NODES], shifts: &[f32; OUTLINE_FIT_NODES], v: f32) -> f32 {
    let last = OUTLINE_FIT_NODES - 1;
    if v <= nodes[0] {
        return v + shifts[0];
    }
    if v >= nodes[last] {
        return v + shifts[last];
    }
    // the first node past `v` ends the segment `v` is in; `v` lies strictly between the first and the last node, so the index is 1..=last
    let hi = nodes.partition_point(|&n| n <= v).min(last);
    let lo = hi - 1;
    let t = (v - nodes[lo]) / (nodes[hi] - nodes[lo]);
    v + shifts[lo] + (shifts[hi] - shifts[lo]) * t
}

impl GlyphWarp {
    /// A warp from its x nodes (strictly ascending) and their shifts, and its height nodes (strictly ascending) and theirs.
    #[must_use]
    pub const fn new(
        nodes: [f32; OUTLINE_FIT_NODES],
        shifts: [f32; OUTLINE_FIT_NODES],
        y_nodes: [f32; OUTLINE_FIT_NODES],
        y_shifts: [f32; OUTLINE_FIT_NODES],
    ) -> Self {
        Self {
            nodes,
            shifts,
            y_nodes,
            y_shifts,
            grid: None,
        }
    }

    /// The same warp for an outline measured in `scale` units to the em (device pixels at `ppem`).
    #[must_use]
    pub fn scaled(&self, scale: f32) -> Self {
        Self {
            nodes: self.nodes.map(|n| n * scale),
            shifts: self.shifts.map(|s| s * scale),
            y_nodes: self.y_nodes.map(|n| n * scale),
            y_shifts: self.y_shifts.map(|s| s * scale),
            grid: self.grid.map(|g| g.scaled(scale)),
        }
    }

    /// `x` moved by the warp: `x + D(x)`, with `D` linear between the nodes and constant beyond the first and the last.
    #[must_use]
    pub fn map(&self, x: f32) -> f32 {
        warp_axis(&self.nodes, &self.shifts, x)
    }

    /// A height above the baseline (up positive) moved by the warp: `h + E(h)`, `E` linear between the nodes and constant beyond the first and
    /// the last.
    #[must_use]
    pub fn map_y(&self, height: f32) -> f32 {
        warp_axis(&self.y_nodes, &self.y_shifts, height)
    }

    /// A point already moved by [`Self::map`] and [`Self::map_y`] (and the run's vertical fit), `(x, height)`, moved again by the glyph's 2-D residual
    /// grid; the point itself when the glyph has none.
    #[must_use]
    pub fn map_grid(&self, x: f32, height: f32) -> (f32, f32) {
        self.grid.map_or((x, height), |g| g.map(x, height))
    }
}

/// Where a bundled ITALIC face's glyphs have to move to sit where the authored face's own italic draws them.
///
/// The substitutes are metric-compatible, not outline-identical, and their italics are drawn about a different slant origin:
/// Liberation Sans Italic's ink sits 24 thousandths of an em LEFT of Arial Italic's (28 pt: a whole pixel, on every glyph of an italic run --
/// `poi_alterman_security` slide 7's italic body run is 0.9 px left of PowerPoint's from the first letter on), Cousine's 66 left of Courier New's,
/// Carlito's slant is 4 degrees short of Calibri's. Upright and bold faces agree to a few thousandths. Measured from the real faces' ink, band by band
/// (`xenon_core::fonts::typeface_italic_correction`, which also names the table's source); a run carries one when its authored face is one measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItalicCorrection {
    /// Move every point right by this many thousandths of an em (negative: left).
    pub shift_milli_em: i16,
    /// Additionally move every point right by this many thousandths of its height above the baseline: the difference of the two faces' slants
    /// (tan of the real italic angle minus tan of the substitute's).
    pub shear_milli: i16,
}

/// `units / 2048` em at `ppem` pixels to the em, rounded half up: a decoration stroke's position or thickness in whole rows.
fn decoration_rows(units: u16, ppem: u32) -> u32 {
    let rows = (u64::from(units) * u64::from(ppem) + 1024) / 2048;
    u32::try_from(rows).unwrap_or(u32::MAX)
}

/// One shape's resolved text run, **still in EMU space** (unlike
/// [`GlyphPath`], which is already device px) — `xenon_core::text::
/// ResolvedTextRun`'s own posture carried one layer further down: shaped
/// against the bundled engine font, but not yet placed against a shape's
/// resolved device-px box or scaled by the caller's own render scale.
/// `crate::render`'s own glyph-run-aware entry point is what converts
/// every EMU value here through the same `scale_fx`-aware
/// `emu_to_px_scaled` every other resolved quantity in this crate
/// already uses, then calls [`crate::glyph::glyph_path_at`] per glyph —
/// this type itself is not consumed directly by any [`RasterBackend`]
/// trait method (unlike [`LinearGradient`]/[`StrokeStyle`], which are),
/// it is `render.rs`'s own intermediate paint-parameter shape, kept here
/// alongside its sibling resolved-paint types for the same reason
/// [`GradientStop`] lives next to [`LinearGradient`] rather than in
/// `render.rs` itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphRunPaint {
    /// Horizontal stretch applied to each glyph OUTLINE, in Pct1000
    /// (`100_000` = none, and the overwhelmingly common case).
    ///
    /// A substituted face that is merely NEAREST, not metric-identical,
    /// sets text narrower or wider than the authored font would. Scaling
    /// the advances alone would only space the same narrow letters
    /// further apart; this widens the letters themselves, about each
    /// glyph own origin, so the run occupies the authored width at
    /// natural tracking. See `xenon_core::fonts::
    /// typeface_width_scale_pct1000` for where the ratios come from.
    pub width_scale_pct1000: i32,
    /// The authored typeface's own vertical zones, or `None` when it has none
    /// measured (every typeface but Calibri, Arial, Times New Roman, Courier New and
    /// Cambria today, and every synthetic run). See [`GlyphZones`] for what `Some`
    /// changes: the substitute's glyph heights and the line's baseline both land where
    /// PowerPoint's do -- on whole pixels below [`GlyphZones::HINTED_BELOW_PPEM`], at the
    /// face's natural heights and a quarter-pixel baseline from there up. Applies only to
    /// an upright, unwarped run drawn from a real face at least
    /// [`GlyphZones::FIRST_PPEM`] pixels to the em. (The quarter-pixel baseline of an
    /// em of [`GlyphZones::HINTED_BELOW_PPEM`] and more is applied to such a run whether
    /// or not it has zones: it is the renderer's, not the typeface's.)
    pub glyph_zones: Option<&'static GlyphZones>,
    /// The outline correction of an ITALIC run of an authored face whose bundled italic draws off position ([`ItalicCorrection`]); `None` for an
    /// upright run, an unmeasured face and every synthetic run, which are drawn exactly as before.
    pub italic_correction: Option<ItalicCorrection>,
    /// The per-glyph horizontal fit of this run's bundled face onto the authored face's outlines ([`OutlineFit`]); `None` for a face with none
    /// measured, a run drawn from a face other than the one the table was fitted to, and every synthetic run.
    pub outline_fit: Option<&'static OutlineFit>,
    /// Where the shape's text BLOCK starts, in EMU below the shape's own top edge: the top inset
    /// for top-anchored text (the first line's top is then at `shape top + this`), the inset plus
    /// the free space above the block for centre- and bottom-anchored text.
    ///
    /// Only read for an upright run from a real face that PowerPoint fits: a run with
    /// [`Self::glyph_zones`] below [`GlyphZones::HINTED_BELOW_PPEM`], any run from there up.
    /// PowerPoint places a hinted line on `round(block top) + round(offset of the baseline within
    /// the block)`, the block's top taken on its master-unit grid from the shape's EXACT top: the
    /// two are rounded separately, so the painter needs the block's top apart from the baseline
    /// it already has (see `crate::render`'s `snap_hinted_baseline`; an unhinted line takes the
    /// block's exact top and a quarter pixel, `unhinted_baseline`). `0` makes the rule
    /// `round(baseline)`.
    pub text_top_emu: i64,
    /// This run's own 0-based line position within its owning shape
    /// (`xenon_core::text::ResolvedTextRun::paragraph_index`, carried
    /// through unchanged — this crate has no paragraph concept of its
    /// own, only "which line down to paint"). `crate::render`'s own
    /// glyph-run-aware entry point paints **every** `glyph_runs` entry
    /// for a shape, not just the first, offsetting each one's own
    /// baseline by its own `line_index` — multiple entries sharing one
    /// `ObjectId` is expected, not a malformed-input case to special-
    /// case away (the same reason `glyph_runs` is a `Vec`, not a
    /// `HashMap` keyed uniquely by id, from this type's very first
    /// slice). **More than one entry may also share one `line_index`**:
    /// `xenon_core::text::ResolvedTextRun::run_index` resolves every run
    /// within a paragraph, not just its first, so a multi-run paragraph
    /// produces several consecutive `GlyphRunPaint` entries at the same
    /// `line_index` — `crate::render`'s own paint loop continues one pen
    /// position across those, painting them as one line, not several
    /// independently left-aligned fragments (see that module's own doc
    /// comment for the exact rule).
    pub line_index: u32,
    /// The run's own `a:rPr@sz` (or `xenon_core::text::
    /// DEFAULT_SZ_CENTIPT` when absent) — the em size every glyph in
    /// this run shapes/paints at.
    pub sz_centipt: i32,
    /// The run's own resolved paint color.
    pub color: Rgba8,
    /// The paragraph's own resolved `a:rPr@b`
    /// (`xenon_core::text::ResolvedRunStyle::bold`) — triggers **either**
    /// real bold-weight selection **or** a faux-bold fallback, depending on
    /// [`Self::font_bytes`] (`font-intake-002-carlito-weights.md`'s own
    /// wiring): when a caller populates [`Self::font_bytes`] with a real
    /// matching weight (`xenon_core::render::text_run_to_glyph_run` always
    /// does, via `xenon_core::fonts::carlito_face`), `true` here is already
    /// baked into *which file* was selected — the selected weight's own
    /// real outline is bold, so no additional transform is applied.
    /// **Only** when [`Self::font_bytes`] is `None` (a caller — typically a
    /// raw `xenon-raster`-level test — that never ran a run through
    /// `xenon-core`'s own weight-selection step) does `true` fall back to
    /// the original faux-bold technique: stroking each glyph's own outline
    /// in the same paint color, at a render-size-proportional width
    /// (`crate::render::paint_glyph_run`'s own `FAUX_BOLD_WIDTH_RATIO`),
    /// thickening it — the same "stroke the outline to embolden it"
    /// technique real font-rendering stacks use when no true bold face is
    /// available. `false` paints exactly as this type always has (fill
    /// only) in either case.
    pub bold: bool,
    /// The run's face has ONE weight and PowerPoint bolds it itself, in text it does not hint: a chart's (a bold label in Lucida Sans Unicode). With
    /// [`Self::bold`] and a [`Self::font_bytes`] of the REGULAR face each glyph is drawn together with a copy of itself shifted right, so every stem
    /// grows to the right while the left edges and the pen stay where they were -- what [`GlyphZones::synthetic_bold`] does for fitted slide text, which
    /// smears 1.5 px wherever PowerPoint hints (below [`GlyphZones::HINTED_BELOW_PPEM`]). A chart label's smear is a device pixel up to an em of 42 px and
    /// a 42nd of the em above it (`crate::render::chart_synthetic_bold_smear`). Set for upright labels only: PowerPoint's bold adds less ink to a label turned
    /// 45 degrees (18% against 58% at 10 pt), and this renderer's turned regular text is already 10% heavier than its regular, so a turned label stays regular.
    pub unhinted_synthetic_bold: bool,
    /// The paragraph's own resolved `a:rPr@i`
    /// (`xenon_core::text::ResolvedRunStyle::italic`) — same "real
    /// weight file wins, faux transform is only the [`Self::font_bytes`]
    /// `None` fallback" posture as [`Self::bold`], applied to shear
    /// instead of stroke: when [`Self::font_bytes`] is `Some`, `true` is
    /// already baked into the selected weight's own real oblique outline,
    /// so no shear is applied; only when [`Self::font_bytes`] is `None`
    /// does `true` fall back to [`crate::glyph::glyph_path_at`]'s own
    /// fixed-angle shear (`FAUX_ITALIC_SKEW_KX`, that function's own doc
    /// comment) applied to every glyph in this run before painting.
    /// `false` paints unsheared in either case, byte-identical to this
    /// type's pre-faux-style behavior.
    pub italic: bool,
    /// This run's own real font bytes override (`font-intake-002-
    /// carlito-weights.md`'s own wiring), or `None` to fall back to
    /// whatever `font_bytes` the caller passed to the top-level
    /// `render_scene_png_with_*_and_images` entry point (the shared
    /// parameter every such entry point already threads through — see
    /// that parameter's own doc comment). `Some(bytes)` uses `bytes`
    /// for **this run specifically** — shaping/painting against a real
    /// concrete weight file (`xenon_core::fonts::carlito_face`'s own
    /// bold/italic 2x2 selection, which every real production call site
    /// now resolves via `xenon_core::render::text_run_to_glyph_run`)
    /// rather than the shared default. This is what makes [`Self::bold`]/
    /// [`Self::italic`] trigger real weight selection instead of a faux
    /// transform in practice: [`crate::render::paint_glyph_run`] only
    /// applies the faux-bold stroke/faux-italic shear when this field is
    /// `None` — applying either faux transform *on top of* an already-
    /// correct selected weight would double-strengthen the effect (an
    /// over-slanted italic-on-italic, an over-thickened bold-on-bold),
    /// which is visibly wrong, not merely redundant. Kept `Option`, not
    /// made unconditionally required, for genuine backward-compatibility/
    /// future-font-without-full-weight-coverage reasons (see
    /// `xenon_core::fonts`'s own module doc comment) — a caller for a
    /// hypothetical future bundled family that ships no bold file at all
    /// would still want the faux-bold fallback to fire, which requires
    /// `None` to remain a real, reachable case, not just a type-level
    /// formality.
    pub font_bytes: Option<&'static [u8]>,
    /// This run's own resolved `a:rPr@u` (`xenon_core::text::
    /// ResolvedRunStyle::underline`), already collapsed to [`TextDecoration`]'s
    /// three-way set. `crate::render::paint_glyph_run` paints this as a
    /// real rect, positioned/sized from the bundled font's own `post`-table
    /// metrics (`crate::glyph::decoration_metrics`) — spec05.tex's own
    /// "layout-emitted rects (thickness/position from post tables)"
    /// instruction, read at this crate's one metrics-reading call site
    /// (see that function's own doc comment for why this pipeline's real
    /// crate boundaries already don't match spec05's idealized layout/
    /// raster split). [`TextDecoration::None`] paints nothing, byte-
    /// identical to this type's pre-decoration behavior.
    pub underline: TextDecoration,
    /// This run's own resolved `a:rPr@strike` (`xenon_core::text::
    /// ResolvedRunStyle::strike`), same collapse/paint posture as
    /// [`Self::underline`] but positioned from the font's own strikeout
    /// metrics (OS/2 `yStrikeoutPosition`/`ySize`) rather than its
    /// underline metrics.
    pub strike: TextDecoration,
    /// This run's own resolved `a:rPr@baseline` (`xenon_core::text::
    /// ResolvedRunStyle::baseline_shift_pct1000`, ECMA Pct1000: positive =
    /// superscript, negative = subscript, `0` = no shift). Shifts only
    /// *this run's own* glyphs (and its own underline/strike rects, which
    /// ride along with the shifted glyphs) vertically off the line's
    /// shared baseline — it never becomes the new shared baseline a later
    /// same-line run continues from (`paint_glyph_run`'s own doc comment
    /// has the exact rule): a superscripted footnote marker mid-sentence
    /// must not drag the rest of that sentence upward with it. No font-
    /// size scale is applied for super/subscript (a documented, narrower
    /// scope than real PowerPoint's own UI convenience default — see that
    /// function's own doc comment).
    pub baseline_shift_pct1000: i32,
    /// This **line's** own horizontal start inside its shape, in EMU from the
    /// shape's own left edge: the left inset, the indent and the resolved
    /// `a:pPr@algn` shift (`xenon_core::text::ResolvedParagraphAlign`/
    /// `xenon_core::render::apply_paragraph_alignment`); the first glyph's
    /// origin is this plus the shape's EXACT left, on PowerPoint's horizontal
    /// grid (`crate::render`'s `text_origin_x`, then every glyph a whole pixel
    /// on from there: `glyph_offset_px`). **Only meaningful on the
    /// first [`GlyphRunPaint`] entry of a given [`Self::line_index`]**:
    /// `crate::render::paint_glyph_run` only ever reads it when starting a
    /// *new* line (`start_pen_x.is_none()`) — a later same-line entry
    /// continues from the previous entry's own ending pen position
    /// instead, exactly as it already did before this field existed, so a
    /// non-zero value here on a continuing entry would simply never be
    /// read. Every construction site that does not resolve alignment sets
    /// this to `0`, preserving every pre-alignment caller's behavior
    /// exactly. Center/right alignment only ever *shifts* the line's own
    /// start pen position — it never re-justifies inter-word spacing
    /// (`a:pPr@algn="just"`/`"justLow"`/`"dist"`/`"thaiDist"` all resolve
    /// to this same `0` today, a documented, narrower scope than true
    /// justification: `xenon_layout::fill::justify_deltas` exists but is
    /// not yet wired to any gap-width computation here).
    pub line_start_offset_emu: i64,
    /// This **shape's** own resolved vertical text offset, in EMU, added
    /// to every line's own baseline (`xenon_core::text::TextInsets` top
    /// inset plus vertical-anchor centering — `xenon_core::render::
    /// build_glyph_runs`). `0` reproduces this type's pre-inset behavior
    /// exactly (first line's baseline at `1 * ppem` below the shape's own
    /// top edge). Unlike [`Self::line_start_offset_emu`], which is
    /// per-*line* and only read when starting a new line, this is a single
    /// per-*shape* constant every line of the shape carries identically —
    /// `paint_glyph_run` folds it into each fresh baseline it computes, and
    /// a continuing same-line run inherits it through the shared baseline
    /// it is handed, so it is never double-applied within one line.
    pub line_top_offset_emu: i64,
    /// Paint this run on the baseline **already computed for a different
    /// [`Self::line_index`] of the same shape**, instead of deriving one
    /// from this entry's own `line_index`/[`Self::sz_centipt`]/
    /// [`Self::line_top_offset_emu`]. `None` for every ordinary text run
    /// — byte-identical to this type's pre-override behavior — and
    /// `Some(n)` only for a mark that must sit on a real line's baseline
    /// *without* joining that line's own pen flow.
    ///
    /// **The one producer today is `a:buChar` bullets**
    /// (`xenon_core::render::build_glyph_runs`'s own bullet pass). A
    /// bullet deliberately carries a synthetic `line_index` one past its
    /// shape's own highest real one, so `crate::render`'s own
    /// "consecutive entries sharing a `line_index` continue one pen" rule
    /// can never fire between a bullet and the text it marks (see
    /// [`Self::line_index`], and that pass's own doc comment for the
    /// sideways-shifted-body-text regression the synthetic index exists
    /// to avoid). That index used to be paid for by solving
    /// [`crate::render::paint_glyph_run`]'s own `(line_index + 1) *
    /// sz_emu + line_top_offset_emu` baseline formula backwards in exact
    /// EMU — which does **not** reproduce the painter's own arithmetic,
    /// because the painter evaluates that formula in *integer device
    /// pixels*: its own `ppem` is an already-rounded
    /// `emu_to_px_scaled(sz_emu, scale_fx)`. The exact-EMU solve and the
    /// rounded-pixel evaluation drift apart by `(bullet_line_index -
    /// text_line_index) * (round(ppem) - ppem)` — an error that grows
    /// with how many lines the shape has, because the bullet's own
    /// synthetic index does. Measured on `Test_Examples/pptx/
    /// poi_aptia.pptx` slide 3 (20pt text: a true 26.667px em rounded to
    /// 27, nine lines between the bullet's own index and its text's) it
    /// seated every bullet a full 3px below the baseline of the line it
    /// marked, where a real PowerPoint export of that same slide seats
    /// the mark's own ink within a pixel of the text's. Naming the line
    /// to *share* a baseline with, rather than re-deriving one, drops the
    /// multiply-by-a-synthetic-index entirely, so it cannot drift at any
    /// scale — and needs no render scale on the producing side, which
    /// `xenon_core`'s own scale-independent resolve pass does not have.
    ///
    /// Resolved by `crate::render`'s own paint loop rather than by
    /// [`crate::render::paint_glyph_run`] itself: the loop already
    /// records the baseline each line actually painted at, and feeds the
    /// named one back in through the very same `shared_baseline_y`
    /// parameter a continuing same-line run arrives on. That shares the
    /// *baseline* without sharing the *pen* — precisely the asymmetry a
    /// bullet needs, and the reason this is a line reference rather than
    /// a second pre-solved offset. A reference to a line that has not
    /// painted yet (or does not exist at all) falls back to the ordinary
    /// formula rather than failing, the same "degrade, don't panic"
    /// posture every other resolver-absence case in this crate takes;
    /// producers append bullets after every real run of their own shape,
    /// so in practice the named line is always already recorded.
    pub baseline_from_line_index: Option<u32>,
    /// Every glyph, in shaped (visual) order, EMU-space advances/offsets
    /// (`xenon_layout::shape::ShapedGlyph::to_emu`).
    pub glyphs: Vec<ShapedGlyphEmu>,
    /// This run's own resolved `a:rPr/a:effectLst/a:outerShdw` text
    /// shadow (`xenon_core::text::ResolvedTextRun::shadow`, authored
    /// directly on the run or inherited through the placeholder/master
    /// text-style chain — that field's own doc comment has the full
    /// three-tier account), or `None` for the overwhelmingly common case
    /// of a run with no shadow at all. Reuses [`ShadowPaint`] verbatim —
    /// the identical backend-agnostic, still-EMU paint-parameter shape
    /// [`Self`]'s own shape-level sibling (`crate::render::paint_scene`'s
    /// own `shadows` parameter) already established, not a new type: a
    /// run-level `a:outerShdw` and a shape-level one share the exact same
    /// ECMA element and the exact same `color`/`dx_emu`/`dy_emu`/
    /// `blur_emu` shape, so painting one is `crate::render::
    /// paint_glyph_run`'s own per-glyph sibling of `crate::render::
    /// paint_outer_shadow`, not a parallel mechanism. `crate::render::
    /// paint_glyph_run` paints this immediately BEFORE this glyph's own
    /// real fill, the identical "shadow under the real content" ordering
    /// `paint_outer_shadow`'s own doc comment already establishes for
    /// shapes. `None` paints nothing extra, byte-identical to this type's
    /// pre-shadow behavior.
    pub shadow: Option<ShadowPaint>,
    /// This run's `a:reflection` text effect ([`ReflectionPaint`]), or `None` (every run but a Treck-style title): [`crate::render::paint_glyph_run`] paints the mirrored, faded copy of each
    /// glyph immediately before the glyph itself, after its shadow. Only an upright, unwarped run draws one.
    pub reflection: Option<ReflectionPaint>,
    /// This run's linear-gradient fill ([`TextGradientPaint`]), or `None` for a run filled with [`Self::color`] (or with [`Self::text_image`], which wins): the glyphs are
    /// filled through one gradient laid over the run's whole line.
    pub text_gradient: Option<TextGradientPaint>,
    /// This run's own resolved `a:rPr/a:highlight` color
    /// (`xenon_core::text::ResolvedTextRun::highlight`), or `None` for
    /// the overwhelmingly common case of a run with no highlight at all.
    ///
    /// `Some(color)` makes [`crate::render::paint_glyph_run`] fill one
    /// opaque rect **behind** this run's own glyphs before painting them
    /// — spanning the run's own total glyph advance horizontally, and
    /// the painted face's own ascent-to-descent band vertically
    /// ([`crate::glyph::vertical_metrics`]), the same band a text
    /// selection covers. It rides [`Self::baseline_shift_pct1000`] along
    /// with the glyphs it sits behind, exactly as [`Self::underline`]/
    /// [`Self::strike`] already do — a superscripted highlighted run's
    /// box must follow its own raised glyphs, not stay on the line's
    /// shared baseline.
    ///
    /// **Why a run-level field and not a shape-level fill**: ECMA
    /// authors `a:highlight` on `a:rPr`, so one paragraph routinely
    /// carries several differently-highlighted spans (real corpus proof:
    /// `Test_Examples/pptx/poi_highlight-test-case.pptx` slide1 puts a
    /// green span and a navy span inside one table cell's single
    /// paragraph, and two more inside each of two text boxes). Only the
    /// per-run entries this type already is can express that.
    ///
    /// `None` paints nothing extra, byte-identical to this type's
    /// pre-highlight behavior.
    pub highlight: Option<Rgba8>,
    /// A **synthesized** outline to paint for this run's glyphs instead of
    /// asking [`Self::font_bytes`] for them
    /// ([`SymbolBulletOutline`] — one `a:buChar` bullet whose `a:buFont`
    /// names a symbol font this engine bundles no file for, drawn as
    /// geometry). `None` — every ordinary text run, and every bullet whose
    /// mark a real bundled glyph already covers — paints exactly as this
    /// type always has, byte-identical.
    ///
    /// Set on the **run**, not the glyph, because that is the granularity
    /// the decision is actually made at: `xenon_core::render::
    /// build_glyph_runs` emits one whole `GlyphRunPaint` per bullet mark,
    /// so a run either *is* a synthesized symbol bullet or is not.
    /// [`Self::glyphs`] still carries one entry (advance bookkeeping stays
    /// uniform with every other run); its `glyph_id` is not looked up.
    pub symbol_bullet: Option<&'static SymbolBulletOutline>,
    /// This run's own WordArt text warp band (`a:bodyPr/a:prstTxWarp`,
    /// `xenon_core::text::ResolvedTextWarp`), or `None` — the
    /// overwhelmingly common case — for text this engine paints on its
    /// ordinary straight baseline, byte-identical to this type's
    /// pre-warp behavior.
    ///
    /// `Some(warp)` makes [`crate::render::paint_glyph_run`] map every
    /// glyph outline point through [`TextWarpBand::map_y`] before it
    /// reaches [`transform_glyph_path_into_quad`], so the run's own line
    /// box is stretched into the band the preset's envelope carves out of
    /// the shape's rect. See [`TextWarpBand`] for the envelope itself.
    pub warp: Option<TextWarpBand>,
    /// This run's own `a:rPr/a:blipFill` — the picture PowerPoint fills
    /// each of this run's GLYPHS with, instead of a flat
    /// [`Self::color`] — as still-undecoded source bytes plus the same
    /// [`ImageCrop`] every shape-level picture fill already carries.
    /// `None`, for every run whose text is a plain solid color, paints
    /// exactly as this type always has.
    ///
    /// `Arc` rather than a bare `Vec<u8>`: ECMA authors `a:blipFill` per
    /// run, and a WordArt paragraph routinely gives every one of its runs
    /// the *same* embedded picture (`Test_Examples/pptx/
    /// lo_oox_tdf139618_WordArtBitmapFill.pptx` slide1 authors the
    /// identical `r:embed` on both of its runs and on its
    /// `a:endParaRPr`), so sharing one buffer keeps a many-run paragraph
    /// from carrying one whole copy of the image per run. Still `Eq`/
    /// `Clone`, so this type keeps both derives.
    pub text_image: Option<std::sync::Arc<TextImageFill>>,
}

/// One run's own `a:rPr/a:blipFill` source, as [`GlyphRunPaint::
/// text_image`] carries it: the undecoded embedded part bytes plus the
/// crop/tile/alpha parameters resolved off the same `a:blipFill` element.
///
/// Deliberately **undecoded** at this layer, matching `crate::render::
/// paint_scene`'s own `images` parameter (`&[(ObjectId, Vec<u8>,
/// ImageCrop)]`) rather than the decoded [`ImagePaint`]: decoding is the
/// raster crate's own job and happens once per painted run, through the
/// identical [`crate::render`] decoder chain every shape-level picture
/// fill already rides, so a run fill can never disagree with a shape fill
/// about which decoder wins for a given byte stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextImageFill {
    /// The embedded part's own bytes, exactly as the package stores them.
    pub bytes: Vec<u8>,
    /// The same crop/tile/grayscale/alpha parameters a shape-level
    /// `a:blipFill` resolves to — `a:tile` in particular, which is what
    /// makes the glyphs show a repeating pattern rather than one stretched
    /// copy of the picture.
    pub crop: ImageCrop,
}

/// Which ECMA-376 preset text warp (`a:bodyPr/a:prstTxWarp@prst`) a
/// [`TextWarpBand`] evaluates — deliberately **only the presets this
/// engine has actually verified against a real PowerPoint export**, not
/// the full forty-entry table.
///
/// Every other `@prst` value resolves to no warp at all upstream
/// (`xenon_core::text::resolve_slide_text_warps`), so an unmodeled preset
/// keeps rendering exactly as it did before warps existed — a straight
/// baseline at the run's own authored size — rather than being
/// approximated by a neighbouring preset's envelope. See that function's
/// own doc comment for why an unmodeled preset must fall all the way back
/// rather than partway.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWarpPreset {
    /// `textDeflateInflate` — a two-band envelope: the first paragraph's
    /// line box is squeezed towards the rect's top edge in the middle and
    /// released towards the edges, the second paragraph's takes whatever
    /// height is left. See [`TextWarpBand::envelope_at`] for the exact
    /// curves and the PowerPoint measurements they were checked against.
    DeflateInflate,
    /// `textWave1` — one band of constant height carried bodily up and
    /// down by **one** full wave period across the rect's width, the
    /// trough a quarter of the way in. See [`TextWarpBand::envelope_at`].
    Wave1,
    /// `textWave2` — [`TextWarpPreset::Wave1`]'s own wave with the sign
    /// reversed: the crest a quarter of the way in, the trough three
    /// quarters.
    Wave2,
    /// `textDoubleWave1` — [`TextWarpPreset::Wave1`]'s band and wave with
    /// **two** periods across the rect's width instead of one.
    DoubleWave1,
    /// `textWave4` — [`TextWarpPreset::DoubleWave1`] with the sign
    /// reversed, the same way [`TextWarpPreset::Wave2`] reverses
    /// [`TextWarpPreset::Wave1`]. (ECMA's own name for PowerPoint's
    /// "Double Wave 2".)
    Wave4,
    /// `textCanUp` — one band of constant height, flush with the rect's
    /// top at the horizontal centre and sagging towards both edges, so
    /// the line arches up over the middle of the shape.
    CanUp,
    /// `textCanDown` — [`TextWarpPreset::CanUp`] mirrored top to bottom:
    /// the band is flush with the rect's **bottom** at the centre and
    /// rises towards both edges, so the line dips in the middle.
    CanDown,
    /// `textTriangle` — one band on the rect's bottom edge whose top edge
    /// is a tent: `a * h` below the rect's top at either side edge, flush
    /// with it at the horizontal centre, straight between (`a = adj /
    /// 100000`). Measured in PowerPoint on a row of capital H's: top =
    /// `a * h * |2t - 1|`, bottom = `h`, at `adj` 25000, 50000 and 75000.
    Triangle,
    /// `textTriangleInverted` — one band flush with the rect's top whose
    /// bottom edge is a point: `a * h` down at either side edge, the
    /// rect's bottom at the centre, straight between: bottom = `h * (1 -
    /// (1 - a) * |2t - 1|)`, `a = adj / 100000`, measured at `adj` 0,
    /// 25000, 50000, 75000 and 100000 (where it is the rect's whole
    /// height, a plain band).
    TriangleInverted,
    /// `textRingInside` -- NOT a band: the line is wrapped once round a ring seen from slightly above. Its two guide paths are the same full ellipse (half-width `w / 2`,
    /// half-height `r = a h / 2`, `a = adj / 100000` pinned to 0.5..0.99), one against the rect's top (centre `r` down) and one against its bottom (centre `h - r`), both starting at
    /// the left vertex and running over the TOP first. A point `u` of the way along the line and `v` of the way down its ink sits `u` of the way along the ellipse's perimeter BY ARC
    /// LENGTH, `v` of the way from the top ellipse's point to the bottom one's: the first half of the text stands on the far arc (rows `0..h - 2r` at the centre), the second half
    /// comes back along the near arc (rows `2r..h`) right to left, so it reads mirrored. "The line" is its letters' INK from the first letter's left edge to the last one's
    /// right edge, a leading or trailing space counting for its whole advance (`" IIII "` is spread over six advances, `"IIII"` over the four bars). Measured in PowerPoint
    /// (`tools/ppt-calibration/gen_warp_decks.py` with `warp_cases_ring.json`, `report_warp_ring.py`: rows of `I` and `.`): band height `h - 2r` = 121 / 61 / 151 / 3 px in a
    /// 300 px frame at `adj` 60000 (the default) / 80000 / 50000 / 99000, 81 px in a 200 px one, the bars evenly spaced along the arc (not in angle, not in x); with
    /// PowerPoint's own span per path the engine's render of the lab is 1.6 to 4.0 grey levels (mean absolute) from the export, 15 to 54 before. See [`RingWarp`].
    RingInside,
    /// `textRingOutside` -- [`TextWarpPreset::RingInside`] run the other way round: under the BOTTOM first, so the first half of the text reads normally on the near arc and the
    /// second half comes back mirrored along the far one.
    RingOutside,
}

/// One period of the wave [`TextWarpPreset::Wave1`] and its three siblings carry their band along, at `u` periods from the rect's left edge, in units of the band's inset `y1`:
/// ECMA-376's own guide path, the single cubic Bezier `(0, y1) (w/3, y1 - dy2) (2w/3, y1 + dy2) (w, y1)` with `dy2 = y1 * 10 / 3`. Its control points are evenly spaced across,
/// so `x` is linear in the parameter and the curve is the cubic `10 p (1 - p) (2p - 1)` in `x`: zero at both ends and the middle, `-0.962` (up) at `p = 0.211` and `+0.962` at
/// `p = 0.789` -- not the two parabolic half-periods (`-1` at a quarter, `+1` at three quarters) this was first fitted as from one slide's glyph tops. Measured in PowerPoint
/// on sixteen upright bars (`tools/ppt-calibration/report_warp_bars.py`): the bars' ends sit on this curve to 0.2 px in a 297 x 97 px frame and to 0.5 px in a 700 x 300 one,
/// where the parabola pair is up to 1.4 px off.
///
/// Periodic past either rect edge, so a point a side bearing outside the rect continues the wave.
fn wave_at(u: f32) -> f32 {
    let p = u - u.floor();
    10.0 * p * (1.0 - p) * (2.0 * p - 1.0)
}

/// [`TextWarpPreset::Wave1`] and its three siblings' shared band: a constant-height band whose own edges sit `y1` inside the rect's top and bottom, displaced bodily by
/// `y1 * wave_at` as the wave runs through `periods` periods across the rect's width. `y1 = pin(0, adj, max_adj) * h / 100000`, ECMA's own pin: 20000 for the one-period
/// presets, 12500 for the two-period ones.
///
/// `sign` is `+1` for the two presets whose wave rises first (`textWave1`, `textDoubleWave1`) and `-1` for the two that dip first (`textWave2`, `textWave4`).
fn wave_band(
    x: f32,
    frame_w: f32,
    frame_h: f32,
    adj: i32,
    max_adj: i32,
    periods: f32,
    sign: f32,
) -> (f32, f32) {
    let h = frame_h;
    #[allow(clippy::cast_precision_loss)]
    let y1 = adj.clamp(0, max_adj) as f32 * h / 100_000.0;
    let t = if frame_w > 0.0 { x / frame_w } else { 0.0 };
    let d = sign * y1 * wave_at(t * periods);
    (y1 + d, h - y1 + d)
}

/// Where a WordArt line narrower than its shape's widest line sits across the frame. PowerPoint stretches the WIDEST line's ink over the whole frame and gives every other line
/// the same scale, placed by its paragraph's own `a:pPr@algn` -- measured on `tools/ppt-calibration/gen_warp_decks.py`: "IIII" over "HHHHHH" has its four bars at 0..163 px
/// of a 700 px frame for `l` and for `just`, in the middle for `ctr`, at 537..700 for `r`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWarpAlign {
    /// `l`, `just`, and the kinds this engine has no measurement for.
    Left,
    /// `ctr`.
    #[default]
    Centre,
    /// `r`.
    Right,
}

/// One run's own line-box-to-envelope mapping: which band of which preset
/// warp the run's line occupies, and the shape-relative geometry needed to
/// evaluate that band's two bounding curves.
///
/// Held as integers, never `f32`, so [`GlyphRunPaint`] keeps deriving
/// [`Eq`] (and so two renders of the same deck agree bit for bit —
/// LR-INV-2). The floating-point evaluation happens once per glyph inside
/// [`crate::render::paint_glyph_run`], from these integers plus the
/// shape's own local frame size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextWarpBand {
    /// Which preset's envelope to evaluate.
    pub preset: TextWarpPreset,
    /// The preset's own `adj` guide, from `a:prstTxWarp/a:avLst/
    /// a:gd[@name="adj"]/@fmla="val N"` — ECMA `ST_AdjAngle`-style
    /// thousandths of a percent, so the fixture's `val 24108` arrives here
    /// as `24_108`. The preset's own default (`35_000` for
    /// [`TextWarpPreset::DeflateInflate`]) is substituted upstream when the
    /// shape authors no `a:avLst` entry, so this is always a real value.
    pub adj: i32,
    /// Which band of the preset's envelope this run's own line occupies,
    /// 0-based from the top. `textDeflateInflate` has two.
    pub band: u8,
    /// Where this line sits across the frame when it is not the shape's widest one ([`TextWarpAlign`]).
    pub align: TextWarpAlign,
    /// The shape's own authored size (`a:xfrm/a:ext`), EMU, or `(0, 0)` when the producer has none: what PowerPoint's own guide-path arithmetic starts from
    /// ([`GuidePath::cut_short`], which turns on the last bit of a path's length).
    pub frame_emu: (i64, i64),
}

/// The em-square denominator [`SymbolBulletOutline`]'s coordinates are
/// expressed in — the same 2048 units/em a TrueType `head.unitsPerEm`
/// conventionally uses, so an outline measured against a real symbol
/// font's own units transfers across without rescaling, and so the values
/// stay exact integers (LR-INV-2 determinism, and what lets
/// [`GlyphRunPaint`] keep deriving [`Eq`]).
pub const SYMBOL_BULLET_UNITS_PER_EM: i32 = 2048;

/// One synthesized bullet mark's own outline, in em-normalized glyph
/// space — the geometry this engine paints in place of a symbol-font
/// glyph it has no font file for.
///
/// **Coordinate frame**, identical to a TrueType glyph's own: `x` runs
/// right from the run's pen origin, `y` runs **up** from the text
/// baseline, and both are in `1/`[`SYMBOL_BULLET_UNITS_PER_EM`] of an em.
/// `crate::render::symbol_bullet_path_at` is what maps this onto device
/// pixels at the run's own `ppem`, so one outline serves every font size
/// without a second set of numbers.
///
/// **Straight-line contours only.** Every mark this is used for so far is
/// a polygon (an arrowhead, a square); a future curved one would want a
/// segment enum here rather than a point list, and that is a deliberate
/// "add it when a real mark needs it" limit, not an oversight.
///
/// **Nonzero winding**, matching [`GlyphPath`]'s own fill rule: a hole
/// (`crate::render`'s `fill_glyph_path` fills with
/// `tiny_skia::FillRule::Winding`) must be wound **opposite** to the
/// contour that encloses it, exactly as a real font's counters are. Each
/// contour is closed implicitly — do not repeat the first point.
///
/// **This type is a vehicle, not a mapping.** It carries one *measured*
/// reproduction of one specific glyph. It does not, and cannot, tell any
/// caller what glyph an arbitrary symbol-font codepoint denotes — see
/// `xenon_core::fonts::known_symbol_font_bullet_outline`'s own doc
/// comment for that limit stated at the table itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SymbolBulletOutline {
    /// The closed contours, in paint order.
    pub contours: &'static [&'static [(i32, i32)]],
    /// The mark's own horizontal advance, same units as
    /// [`Self::contours`]. A bullet mark is emitted on a synthetic
    /// `line_index` of its own with nothing after it, so nothing visible
    /// depends on this today — it is carried real rather than zeroed so
    /// the run's pen bookkeeping in `crate::render::paint_glyph_run`
    /// stays honest if that ever changes.
    pub advance: i32,
}

/// A decoded raster image ready to paint into a shape's own resolved
/// device-space quad (`p:pic`'s own `a:blipFill`/`a:blip@r:embed` —
/// SPEC-17 MEDIA-REQ-1's raster-image row, promoted from "not decoded"
/// to "decoded" for PNG only, `docs/decisions/
/// media-intake-001-png-raster-decode.md`; `crate::image::decode_png`
/// is what actually produces one of these, this type is purely the
/// already-decoded paint-parameter shape, same "resolve/decode
/// elsewhere, backend just paints" split [`GlyphPath`] already
/// establishes for glyph outlines).
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePaint {
    /// Pixel width.
    pub width: u32,
    /// Pixel height.
    pub height: u32,
    /// **Premultiplied** RGBA8, row-major top-down, `width * height * 4`
    /// bytes — `tiny_skia::PixmapRef::from_bytes`'s own required layout
    /// (straight alpha, [`Rgba8`]'s own posture everywhere else in this
    /// crate, is converted to premultiplied once, at
    /// [`crate::image::decode_png`], not carried around straight and
    /// premultiplied late).
    pub premultiplied_rgba: Vec<u8>,
    /// `p:blipFill/a:srcRect`, already resolved and defaulted by the
    /// caller ([`ImageCrop::NONE`] when the picture authors no crop at
    /// all) — the source-rectangle half of the map [`image_pattern_paint`]
    /// builds onto a shape's own device-space quad. This crate owns its
    /// own copy of the crop shape rather than depending on
    /// `xenon_model::tree::SrcRect` directly, the same "backend-agnostic
    /// local type, converted field-by-field at the caller boundary"
    /// posture [`Rgba8`] already takes relative to
    /// `xenon_layout::color::ResolvedColor` — this crate sits below
    /// `xenon-model` in the locked layering (ARCH-REQ-1) and cannot
    /// depend on it.
    pub crop: ImageCrop,
    /// [`ImageCrop::tile`], **resolved** to this render's own device
    /// pixels — the repeat period of a tiled picture fill, in 1/256-px
    /// units (`SUBPX_UNITS_PER_PX`; integers, not floats, so this struct
    /// stays `Eq` and the value stays exactly determined, and 1/256 px is
    /// finer than any visible antialiasing step). `None` — every
    /// stretched fill, i.e. almost every picture — leaves
    /// [`image_pattern_paint`] on its pre-existing single-stretch map.
    ///
    /// Resolved at decode time (`crate::render::decode_paintable_image`)
    /// rather than here, because it needs two things this struct's own
    /// producers do not have: the caller's `scale_fx`, and the image
    /// bytes' own declared physical resolution
    /// ([`crate::image::image_density`] — ECMA's tile period is the
    /// image's *native* size, not its pixel count at an assumed 96 DPI;
    /// see that type's doc comment for the measurement).
    pub tile_px: Option<ImageTilePx>,
}

/// [`ImagePaint::tile_px`]'s own shape: one tiled picture fill's resolved
/// repeat period and phase, in 1/256-px device units
/// (`xenon_layout::math::SUBPX_UNITS_PER_PX`).
///
/// Integer rather than `f32` for two reasons: it keeps [`ImagePaint`]'s
/// own `PartialEq` comparisons exact for tests, and it matches the
/// "integers all the way to the rasterizer boundary" posture the rest of
/// this crate's geometry already has (LR-INV-2 determinism). A 1/256
/// quantum divides exactly to `f32` for any magnitude below 2^24, so the
/// conversion at the shader boundary introduces no rounding of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageTilePx {
    /// One tile's own device width, 1/256 px. Always `> 0` when this
    /// struct exists at all — a period that resolves to zero or less is
    /// dropped back to `None` by the producer rather than carried here.
    pub w_subpx: i64,
    /// One tile's own device height, 1/256 px. Always `> 0`.
    pub h_subpx: i64,
    /// `a:tile@tx`, the grid's own horizontal phase offset from the
    /// shape's top-left corner, 1/256 px. Commonly `0`.
    pub tx_subpx: i64,
    /// `a:tile@ty`, the same for the vertical phase. Commonly `0`.
    pub ty_subpx: i64,
}

/// [`ImagePaint::crop`]'s own shape — four `ST_Percentage` insets in
/// Pct1000 (100_000 = 100%), each measured inward from that side of the
/// *source image's own pixel bounds*. A field can be negative (the crop
/// rectangle extends past the source image's own edge on that side);
/// [`RasterBackend::fill_quad_image`] gives that out-of-bounds overhang
/// *decal* semantics — the overhang region is left unpainted, matching
/// PowerPoint ([`image_decal_subquad`]) — while the ellipse and polygon
/// variants still fill it via `image_pattern_paint`'s own `SpreadMode::Pad`
/// nearest-edge clamp (see [`RasterBackend::fill_quad_ellipse_image`]'s/
/// [`RasterBackend::fill_quad_polygon_image`]'s own scope notes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageCrop {
    /// Left inset, Pct1000 of the source image's own width.
    pub l_pct1000: i32,
    /// Top inset, Pct1000 of the source image's own height.
    pub t_pct1000: i32,
    /// Right inset, Pct1000 of the source image's own width.
    pub r_pct1000: i32,
    /// Bottom inset, Pct1000 of the source image's own height.
    pub b_pct1000: i32,
    /// `p:blipFill/a:blip/a:grayscl`'s own resolved presence
    /// (`xenon_model::tree::Picture::grayscale`/`xenon_core::theme::
    /// shape_blip_fill_grayscl`) — despite this struct's own name, it is
    /// the one place a picture's per-instance, non-pixel paint parameters
    /// already thread end to end (crop was the original, and only, such
    /// parameter; this is its first sibling, not a second parallel
    /// mechanism — see [`crate::image::apply_grayscale`]'s own doc
    /// comment for the actual pixel transform this flag triggers, applied
    /// once, at the same paint-time call site that already sets
    /// [`ImagePaint::crop`] from this same struct). `false` — the
    /// overwhelmingly common case — leaves decoded pixels untouched,
    /// REL-REQ-5.
    pub grayscale: bool,
    /// A shape's own `p:spPr/a:blipFill/a:tile` repeat parameters, read
    /// **verbatim from the XML** (`xenon_core::theme::
    /// shape_blip_fill_tile`) and still unresolved — the picture-fill
    /// counterpart of the slide-background `a:tile` this crate already
    /// paints ([`crate::render::paint_tiled_background`]). `None`, the
    /// overwhelmingly common case, is every picture fill that authors
    /// `a:stretch` or no `EG_FillModeProperties` child at all: the image
    /// stretches once across the shape, exactly as before.
    ///
    /// Carried here, on the *crop* struct, for the reason that struct's
    /// own doc comment already gives: this is the one channel a
    /// picture's per-instance, non-pixel paint parameters thread end to
    /// end from `xenon-core`. It is deliberately still the authored form
    /// — resolving it to a device-pixel period needs the render scale
    /// and the image's own declared DPI, neither of which exists at the
    /// layer that fills this in; that second half is
    /// [`ImagePaint::tile_px`], computed once at decode time.
    pub tile: Option<BgTileInfo>,
    /// `a:blip/a:alphaModFix@amt` (`xenon_model::tree::Picture::
    /// alpha_mod_fix_pct1000`) — a whole-image opacity multiplier in
    /// Pct1000, `100_000` meaning fully opaque, i.e. unchanged. The
    /// third per-instance, non-pixel paint parameter this struct carries
    /// alongside `grayscale` and `tile`, for the reason its own doc
    /// comment already gives.
    ///
    /// `100_000` is the identity and the default everywhere
    /// ([`ImageCrop::NONE`]), so every picture that authors no
    /// `a:alphaModFix` paints exactly as before.
    pub alpha_pct1000: i32,
}

impl ImageCrop {
    /// No crop, no color transform, no tiling — every side `0`,
    /// `grayscale: false`, `tile: None`; the full source image paints
    /// exactly as decoded, stretched once.
    /// [`ImageCrop::default`] is identical; named explicitly so a caller
    /// site reads as "deliberately uncropped," not "forgot to set crop."
    pub const NONE: Self = Self {
        l_pct1000: 0,
        t_pct1000: 0,
        r_pct1000: 0,
        b_pct1000: 0,
        grayscale: false,
        tile: None,
        alpha_pct1000: 100_000,
    };
}

/// Hand-written rather than derived: `alpha_pct1000`'s identity is
/// `100_000` (fully opaque), not `0` (fully transparent), so a derived
/// `Default` would silently make every defaulted crop paint nothing.
/// [`ImageCrop::NONE`]'s own doc comment promises `default()` is
/// identical to it, and this is what keeps that true.
impl Default for ImageCrop {
    fn default() -> Self {
        Self::NONE
    }
}

/// A slide background `a:blipFill`'s own `a:tile` repeat parameters —
/// ECMA-376 `CT_TileInfoProperties`, resolved by `xenon_core::theme::
/// bg_blip_fill_tile` (that crate's own identically-shaped, identically-
/// named type; this is the "backend-agnostic local type, converted
/// field-by-field at the caller boundary" copy [`ImageCrop`]'s own doc
/// comment already establishes the posture for, since this crate sits
/// below `xenon-core` in the locked layering, ARCH-REQ-1, and cannot
/// depend on it directly). Consumed only by [`crate::render::
/// paint_tiled_background`] — unlike [`ImageCrop`], this type is not part
/// of [`ImagePaint`] itself or the [`RasterBackend`] trait's own
/// vocabulary; `fill_quad_image` has no tiling primitive of its own, so
/// the tile grid is built one quad-sized [`RasterBackend::fill_quad_image`]
/// call at a time, one layer up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgTileInfo {
    /// `a:tile@sx`, `ST_Percentage`/Pct1000 (`100_000` = 100%) — the
    /// image's own native pixel width, scaled, is one tile's own width.
    pub sx_pct1000: i32,
    /// `a:tile@sy`, the same `sx_pct1000` shape for tile height.
    pub sy_pct1000: i32,
    /// `a:tile@tx`, `ST_Coordinate` EMU — the first tile's own horizontal
    /// phase offset from the canvas origin.
    pub tx_emu: i64,
    /// `a:tile@ty`, the same `tx_emu` shape for the vertical phase.
    pub ty_emu: i64,
}

/// A slide background `a:blipFill`'s own `a:stretch/a:fillRect` inset —
/// ECMA-376 §20.1.8.55's `a:fillRect` (`CT_RelativeRect`), resolved by
/// `xenon_core::theme::bg_blip_fill_fill_rect`/`bg_style_slot_blip_fill_rect`
/// (that crate's own identically-shaped, identically-named type; the same
/// "backend-agnostic local type, converted field-by-field at the caller
/// boundary" copy [`BgTileInfo`]'s own doc comment already establishes the
/// posture for, since this crate sits below `xenon-core` in the locked
/// layering, ARCH-REQ-1, and cannot depend on it directly).
///
/// **Not [`ImageCrop`]'s own kind of inset**: `a:srcRect` (`ImageCrop`)
/// crops the *source image's own pixel bounds* before that already-cropped
/// window is stretched to fill the destination. This type insets the
/// **destination rectangle** itself — the canvas's own bounding box shrinks
/// by these four percentages first, and then the *entire, uncropped*
/// (decoded) image stretches to fill whatever is left, leaving the outer
/// margin showing whatever was already painted underneath (this struct's
/// one real caller, [`crate::render::paint_scene`]'s own background-image
/// branch, has already painted that margin with the slide's own solid
/// `background` color by the time this runs). See
/// [`crate::render::bg_fill_rect_quad`] for the exact quad this shrinks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgFillRect {
    /// `a:fillRect@l`, `ST_Percentage`/Pct1000 (`100_000` = 100%) inset
    /// from the destination rect's own left edge, defaulting to `0`.
    pub l_pct1000: i32,
    /// `a:fillRect@t`, the same `l_pct1000` shape for the top edge.
    pub t_pct1000: i32,
    /// `a:fillRect@r`, the same `l_pct1000` shape for the right edge.
    pub r_pct1000: i32,
    /// `a:fillRect@b`, the same `l_pct1000` shape for the bottom edge.
    pub b_pct1000: i32,
}

impl BgFillRect {
    /// No inset — every side `0` — reproduces this crate's pre-existing,
    /// unconditional full-canvas background-image stretch exactly. Also
    /// what a degenerate/adversarial input (e.g. `l + r >= 100_000`)
    /// normalizes back to, both at `xenon_core::theme::
    /// bg_blip_fill_fill_rect` (the common real-file path) and defensively
    /// again inside [`crate::render::bg_fill_rect_quad`] itself (REL-REQ-5:
    /// never a negative-size or panicking rect, for any caller that builds
    /// a [`BgFillRect`] directly rather than through that resolver).
    pub const ZERO: Self = Self {
        l_pct1000: 0,
        t_pct1000: 0,
        r_pct1000: 0,
        b_pct1000: 0,
    };
}

/// An `a:blip/a:duotone` recolor effect, already fully resolved to its own
/// two endpoint sRGB colors — ECMA-376 §20.1.8.23, resolved by
/// `xenon_core::theme::bg_style_slot_blip_duotone` (that crate's own
/// `ResolvedDuotone`; this is the "backend-agnostic local type, converted
/// field-by-field at the caller boundary" copy [`BgTileInfo`]/
/// [`BgFillRect`] already establish the posture for, since this crate sits
/// below `xenon-core` in the locked layering, ARCH-REQ-1, and cannot
/// depend on it directly). All `phClr` substitution and the whole
/// `a:shade`/`a:tint`/`a:hueMod`/`a:satMod`/`a:lumMod` transform chain
/// have already run by the time a value of this type exists — this crate
/// never resolves a color.
///
/// **Not [`ImageCrop`]'s own kind of parameter, despite both being
/// per-instance image paint state**: `ImageCrop::grayscale` is a bare
/// presence bit for `a:grayscl`, whose output is fully determined by the
/// source pixel alone. A duotone additionally needs two authored colors,
/// which is why it travels as its own typed value rather than as another
/// `ImageCrop` field. The two effects share their *luminance* definition
/// exactly (one BT.601 integer formula, see [`crate::image::apply_duotone`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duotone {
    /// The color a source pixel of luminance `0` (black) paints.
    pub color1: Rgba8,
    /// The color a source pixel of luminance `255` (white) paints.
    pub color2: Rgba8,
}

/// One shape's resolved outer drop shadow (`a:outerShdw`, whether authored
/// directly in `p:spPr/a:effectLst` or reached through `p:style/
/// a:effectRef` into the theme's `a:effectStyleLst` — resolved by
/// `xenon_core::theme::resolve_shape_effect_shadow_full`; this is the
/// "backend-agnostic local type, converted field-by-field at the caller
/// boundary" copy [`BgTileInfo`]'s own doc comment establishes the posture
/// for, since this crate sits below `xenon-core` in the locked layering,
/// ARCH-REQ-1). Offsets/blur stay in EMU (not device px) so the render
/// scale `k` applies at paint time via the same `scale_fx` every other
/// resolved quantity uses — but as *subpixel* f32 px, never through the
/// integer `emu_to_px_scaled` rounding (a 2.4px offset must not become 2).
/// Consumed only by `crate::render::paint_outer_shadow`, not part of the
/// [`RasterBackend`] trait's own vocabulary: the shadow is painted as a
/// stack of plain [`RasterBackend::fill_quad`]/[`RasterBackend::
/// fill_quad_ellipse`] rings one layer up, no new backend primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowPaint {
    /// The resolved shadow color — alpha carries the authored `a:alpha`
    /// (e.g. 35% -> `a = 89`), the peak coverage deep inside the shadow.
    pub color: Rgba8,
    /// Horizontal offset, EMU (already `dist * cos(dir)` — the trig lives
    /// at the resolver, this crate only scales).
    pub dx_emu: i64,
    /// Vertical offset, EMU (already `dist * sin(dir)`; positive = down).
    pub dy_emu: i64,
    /// `a:outerShdw@blurRad`, EMU.
    pub blur_emu: i64,
    /// `a:outerShdw@sy`, Pct1000 (`100_000` = 100%, ECMA's default) --
    /// the shadow silhouette's own vertical scale about its alignment
    /// anchor.
    pub sy_pct1000: i32,
    /// `a:outerShdw@kx`, sixty-thousandths of a degree (`0` = none) -- the
    /// shadow silhouette's own x-shear about that same anchor.
    pub kx_60000ths: i64,
    /// Whether `@algn`'s vertical half is bottom (see
    /// `xenon_core::theme::ResolvedOuterShadow`'s own `algn_bottom` for why
    /// only the vertical half can matter to these two).
    pub algn_bottom: bool,
}

/// One run's resolved `a:reflection` TEXT effect (`xenon_core::theme::ResolvedReflection`, already scaled for the run's size by `xenon_core::render`): PowerPoint mirrors each line of the
/// run's text about its baseline and fades the copy with a linear alpha ramp ([`crate::render`]'s `paint_glyph_reflection`; the rule, measured on `tools/ppt-calibration/
/// gen_text_reflection_decks.py`, is rule 55 of `docs/PROGRESS.md`). Only a downward, bottom-aligned, flipped reflection reaches this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReflectionPaint {
    /// The blur radius, EMU, already scaled by the text-effect law of a run's shadow (`xenon_core::render::text_effect_scale_ppm`: sigma = a third of it).
    pub blur_emu: i64,
    /// The gap between the baseline and the top of the mirror image, EMU, already scaled by the run's size (`dist` x size in points x 11/192).
    pub gap_emu: i64,
    /// The fade length `L`, EMU: the line's baseline below the top of its line box, PowerPoint's ascent portion of the line (`xenon_core::text::line_box_ascent_ratio_at_spacing_pct1000` x the size).
    pub fade_len_emu: i64,
    /// `a:reflection@stA` / `@stPos` / `@endA` / `@endPos`, Pct1000: the ramp's alpha and position at its start and end (the alpha is held outside them).
    pub st_alpha_pct1000: i32,
    /// See [`Self::st_alpha_pct1000`].
    pub st_pos_pct1000: i32,
    /// See [`Self::st_alpha_pct1000`].
    pub end_alpha_pct1000: i32,
    /// See [`Self::st_alpha_pct1000`].
    pub end_pos_pct1000: i32,
    /// `a:reflection@sy` as a POSITIVE Pct1000 (`100_000` a mirror of the text's own height, `90_000` nine tenths of it): the mirror image's vertical scale.
    pub scale_pct1000: i32,
}

/// One run's resolved linear-gradient TEXT fill (`a:rPr/a:gradFill` with an `a:lin`; `xenon_core::render::run_text_gradient_paint`). PowerPoint runs the gradient over the
/// run's LINE, not glyph by glyph (rule 57 of `docs/PROGRESS.md`, measured on `tools/ppt-calibration/gen_text_gradient_decks.py` with four-band staircase gradients): across,
/// from the line's pen origin to the end of its last advance (every run of the line, leading and trailing spaces included); down, the line's own box, from
/// `line_ascent_emu` above the baseline to `line_descent_emu` below it (the tallest run's, 1.2 em for Arial); and over the whole FRAME for a line a WordArt warp bends, in
/// device space (the bands stay straight while the letters wave).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextGradientPaint {
    /// The gradient: stops already densified on PowerPoint's own blend law, and the angle.
    pub gradient: LinearGradient,
    /// The run's line-box ascent, EMU: the baseline's distance below the top of the line box.
    pub line_ascent_emu: i64,
    /// The run's line-box descent, EMU.
    pub line_descent_emu: i64,
}

/// A reflection's alpha ramp in DEVICE rows: `u` runs 0 -> 1 from `y_start` to `y_end`, the alpha is `st_alpha` up to `st_pos`, falls linearly to `end_alpha` at `end_pos` and stays there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionRamp {
    /// The device y where `u = 0`.
    pub y_start: f32,
    /// The device y where `u = 1`.
    pub y_end: f32,
    /// Alpha (0..=1) at and before `st_pos`.
    pub st_alpha: f32,
    /// `u` where the ramp starts falling.
    pub st_pos: f32,
    /// Alpha (0..=1) at and beyond `end_pos`.
    pub end_alpha: f32,
    /// `u` where the ramp stops falling.
    pub end_pos: f32,
}

impl ReflectionRamp {
    /// The ramp's alpha at device row centre `y`.
    #[must_use]
    pub fn alpha_at(&self, y: f32) -> f32 {
        let span = self.y_end - self.y_start;
        let u = if span > 0.0 {
            (y - self.y_start) / span
        } else {
            1.0
        };
        if u <= self.st_pos {
            self.st_alpha
        } else if u >= self.end_pos {
            self.end_alpha
        } else {
            self.st_alpha
                + (self.end_alpha - self.st_alpha) * (u - self.st_pos)
                    / (self.end_pos - self.st_pos)
        }
    }
}

/// One shape's resolved `a:glow` effect (`xenon_core::theme::
/// resolve_slide_glows`) -- the coloured halo PowerPoint paints OUTSIDE a
/// shape's own silhouette. Same "backend-agnostic local type, converted
/// field-by-field at the caller boundary" posture [`ShadowPaint`]'s own
/// doc comment establishes.
///
/// Two fields, because `a:glow` has exactly two: how far the halo reaches
/// and what colour it is. How it FADES across that reach is this crate's
/// model, measured in [`crate::render::paint_glow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlowPaint {
    /// The resolved glow colour -- alpha carries the authored `a:alpha`,
    /// the peak coverage just outside the shape's own edge.
    pub color: Rgba8,
    /// `a:glow@rad`, EMU.
    pub rad_emu: i64,
}

/// One shape's resolved `a:softEdge` effect (whether authored directly in
/// `p:spPr/a:effectLst` or reached through `p:style/a:effectRef` into the
/// theme's `a:effectStyleLst` — resolved by `xenon_core::theme::
/// resolve_shape_soft_edge_full`; the same "backend-agnostic local type,
/// converted field-by-field at the caller boundary" posture [`ShadowPaint`]'s
/// own doc comment already establishes). Unlike [`ShadowPaint`] this carries
/// no color at all — `a:softEdge` has exactly one attribute (`rad`, ECMA's
/// blur radius), no `EG_ColorChoice` child, so there is nothing else to
/// resolve. Consumed only by `crate::render::paint_soft_edge_fill`, not
/// part of the [`RasterBackend`] trait's own vocabulary — the effect is
/// painted as a stack of plain [`RasterBackend::fill_quad`]/
/// [`RasterBackend::fill_quad_ellipse`]/[`RasterBackend::fill_polygon`]
/// rings one layer up, no new backend primitive, the same posture
/// [`ShadowPaint`]'s own doc comment already states for its own ring stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoftEdgePaint {
    /// `a:softEdge@rad`, EMU — the blur radius, still in EMU so the render
    /// scale `k` applies at paint time (same posture as
    /// [`ShadowPaint::blur_emu`]).
    pub rad_emu: i64,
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

/// `a:prstDash@val` (App K B.10/`spec05.tex`'s own "Dash & arrowhead
/// reference" pinned table): the preset on/off run-length vocabulary,
/// each variant's [`Self::multiples`] giving its pattern in *line-width
/// multiples* — the pattern is scaled by the shape's own resolved stroke
/// width at raster time ([`sk_stroke`]), never a fixed device-pixel
/// length, so the same preset looks proportionally right at any stroke
/// width or render scale. `a:custDash` (arbitrary `ds`/`sp` pairs in
/// Pct1000 of width) is out of scope for this slice — only the eleven
/// named presets `spec05.tex` tabulates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashPattern {
    /// `val="solid"`, or absent (ECMA's own default) — no dash array at
    /// all, a plain continuous stroke.
    #[default]
    Solid,
    /// `1,3`.
    Dot,
    /// `4,3`.
    Dash,
    /// `8,3`.
    LgDash,
    /// `4,3,1,3`.
    DashDot,
    /// `8,3,1,3`.
    LgDashDot,
    /// `8,3,1,3,1,3`.
    LgDashDotDot,
    /// `3,1`.
    SysDash,
    /// `1,1`.
    SysDot,
    /// `3,1,1,1`.
    SysDashDot,
    /// `3,1,1,1,1,1`.
    SysDashDotDot,
}

impl DashPattern {
    /// This preset's on/off run lengths in line-width multiples
    /// (`spec05.tex`'s pinned table, transcribed verbatim), or `None` for
    /// [`Self::Solid`] — the "no dash array" case
    /// (`tiny_skia::Stroke::dash: None`).
    #[must_use]
    pub fn multiples(self) -> Option<&'static [f32]> {
        match self {
            DashPattern::Solid => None,
            DashPattern::Dot => Some(&[1.0, 3.0]),
            DashPattern::Dash => Some(&[4.0, 3.0]),
            DashPattern::LgDash => Some(&[8.0, 3.0]),
            DashPattern::DashDot => Some(&[4.0, 3.0, 1.0, 3.0]),
            DashPattern::LgDashDot => Some(&[8.0, 3.0, 1.0, 3.0]),
            DashPattern::LgDashDotDot => Some(&[8.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
            DashPattern::SysDash => Some(&[3.0, 1.0]),
            DashPattern::SysDot => Some(&[1.0, 1.0]),
            DashPattern::SysDashDot => Some(&[3.0, 1.0, 1.0, 1.0]),
            DashPattern::SysDashDotDot => Some(&[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
        }
    }
}

/// `a:ln`'s cap + join + dash, always read together from the same element
/// in practice — bundled into one type rather than independent
/// parameters on every stroke call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StrokeStyle {
    /// The line cap (butt/round/square).
    pub cap: LineCap,
    /// The line join (miter/round/bevel), miter limit fixed at 8.0.
    pub join: LineJoin,
    /// The dash preset (`a:prstDash@val`), `Solid` (no dashing) by
    /// default.
    pub dash: DashPattern,
    /// Paint this stroke at its **true fractional device position**
    /// (antialiased across the two pixel rows/columns it straddles)
    /// instead of snapping it onto the pixel grid — see
    /// [`snap_hairline_quad`] for the snap this disables and *why the
    /// snap is still the default*.
    ///
    /// `false` (the default) reproduces what real PowerPoint does to an
    /// ordinary shape outline: measured against a PowerPoint 16.0 export
    /// of `Test_Examples/pptx/poi_sample_pptx_grouping_issues.pptx`
    /// slide 1, "Rectangle 6"'s hairline border — whose exact device
    /// edges are x 627.833/942.333 and y 236.167/352.500 — paints as
    /// four *fully opaque single-pixel* lines at x=628/942, y=236/353,
    /// i.e. each edge rounded half-away-from-zero to a whole pixel and
    /// filled crisply. (That 352.500 -> 353 is a real half-away-from-zero
    /// tie, matching `xenon_layout::math::round_emu`'s own rule.)
    ///
    /// `true` reproduces what the same PowerPoint build does to a
    /// **table's grid lines**, which is measurably *not* the same thing:
    /// in `Test_Examples/pptx/lo_oox_table-shadow.pptx` slide 1 the
    /// divider at exactly 640.000 px paints `(127,127,127)` in *both*
    /// x=639 and x=640, and the left edge at 213.333 px paints
    /// `(223,223,223)`/`(32,32,32)` across x=212/213 — an unsnapped 1px
    /// stroke on its true centreline, antialiased. PowerPoint renders
    /// table grids through a different path than shape outlines, and
    /// this flag is how a caller says which of the two it wants; only
    /// `xenon_core::render`'s synthetic table grid lines set it today.
    ///
    /// **Measured finer later** (`gen_table_line_decks.py`): such a line is not
    /// painted on its exact centre-line either. It is at least 1 px wide
    /// (anything under 1.5 px is exactly 1 px), and each of its two edges goes
    /// UP to the next quarter pixel across a horizontal line and the next
    /// eighth across a vertical one (`table_line_snap`). Both measurements
    /// above stand: 640.000 is on the grid, and the 1 px line at 213.333
    /// covers 212.875 to 213.875, the 0.125 / 0.875 that was measured.
    pub subpixel_position: bool,
}

/// `a:ln`'s `a:headEnd`/`a:tailEnd` (`CT_LineEndProperties`, ECMA-376
/// §20.1.8.32/.33): whether each end of a line should paint a filled
/// arrowhead decoration. **v1 scope, deliberately narrow**: ECMA's real
/// `type` vocabulary is five values (`none`/`triangle`/`stealth`/
/// `diamond`/`oval`) crossed with `w`/`len` each in `sm`/`med`/`lg` (a
/// 5x3x3 combination space); this type collapses all of that down to one
/// bit per end -- `true` only for `type="triangle"` or `type="arrow"`
/// (ECMA-376's schema names the enum value `triangle`, but real-world
/// authoring tools, and the fixture this feature was built against,
/// commonly emit the non-schema alias `arrow` for the identical filled-
/// triangle appearance -- both map here, everything else (including
/// absent/`none`) is `false`). `stealth`/`diamond`/`oval` end shapes and
/// the `w`/`len` size variants are not implemented -- see `docs/
/// PROGRESS.md`'s "Known gaps" for the disclosed follow-up. A `true` end
/// always paints at one fixed size, proportional to the line's own
/// resolved stroke width ([`crate::render`]'s `ARROWHEAD_LENGTH_STROKE_
/// MULTIPLE`/`ARROWHEAD_WIDTH_STROKE_MULTIPLE`), never the authored `w`/
/// `len` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineEndArrows {
    /// Paint a triangle arrowhead at the line's own start point
    /// (`a:headEnd`, the local `(0, 0)` end of a `straightConnector1`-
    /// style preset).
    pub head: bool,
    /// Paint a triangle arrowhead at the line's own end point
    /// (`a:tailEnd`, the local `(w, h)` end).
    pub tail: bool,
}

/// One linear-gradient color stop, backend-agnostic (mirrors [`Rgba8`]'s
/// own posture, not `tiny_skia::GradientStop` directly): position
/// (`ST_Percentage`, Pct1000, `0..=100_000`) plus straight (non-
/// premultiplied) color. Callers are expected to hand many closely
/// spaced stops rather than just the shape's originally authored two
/// (see `xenon-core::render`'s own doc note on why — in short, linear-
/// light color-space interpolation happens *before* this crate ever sees
/// the stops, so this crate's own stop-to-stop interpolation, whatever
/// color space it happens to use internally, only ever runs across tiny,
/// closely spaced gaps) — this type itself makes no assumption about
/// stop count or spacing, it just wraps whatever the caller supplies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradientStop {
    /// `a:gs@pos`, `ST_Percentage` (Pct1000).
    pub pos: u32,
    /// This stop's own straight color.
    pub color: Rgba8,
}

/// A shape's resolved linear gradient fill (`a:gradFill`/`a:lin`, App K's
/// `EG_ShadeProperties` choice's `a:lin` branch — `a:path` radial/
/// rectangular/shape gradients are a separate, deferred ticket): two or
/// more stops, sorted ascending by `pos`, plus the linear axis angle.
/// Backend-agnostic (not `tiny_skia::LinearGradient` directly, same
/// posture as every other type in this module) — this crate's one
/// implementation builds the actual device-space axis and shader
/// internally from a shape's own [`QuadPath`] at paint time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearGradient {
    /// Two or more stops, sorted ascending by `pos`.
    pub stops: Vec<GradientStop>,
    /// `a:lin@ang`, 60000ths of a degree, clockwise from 3 o'clock.
    pub angle_60000ths: i64,
    /// `a:lin@scaled`: the angle is that of a SQUARE stretched to the box the gradient fills, so its bands run along `(-w sin a, h cos a)` and a 45 degree
    /// gradient's bands follow the box's own diagonal ([`linear_gradient_shader`] has PowerPoint's measurements). `false`: the authored angle whatever the box.
    pub scaled: bool,
}

/// `a:path@path` -- backend-agnostic mirror of
/// `xenon_core::theme::GradientPathKind` (same posture as every other
/// type in this module vs. its `xenon-core` counterpart). Each variant
/// selects its own device-space geometry at paint time: [`Self::Circle`]
/// goes to [`radial_gradient_shader`] (concentric device circles),
/// [`Self::Rect`] and [`Self::Shape`] to [`rect_path_gradient_tile`]
/// (concentric rectangles, one arm for both because a rectangular
/// outline makes the two contours identical -- see that function's own
/// doc comment for the measurement and for the scope note).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientPathKind {
    /// `a:path path="circle"`.
    Circle,
    /// `a:path path="rect"`.
    Rect,
    /// `a:path path="shape"`.
    Shape,
}

/// `a:path/a:fillToRect`, backend-agnostic mirror of
/// `xenon_core::theme::FillToRect`: edge insets (`ST_Percentage`,
/// Pct1000) from the shape's own bounding box on each side, every field
/// defaulting to `0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FillToRect {
    pub l: i64,
    pub t: i64,
    pub r: i64,
    pub b: i64,
}

/// `a:gradFill/a:tileRect`, backend-agnostic mirror of
/// `xenon_core::theme::TileRect`: edge insets (`ST_Percentage`, Pct1000) of
/// the **tile** the gradient is laid out on, from the shape's own bounding
/// box on each side, every field defaulting to `0` (the shape's own box). A
/// negative inset grows the tile outward past that edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TileRect {
    pub l: i64,
    pub t: i64,
    pub r: i64,
    pub b: i64,
}

/// A shape's resolved `a:gradFill`/`a:path` gradient fill --
/// [`LinearGradient`]'s `a:path` sibling (App K's `EG_ShadeProperties`
/// choice's other branch). Backend-agnostic, same posture as
/// [`LinearGradient`]: this crate's one implementation builds the actual
/// device-space center/radii and shader internally from a shape's own
/// [`QuadPath`] at paint time ([`radial_gradient_shader`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathGradient {
    /// Two or more stops, sorted ascending by `pos`.
    pub stops: Vec<GradientStop>,
    /// `a:path@path`.
    pub path_kind: GradientPathKind,
    /// `a:path/a:fillToRect`, or every edge `0` when absent.
    pub fill_to_rect: FillToRect,
    /// `a:gradFill/a:tileRect`, or every edge `0` when absent.
    pub tile_rect: TileRect,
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
    /// at scale 1.0, App K B.10's stroke-width table). A hairline
    /// (`width_px` ~= 1.0) edge snaps to the pixel grid before painting
    /// (`backend::snap_hairline_axis`) so it lands as a crisp, fully-
    /// opaque single device-pixel row/column instead of tiny-skia's
    /// default analytic-coverage AA splitting it across two rows at
    /// partial opacity when its centerline falls on a pixel boundary —
    /// matches real PowerPoint's own hairline rendering; non-hairline
    /// widths are unaffected.
    fn stroke_path(&mut self, path: &RectPath, paint: Rgba8, width_px: f32);
    /// Fill an arbitrary (typically rotated/flipped) quadrilateral —
    /// RN-REQ-16's true device-space corners rather than a bounding box.
    fn fill_quad(&mut self, quad: &QuadPath, paint: Rgba8);
    /// Fill one glyph outline (nonzero winding, same rule every other
    /// `fill_*` method already uses — a glyph's own inner counters, e.g.
    /// the hole in `"o"`, rely on winding direction exactly like ECMA's
    /// own fill rule expects). `path`'s coordinates are already fully
    /// resolved device px (`crate::glyph`'s own extraction function does
    /// the font-unit-to-px scaling and pen-position translation before
    /// this call, the same "backend never sees font/EMU units" split
    /// `fill_quad`'s own doc comment states for shape geometry). Faux-
    /// italic (if any) is already baked into `path` itself
    /// (`crate::glyph::glyph_path_at`'s own shear) — this method never
    /// sees a bold/italic flag, only `bold_stroke_width_px`: `None`
    /// paints exactly as this method always has (fill only); `Some(w)`
    /// (`w > 0.0`) additionally strokes the identical outline, in the
    /// same `paint` color, at device-px width `w` — [`GlyphRunPaint::
    /// bold`]'s own faux-bold technique (`crate::render::
    /// paint_glyph_run` computes `w` from the run's own resolved size).
    fn fill_glyph_path(
        &mut self,
        path: &GlyphPath,
        paint: Rgba8,
        bold_stroke_width_px: Option<f32>,
    );
    /// [`Self::fill_glyph_path`]'s picture-fill sibling: fill the same
    /// glyph outline with `image` instead of a flat colour —
    /// `a:rPr/a:blipFill` ([`GlyphRunPaint::text_image`]), the run-level
    /// counterpart of the shape-level [`Self::fill_quad_image`].
    ///
    /// `quad` is the owning shape's own device-space parallelogram, and it
    /// is what anchors the picture: the image maps onto the shape exactly
    /// as it would for a shape-level fill (one tile at the shape's own
    /// top-left corner for `a:tile`, one stretched copy otherwise), and
    /// the glyph outline then acts purely as the clip. That is what makes
    /// a tiled fill continuous ACROSS a word's glyphs — anchoring each
    /// glyph's own tile grid to that glyph's bounding box instead would
    /// restart the pattern at every letter, which PowerPoint does not do.
    ///
    /// Same `bold_stroke_width_px` contract as [`Self::fill_glyph_path`].
    fn fill_glyph_path_image(
        &mut self,
        path: &GlyphPath,
        quad: &QuadPath,
        image: &ImagePaint,
        bold_stroke_width_px: Option<f32>,
    );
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
    /// Fill a quadrilateral with a linear gradient — `a:gradFill`/`a:lin`,
    /// [`Self::fill_quad`]'s gradient-paint sibling. The gradient axis
    /// spans `quad`'s own device-space **axis-aligned bounding box**
    /// (deliberately *not* `quad`'s true rotated parallelogram — a
    /// narrower scope than [`Self::fill_quad`]'s own rotation-aware
    /// precedent, the same "AABB first, true rotated quad later"
    /// incremental order RN-REQ-16 itself originally followed for solid
    /// fills; see `xenon-core::render`'s own wiring note), projected
    /// along `gradient`'s own `angle_60000ths`. A `gradient` with fewer
    /// than two stops paints nothing (a malformed caller input this
    /// trait method does not itself validate against).
    fn fill_quad_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient);
    /// [`Self::fill_quad_gradient`]'s ellipse-inscribed-in-`quad`
    /// sibling, same relationship as [`Self::fill_quad_ellipse`] to
    /// [`Self::fill_quad`] — the gradient axis still spans `quad`'s own
    /// AABB (not the ellipse's own bounds specifically), same scope note
    /// as [`Self::fill_quad_gradient`].
    fn fill_quad_ellipse_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient);
    /// Fill a quadrilateral with a **path** gradient — `a:gradFill`/
    /// `a:path`, [`Self::fill_quad_gradient`]'s `a:path` sibling. Both
    /// shade geometries paint: [`GradientPathKind::Circle`] through the
    /// concentric-circle construction described below, `Rect`/`Shape`
    /// through the concentric-**rectangle** one
    /// ([`rect_path_gradient_tile`], whose own doc comment carries that
    /// arm's PowerPoint measurement). The circle
    /// is centered on `a:fillToRect`'s own center (mapped against `quad`'s
    /// device-space **axis-aligned bounding box** — the same narrower-
    /// than-`fill_quad`'s-own-rotation-aware-precedent scope
    /// [`Self::fill_quad_gradient`] already uses, not `quad`'s true
    /// rotated parallelogram) and stretched into an ellipse reaching the
    /// AABB's own farthest edge in each axis — a documented approximation
    /// of ECMA's own (concentric, shape-following) `path="circle"`
    /// geometry, not a pixel-exact reproduction of real PowerPoint's own
    /// rendering; see `xenon-raster`'s own `radial_gradient_shader` doc
    /// comment for the exact construction. A `gradient` with fewer than
    /// two stops paints nothing, same posture as [`Self::fill_quad_gradient`].
    fn fill_quad_path_gradient(&mut self, quad: &QuadPath, gradient: &PathGradient);
    /// [`Self::fill_quad_path_gradient`]'s ellipse-inscribed-in-`quad`
    /// sibling, same relationship as [`Self::fill_quad_ellipse_gradient`]
    /// to [`Self::fill_quad_gradient`].
    fn fill_quad_ellipse_path_gradient(&mut self, quad: &QuadPath, gradient: &PathGradient);
    /// Fill the straight-edge polygon described by `local_points` (the
    /// shared centered `[-1,1]^2` local frame [`Self::fill_quad_ellipse`]'s
    /// own doc comment establishes), affine-mapped onto `quad`'s true
    /// device-space parallelogram — the shared entry point for
    /// `crate::scene::PathKind::{Diamond,RightTriangle,Triangle}` (RN-REQ-16
    /// extended to these three presets the same way it already covers
    /// `Ellipse`). `local_points` with fewer than 3 vertices paints
    /// nothing (a malformed caller input this trait method does not
    /// itself validate against, same posture as [`Self::fill_quad_gradient`]'s
    /// fewer-than-two-stops case).
    fn fill_quad_polygon(&mut self, quad: &QuadPath, local_points: &[(f32, f32)], paint: Rgba8);
    /// [`Self::fill_quad_polygon`]'s stroke sibling, same hairline-default
    /// posture as [`Self::stroke_quad`]/[`Self::stroke_quad_ellipse`].
    fn stroke_quad_polygon(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// [`Self::fill_quad_polygon`]'s gradient-paint sibling, same
    /// relationship as [`Self::fill_quad_ellipse_gradient`] to
    /// [`Self::fill_quad_ellipse`].
    fn fill_quad_polygon_gradient(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        gradient: &LinearGradient,
    );
    /// [`Self::fill_quad_polygon`]'s **path-gradient** sibling, the same
    /// relationship [`Self::fill_quad_ellipse_path_gradient`] has to
    /// [`Self::fill_quad_ellipse`].
    ///
    /// Closes a real gap rather than rounding out an API: before this,
    /// every straight-edge `PathKind` silently dropped an `a:gradFill`/
    /// `a:path` fill down to the shape's plain solid colour, because the
    /// polygon arms had no path-gradient branch to take. That was
    /// invisible while `parallelogram` still fell back to
    /// `PathKind::Rect` — the rect arm *does* handle path gradients — and
    /// became visible the moment it got its true outline: correct
    /// geometry, but grey where PowerPoint paints a green radial.
    fn fill_quad_polygon_path_gradient(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        gradient: &PathGradient,
    );
    /// [`Self::fill_quad_polygon`]'s **multi-contour** sibling: fills one
    /// region bounded by several closed contours at once, under the same
    /// `FillRule::Winding` rule every other fill method here already
    /// uses. The shared entry point for
    /// `crate::scene::PathKind::{Donut,Frame}` (and for every later
    /// preset whose `<a:pathLst>` declares a hole).
    ///
    /// This is the one thing a repeated [`Self::fill_quad_polygon`] call
    /// per contour genuinely cannot do. Nonzero winding is a property of
    /// a **whole path**: a contour wound opposite to the one enclosing it
    /// cancels that enclosure to a winding number of zero, leaving a
    /// hole. Painted as separate paths the second contour would simply be
    /// filled solid on top of the first, and the hole would never appear
    /// — which is why `donut` cannot be assembled from the primitives
    /// that were already here. Contour order does not matter; contour
    /// *direction* is everything (`crate::scene::PathKind::ring_contours`
    /// is where that direction is established, and says so).
    ///
    /// Each contour with fewer than 3 vertices is skipped; if that leaves
    /// nothing, this paints nothing — the same "malformed caller input,
    /// degrade rather than validate" posture
    /// [`Self::fill_quad_polygon`]'s own doc comment states.
    fn fill_quad_polygon_multi(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        paint: Rgba8,
    );
    /// [`Self::fill_quad_polygon_multi`]'s stroke sibling. Strokes every
    /// contour, so a `donut`'s outline is drawn around **both** its rim
    /// and its hole, which is what the source `<a:pathLst>` asks for —
    /// neither sub-path carries `stroke="false"`.
    fn stroke_quad_polygon_multi(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// [`Self::fill_quad_polygon_multi`]'s gradient-paint sibling, the
    /// same relationship [`Self::fill_quad_polygon_gradient`] has to
    /// [`Self::fill_quad_polygon`].
    fn fill_quad_polygon_multi_gradient(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        gradient: &LinearGradient,
    );
    /// [`Self::fill_quad_polygon_multi`]'s **path**-gradient sibling —
    /// the same relationship [`Self::fill_quad_polygon_path_gradient`]
    /// has to [`Self::fill_quad_polygon`].
    ///
    /// Exists because the holed presets were the one place the
    /// path-gradient pass could not reach by adding a branch. Every other
    /// paint arm already had a single-contour primitive to delegate to;
    /// this family had none, so a `donut`/`frame`/`noSmoking`/`funnel`
    /// authoring `a:gradFill` with an `a:path` fell through to its solid
    /// colour instead. Found by Group 2 auditing that pass, not by a
    /// fixture: no corpus fixture pairs a holed preset with a path
    /// gradient, so this closes a **latent** gap and must move no pixel
    /// on the current corpus.
    ///
    /// **The hole survives here for exactly the reason it survives in
    /// [`Self::fill_quad_polygon_multi`]**, and it is worth being explicit
    /// since a gradient makes it tempting to paint per contour:
    /// [`radial_gradient_shader`] (and [`rect_path_gradient_tile`], its
    /// `Rect`/`Shape` sibling) takes **no vertices at all**. It builds
    /// the shader from `quad` alone, so the gradient's geometry is a
    /// property of the shape, not of any contour, and every contour
    /// samples the same shape-space frame. That means the whole
    /// multi-contour path can be filled in one call under
    /// `FillRule::Winding` — the inner contour still cancels the outer to
    /// a winding number of zero, and the hole is still a hole. Painting
    /// one call per contour would both fill the hole in solid *and*
    /// restart the gradient per piece.
    fn fill_quad_polygon_multi_path_gradient(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        gradient: &PathGradient,
    );
    /// Stroke the open cubic-Bezier path [`quad_curve_path`] builds —
    /// `crate::scene::PathKind::{CurvedConnector2,CurvedConnector3,
    /// CurvedConnector4,CurvedConnector5}`'s own shared paint entry point
    /// (RN-REQ-16 extended to this preset family the same way it already
    /// covers every other kind here). Unlike every other `stroke_quad*`
    /// method in this trait, there is no `fill_quad_curve*` sibling at
    /// all — every `curvedConnector*` preset's own real `<a:pathLst>
    /// <a:path fill="none">` declares no fill sub-path (verified against
    /// the fetched `presetShapeDefinitions.xml`, see `crate::scene::
    /// PathKind::CurvedConnector2`'s own doc comment), so this trait
    /// offers no fill counterpart for callers to even mistakenly reach
    /// for. Same hairline-default posture as [`Self::
    /// stroke_quad_polygon`]. `local_points` in the identical centered
    /// `[-1,1]^2` local frame [`Self::stroke_quad_polygon`]'s own doc
    /// comment establishes, but laid out as `[moveTo, (control1,
    /// control2, end)*]` rather than a plain closed vertex list — see
    /// `crate::scene::PathKind::curve_points`'s own doc comment for the
    /// exact shape. `local_points` with fewer than 4 entries, or whose
    /// length is not `1 + 3*N`, paints nothing, same "malformed caller
    /// input, not itself validated" posture [`Self::fill_quad_polygon`]'s
    /// own fewer-than-3-vertices case already has.
    fn stroke_quad_curve(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// Fill the rounded rectangle inscribed in `quad`'s true device-space
    /// parallelogram — `prstGeom prst="roundRect"`
    /// (`crate::scene::PathKind::RoundRect`), RN-REQ-16 extended to this
    /// preset the same way it already covers `Ellipse`/the polygon kinds:
    /// an unrotated `quad` gives exactly the corner-radius rectangle
    /// ECMA-376 defines; a rotated one gives the true rotated shape, its
    /// corner arcs still genuinely circular (not squished into ellipses),
    /// not the axis-aligned rounded rect a naive bounding-box approach
    /// would paint. `corner_radius_pct` is the shape's own resolved `adj`
    /// guide restated as a plain fraction (ECMA's `adj/100000` —
    /// `crate::scene::PathKind::RoundRect`'s own `radius_pct1000` field
    /// holds the raw Pct1000 units; the caller divides by 100000 before
    /// reaching this trait — same "OOXML units resolved before reaching
    /// this trait" posture [`Self::fill_quad_polygon`]'s own
    /// `local_points` already has) — clamped to ECMA's own documented
    /// `0.0..=0.5` range by the implementation, not the caller (see `crate::backend::
    /// quad_round_rect_path`'s own doc comment for exactly why 0.5 is the
    /// spec's own maximum, not an arbitrary safety cap).
    fn fill_quad_round_rect(&mut self, quad: &QuadPath, corner_radius_pct: f32, paint: Rgba8);
    /// [`Self::fill_quad_round_rect`]'s stroke sibling, same hairline-
    /// default posture as [`Self::stroke_quad`]/[`Self::
    /// stroke_quad_ellipse`]/[`Self::stroke_quad_polygon`].
    fn stroke_quad_round_rect(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    );
    /// [`Self::fill_quad_round_rect`]'s gradient-paint sibling, same
    /// relationship as [`Self::fill_quad_ellipse_gradient`] to
    /// [`Self::fill_quad_ellipse`] (gradient axis spans `quad`'s own AABB,
    /// same scope note as every other `*_gradient` method here).
    fn fill_quad_round_rect_gradient(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        gradient: &LinearGradient,
    );
    /// Paint `image` mapped onto `quad`'s true (possibly rotated/
    /// flipped) device-space parallelogram — the sub-rect `image.crop`
    /// (`a:srcRect`) selects of `image`'s own pixel bounds (the full
    /// `(0, 0)`..`(width, height)` rect when uncropped) maps onto
    /// `quad`'s own `[TL, TR, BR, BL]` corners via an affine transform
    /// (the same "3 corners fully determine a parallelogram map"
    /// technique [`quad_ellipse_transform`] already uses for the
    /// inscribed-ellipse case). An *out-of-bounds* crop window (any
    /// negative inset) paints with decal semantics: only the window's
    /// in-bounds sub-parallelogram is filled, the overhang past the
    /// source's own edges stays unpainted ([`image_decal_subquad`] —
    /// PowerPoint's own observed behavior, whatever sits behind the
    /// picture shows through). Never clipped to an ellipse-kind or
    /// straight-edge-polygon-kind shape, regardless of `PathKind` — a
    /// picture shape marked `prstGeom="ellipse"` should route to
    /// [`Self::fill_quad_ellipse_image`] instead, one marked with a
    /// straight-edge preset (`"triangle"`, `"diamond"`, `"rightArrow"`, …)
    /// should route to [`Self::fill_quad_polygon_image`] instead, and one
    /// marked `"roundRect"` should route to [`Self::
    /// fill_quad_round_rect_image`] instead (`crate::render`'s own paint
    /// dispatch does this by `PathKind`, mirroring how it already picks
    /// between [`Self::fill_quad_gradient`]/[`Self::
    /// fill_quad_ellipse_gradient`]/[`Self::fill_quad_polygon_gradient`]/
    /// [`Self::fill_quad_round_rect_gradient`]). Still used unconditionally
    /// for `PathKind::Rect` only — the one kind with no narrower outline to
    /// clip to.
    fn fill_quad_image(&mut self, quad: &QuadPath, image: &ImagePaint);
    /// [`Self::fill_quad_image`]'s inscribed-ellipse sibling — same image
    /// sampling (the identical affine corner map), but clipped to the
    /// ellipse inscribed in `quad`'s own true parallelogram
    /// ([`Self::fill_quad_ellipse`]'s own clip path), the fill-category
    /// counterpart of [`Self::fill_quad_ellipse_gradient`]. Closes the
    /// "picture shape marked `prstGeom=\"ellipse\"` paints as a full
    /// rectangle" gap [`Self::fill_quad_image`]'s own doc comment names.
    /// **Scope note**: the negative-crop *decal* clipping
    /// [`Self::fill_quad_image`] performs (an out-of-bounds `a:srcRect`
    /// window's overhang left unpainted) is deliberately not applied to
    /// this ellipse variant yet — an out-of-bounds window here still
    /// paints the full inscribed ellipse, its overhang filled by the
    /// pattern's own `SpreadMode::Pad` edge clamp (a documented,
    /// narrower scope, same posture as the crop feature itself before
    /// decal landed).
    fn fill_quad_ellipse_image(&mut self, quad: &QuadPath, image: &ImagePaint);
    /// [`Self::fill_quad_polygon`]'s image-fill sibling — same image
    /// sampling as [`Self::fill_quad_image`] (the identical affine corner
    /// map), but clipped to the straight-edge polygon inscribed in
    /// `quad`'s own true parallelogram ([`Self::fill_quad_polygon`]'s own
    /// clip path via [`quad_polygon_path`]), the fill-category counterpart
    /// of [`Self::fill_quad_polygon_gradient`]. Closes, for every
    /// straight-edge preset, the same "picture shape paints as a full
    /// rectangle" gap [`Self::fill_quad_ellipse_image`] already closed for
    /// `PathKind::Ellipse` — reachable for `crate::scene::PathKind::
    /// {Diamond,RightTriangle,Triangle,FlowChartInputOutput,
    /// FlowChartManualOperation,FlowChartPreparation,FlowChartManualInput,
    /// Dodecagon,FlowChartOffpageConnector,FlowChartPunchedCard,
    /// FlowChartMerge,FlowChartCollate,RightArrow,LeftArrow}` — every kind
    /// [`crate::scene::PathKind::polygon_points`]/[`crate::scene::PathKind::
    /// arrow_points`] already resolves real local-frame vertices for, both
    /// sharing the identical centered `[-1,1]^2` frame [`Self::
    /// fill_quad_polygon`]'s own doc comment establishes. `local_points`
    /// with fewer than 3 vertices paints nothing, same posture as
    /// [`Self::fill_quad_polygon`].
    ///
    /// **Scope note**: like [`Self::fill_quad_ellipse_image`], the
    /// negative-crop *decal* clipping [`Self::fill_quad_image`] performs is
    /// deliberately not applied here yet — an out-of-bounds `a:srcRect`
    /// window still paints the full inscribed polygon, its overhang filled
    /// by the pattern's own `SpreadMode::Pad` edge clamp. **Not** reachable
    /// for `crate::scene::PathKind::RoundRect`: that preset's curved
    /// corners need their own clip-path builder ([`quad_round_rect_path`],
    /// not [`quad_polygon_path`]) — see [`Self::fill_quad_round_rect_image`]
    /// instead.
    fn fill_quad_polygon_image(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        image: &ImagePaint,
    );
    /// [`Self::fill_quad_round_rect`]'s image-fill sibling — same image
    /// sampling as [`Self::fill_quad_image`] (the identical affine corner
    /// map), but clipped to the rounded rectangle inscribed in `quad`'s own
    /// true parallelogram ([`Self::fill_quad_round_rect`]'s own clip path
    /// via [`quad_round_rect_path`]), the fill-category counterpart of
    /// [`Self::fill_quad_round_rect_gradient`]. Closes, for `prstGeom
    /// prst="roundRect"`, the same "picture shape paints as a full
    /// rectangle" gap [`Self::fill_quad_ellipse_image`]/[`Self::
    /// fill_quad_polygon_image`] already closed for `PathKind::Ellipse`/the
    /// straight-edge polygon kinds — the one preset [`Self::
    /// fill_quad_polygon_image`]'s own doc comment named as the remaining
    /// gap. `corner_radius_pct` is the identical already-resolved
    /// `adj/100000` fraction [`Self::fill_quad_round_rect`] takes, same
    /// "OOXML units resolved before reaching this trait" posture every
    /// other image-fill sibling here already has.
    ///
    /// **Scope note**: like [`Self::fill_quad_ellipse_image`]/[`Self::
    /// fill_quad_polygon_image`], the negative-crop *decal* clipping
    /// [`Self::fill_quad_image`] performs is deliberately not applied here
    /// yet — an out-of-bounds `a:srcRect` window still paints the full
    /// inscribed rounded rectangle, its overhang filled by the pattern's
    /// own `SpreadMode::Pad` edge clamp.
    fn fill_quad_round_rect_image(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        image: &ImagePaint,
    );
    /// Fill an arbitrary triangle given in already-resolved device-pixel
    /// space (nonzero winding, same rule every other `fill_*` method
    /// here uses) — the new primitive this connector-arrowhead slice
    /// adds: [`crate::render`]'s own `arrowhead_triangle_points` computes
    /// `points` (a tip at the line's own resolved endpoint plus two base
    /// corners, oriented along the line's own true device-space
    /// direction) before calling this method, so this trait method itself
    /// carries no orientation/sizing knowledge of its own — same "backend
    /// paints already-resolved geometry, orchestration lives one layer up"
    /// split every other `fill_quad*`/`stroke_quad*` method already keeps.
    /// A degenerate (collinear/zero-area) `points` paints nothing rather
    /// than panicking, the same posture [`Self::fill_quad_polygon`]'s own
    /// "fewer than 3 vertices" case already has.
    fn fill_triangle(&mut self, points: [(f32, f32); 3], paint: Rgba8);
    /// [`Self::fill_triangle`]'s own N-vertex generalization: fill an
    /// arbitrary simple polygon given in already-resolved device-pixel
    /// space (nonzero winding, same rule every other `fill_*` method here
    /// uses) — `crate::render::paint_soft_edge_fill`'s own primitive, since
    /// its onion-ring deflate stack (generalizing `paint_outer_shadow`'s
    /// own 4-corner miter-offset technique to an arbitrary straight-edge
    /// preset's true vertex count, e.g. 3 for a triangle or 12 for a
    /// dodecagon) needs to paint raw device-space rings this trait's other
    /// polygon method ([`Self::fill_quad_polygon`], which maps *local*
    /// `[-1,1]^2`-frame points through a quad's own affine transform) is
    /// not shaped for. Fewer than 3 points, or an otherwise degenerate
    /// (collinear/zero-area) polygon, paints nothing rather than panicking
    /// — the identical posture [`Self::fill_triangle`]'s own doc comment
    /// already states.
    fn fill_polygon(&mut self, points: &[(f32, f32)], paint: Rgba8);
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
    /// A canvas-sized coverage mask kept between fills ([`fill_with_coverage`]): a fill reads back only the block it has just written, so it is never cleared.
    mask: Option<tiny_skia::Mask>,
    /// `Some` while the paint loop is filling one shape's own interior ([`Self::begin_shape_fills`]): how far, in device pixels, the quads it hands over were moved from the shape's
    /// exact geometry (a shape rotated off the pixel grid is placed `(3/32, 5/32)` from it).
    shape_shift: Option<(f32, f32)>,
    /// `Some` while one shape's own fill and outline are being painted into a layer of their own ([`Self::begin_lit_layer`]): the canvas they will be laid over, and how the layer is to be lit.
    lit_layer: Option<(
        Pixmap,
        crate::light3d::Shape3dPaint,
        crate::light3d::LitGeometry,
    )>,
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

/// `DashPattern` -> `tiny_skia::StrokeDash`: each of the preset's own
/// line-width multiples ([`DashPattern::multiples`]) scaled by the
/// shape's actual resolved `width_px` (already scale-`k`-aware by the
/// time it reaches here, same posture as every other stroke parameter in
/// this module) — `spec05.tex`'s own table gives the pattern "in
/// stroke-width multiples", not a fixed device length. Zero dash phase
/// (`spec05.tex`: "dash phase starts at path start" — this crate paints
/// no open subpaths yet, only closed quad/ellipse outlines, so there is
/// no independent phase to author). `None` for [`DashPattern::Solid`]
/// (no dash array — a plain continuous stroke) or on the degenerate
/// `width_px <= 0.0` case (`StrokeDash::new` itself rejects an all-zero
/// array, so this falls back to solid rather than panicking/erroring).
fn sk_dash(dash: DashPattern, width_px: f32) -> Option<StrokeDash> {
    let multiples = dash.multiples()?;
    let array: Vec<f32> = multiples.iter().map(|m| m * width_px).collect();
    StrokeDash::new(array, 0.0)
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
        dash: sk_dash(style.dash, width_px),
    }
}

/// Device-px tolerance for "this resolved stroke width counts as a
/// PowerPoint-style hairline" (SPEC-05's own hairline-width rule — `a:ln`
/// present with `@w` absent, or absent entirely, resolves to 9525 EMU,
/// exactly 1px at `scale_fx` == 1.0 / `EMU_PER_PX_AT_SCALE_1`) for
/// [`snap_hairline_axis`]/[`snap_hairline_quad`] below. Every device-px
/// coordinate this crate paints is already an integer by the time it
/// reaches here (`xenon_layout::math::emu_to_px_scaled` rounds EMU -> px
/// once, at that one call site, before any of these f32s exist — this
/// workspace's single-rounding-site rule), so in practice a real
/// hairline's `width_px` is exactly `1.0`; this tolerance exists so a
/// future caller supplying a genuinely fractional device-px width (e.g. a
/// non-integer `scale_fx`) still qualifies, not to paper over float noise
/// today.
const HAIRLINE_WIDTH_EPSILON_PX: f32 = 0.05;

/// Device-px tolerance for "this [`QuadPath`] corner sits at the box's
/// own axis extreme" — [`snap_hairline_quad`]'s own axis-alignment gate.
/// Deliberately much tighter than [`HAIRLINE_WIDTH_EPSILON_PX`]: this one
/// only needs to absorb float round-trip noise, not model a real
/// tolerance band.
const AXIS_ALIGN_EPSILON_PX: f32 = 0.01;

/// Snap a device-pixel coordinate to the center of the pixel row/column it
/// falls in (`[n, n+1)` half-open convention, the same convention
/// `xenon_layout::math::emu_to_px_scaled`'s own EMU -> px rounding already
/// commits this crate to elsewhere): `100.0` (exactly on the row-99/
/// row-100 boundary) and `100.7` (already inside row 100) both snap to
/// `100.5`, row 100's own center.
fn hairline_pixel_center(v: f32) -> f32 {
    v.floor() + 0.5
}

/// Root cause + fix, in one place (root-caused via real-PowerPoint
/// COM-automation pixel comparison against `Test_Examples/pptx/
/// poi_shapes.pptx`'s "Straight Connector 5"/"Straight Arrow Connector
/// 7"): a **hairline** (`width_px` within [`HAIRLINE_WIDTH_EPSILON_PX`] of
/// `1.0`) stroke whose centerline lands on, or near, an integer
/// device-pixel boundary gets its coverage split across the two
/// neighboring pixel rows/columns by tiny-skia's own unconditional
/// analytic-coverage AA (`sk_paint`'s `anti_alias = true`, deliberately
/// left on, never disabled — see this function's own last paragraph) —
/// roughly half-opacity diluted color on each row instead of PowerPoint's
/// own crisp, fully-opaque single row.
///
/// `min`/`max` snap independently, not as a single shared centerline, so
/// the same call also crisps an ordinary (non-degenerate) shape's
/// hairline rectangle *border* on both edges, not only a fully-collapsed
/// zero-height/zero-width `p:cxnSp` "line" connector's box
/// (`xenon_layout::scene::ResolvedShape::device_corners` on a `cy="0"`/
/// `cx="0"` connector: both edges of the collapsed axis already coincide,
/// so `min == max` here and both snap to the identical center — the same
/// outcome as snapping "the" centerline once, reached without a separate
/// degenerate-vs-real-rectangle branch).
///
/// A non-hairline width returns `(min, max)` completely unchanged —
/// AA-diluted edges on a 2px+ (or sub-1px) stroke are not this bug (a
/// real PowerPoint hairline is exactly 1px; anything wider/narrower
/// already paints more, or less, than one row/column's worth of coverage
/// by design, so there is no single row to snap onto). Snapping
/// *geometry* onto the pixel grid, rather than disabling `anti_alias`, is
/// deliberate: `sk_paint`'s AA stays on for every stroke, hairline or
/// not — a coordinate already exactly on the pixel grid analytically
/// covers 100% of the row inside and 0% outside, so there is nothing left
/// for AA to blend there, while a genuinely diagonal edge (this function's
/// only two callers, [`TinySkiaBackend::stroke_shape`]/[`RasterBackend::
/// stroke_quad`]'s own impl, only ever pass an *axis-aligned* box's own
/// min/max — never a diagonal edge's coordinates) keeps its normal AA
/// completely unconditionally, exactly this bug's own stated scope
/// boundary.
fn snap_hairline_axis(min: f32, max: f32, width_px: f32) -> (f32, f32) {
    if (width_px - 1.0).abs() <= HAIRLINE_WIDTH_EPSILON_PX {
        return (hairline_pixel_center(min), hairline_pixel_center(max));
    }
    let Some(rows) = crisp_stroke_rows(width_px) else {
        return (min, max);
    };
    let snap = |v: f32| {
        // An odd row count is centred on a pixel's own centre; an even
        // one on the boundary between two. Either way the band's edges
        // land on integers, which is what makes it crisp.
        if (rows as i32) % 2 == 0 {
            v.round()
        } else {
            v.round() + 0.5
        }
    };
    (snap(min), snap(max))
}

/// The whole number of device-pixel rows PowerPoint paints an
/// axis-aligned stroke of `width_px` as, or `None` for a width this
/// crisping deliberately leaves alone.
///
/// **Why this exists.** [`snap_hairline_axis`] used to return any
/// non-hairline width completely unchanged, on the stated reasoning that
/// "a real PowerPoint hairline is exactly 1px; anything wider already
/// paints more than one row's worth of coverage by design, so there is
/// no single row to snap onto". Measurement says otherwise: PowerPoint
/// snaps a **2pt** outline too, and to a crisp band of whole pixels.
///
/// Measured on `Test_Examples/pptx/lo_sd_table-list.pptx`, whose two
/// `node1` pillars carry the theme's own `a:lnStyleLst` idx-2 line
/// (`w="25400"`, 2.667 device px at 96 dpi) in `lt1` white. Five
/// independent edges in PowerPoint's own 960x720 COM export, each a run
/// of **fully opaque** white with no antialiased shoulder at either end:
///
/// ```text
///   edge (device px)   PowerPoint's band   this rule
///   274.667 (roof/pillar)   [274, 277)     round(274.667)+0.5 = 275.5 -> [274, 277)
///   480.000 (pillar split)  [479, 482)     round(480.000)+0.5 = 480.5 -> [479, 482)
///   160.000 (left edge)     [159, 162)     round(160.000)+0.5 = 160.5 -> [159, 162)
///   800.000 (right edge)    [799, 802)     round(800.000)+0.5 = 800.5 -> [799, 802)
///   543.467 (pillar/base)   [542, 545)     round(543.467)+0.5 = 543.5 -> [542, 545)
/// ```
///
/// Without it the same edges paint 0.5/1/1/0.5 coverage across four
/// pixels instead of 1/1/1 across three — a white rule with a pale blue
/// shoulder on each side, which is what a reader sees as "the white
/// lines are washed out".
///
/// **Scope, deliberately narrow.** Only widths of 1.5px and up, so the
/// hairline branch above and every sub-pixel stroke keep their exact
/// existing behaviour; only axis-aligned boxes, by the callers' own
/// existing gate; and a caller can still opt out entirely with
/// [`StrokeStyle::subpixel_position`]. **Only the odd-row case is
/// measured** — 3 rows, the five edges above. The even-row case is the
/// symmetric analogue (band centred on a pixel boundary) and is
/// unverified against PowerPoint; it is written that way rather than
/// left unsnapped so the rule is one rule, and it is called out here
/// rather than presented as measured.
fn crisp_stroke_rows(width_px: f32) -> Option<f32> {
    if width_px < 1.5 || !width_px.is_finite() {
        return None;
    }
    Some(width_px.round())
}

/// [`snap_hairline_axis`] applied to a whole [`QuadPath`], gated on the
/// quad actually *being* an axis-aligned box first: every corner's `x`
/// must sit at the box's own `min_x` or `max_x` (same for `y`) within
/// [`AXIS_ALIGN_EPSILON_PX`] — a rotated/diagonal quad (any corner
/// strictly between the box's own extremes on either axis) returns `*quad`
/// completely unchanged, this bug's own explicit scope boundary ("only
/// exact-hairline axis-aligned-ish strokes need snapping consideration —
/// diagonal strokes and curves should remain anti-aliased normally").
/// Covers both a real (non-degenerate) rectangle's outline and a
/// `p:cxnSp` "line" connector's fully collapsed zero-height/zero-width
/// box alike (`xenon_layout::scene::ResolvedShape::device_corners`'s own
/// representation for a `cy="0"`/`cx="0"` connector) — both are axis-
/// aligned boxes by this check's own definition, degenerate or not.
fn snap_hairline_quad(quad: &QuadPath, width_px: f32) -> QuadPath {
    let xs = quad.corners.map(|(x, _)| x);
    let ys = quad.corners.map(|(_, y)| y);
    let min_x = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let max_x = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let min_y = ys.iter().copied().fold(f32::INFINITY, f32::min);
    let max_y = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let axis_aligned = quad.corners.iter().all(|&(x, y)| {
        ((x - min_x).abs() <= AXIS_ALIGN_EPSILON_PX || (x - max_x).abs() <= AXIS_ALIGN_EPSILON_PX)
            && ((y - min_y).abs() <= AXIS_ALIGN_EPSILON_PX
                || (y - max_y).abs() <= AXIS_ALIGN_EPSILON_PX)
    });
    if !axis_aligned {
        return *quad;
    }
    let (snapped_min_x, snapped_max_x) = snap_hairline_axis(min_x, max_x, width_px);
    let (snapped_min_y, snapped_max_y) = snap_hairline_axis(min_y, max_y, width_px);
    if snapped_min_x == min_x
        && snapped_max_x == max_x
        && snapped_min_y == min_y
        && snapped_max_y == max_y
    {
        return *quad; // not a hairline width -- `snap_hairline_axis`'s own no-op case
    }
    let pick = |v: f32, lo: f32, hi: f32, snapped_lo: f32, snapped_hi: f32| {
        if (v - lo).abs() <= (v - hi).abs() {
            snapped_lo
        } else {
            snapped_hi
        }
    };
    let corners = quad.corners.map(|(x, y)| {
        (
            pick(x, min_x, max_x, snapped_min_x, snapped_max_x),
            pick(y, min_y, max_y, snapped_min_y, snapped_max_y),
        )
    });
    QuadPath { corners }
}

impl TinySkiaBackend {
    /// Paint one glyph outline as a genuinely gaussian-blurred shadow —
    /// see [`fill_glyph_path_blurred`] for the blur itself, and for the
    /// PowerPoint measurement that motivated replacing the concentric-ring
    /// approximation with it.
    ///
    /// Deliberately an inherent method rather than a [`RasterBackend`]
    /// trait method: the only caller
    /// ([`crate::render::paint_glyph_shadow`]) already holds a concrete
    /// `TinySkiaBackend`, and a real blur needs direct pixel access that
    /// the backend-agnostic trait has no vocabulary for.
    pub(crate) fn fill_glyph_path_blurred_shadow(
        &mut self,
        path: &GlyphPath,
        color: Rgba8,
        sigma: f32,
    ) {
        if let Some(pixmap) = self.pixmap.as_mut() {
            fill_glyph_path_blurred(pixmap, path, color, sigma);
        }
    }

    /// Fill one glyph outline with a linear gradient laid over `gradient_box` (the line's box in device space, [`TextGradientPaint`]): the same shading a shape's gradient
    /// fill takes ([`linear_gradient_shading`]: its axis spans the box's bounding rectangle along the gradient's angle), with the glyph as the only thing clipped to. Same
    /// `bold_stroke_width_px` contract as [`RasterBackend::fill_glyph_path`].
    pub(crate) fn fill_glyph_path_gradient(
        &mut self,
        path: &GlyphPath,
        gradient_box: &QuadPath,
        gradient: &LinearGradient,
        bold_stroke_width_px: Option<f32>,
    ) {
        let Some(shading) = linear_gradient_shading(gradient_box, gradient) else {
            return;
        };
        let paint = shading.paint();
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(sk_path) = glyph_sk_path(path) else {
            return;
        };
        pixmap.fill_path(
            &sk_path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some(width_px) = bold_stroke_width_px.filter(|&w| w > 0.0) {
            let stroke = Stroke {
                width: width_px,
                ..Stroke::default()
            };
            pixmap.stroke_path(&sk_path, &paint, &stroke, Transform::identity(), None);
        }
    }

    /// Paint one MIRRORED glyph outline as a text reflection: its coverage (blurred by `sigma` when that is positive) times `ramp`'s alpha at each device row, in `color`. Same
    /// reasoning as [`Self::fill_glyph_path_blurred_shadow`] for being an inherent method: the only caller ([`crate::render::paint_glyph_reflection`]) holds a concrete backend.
    pub(crate) fn fill_glyph_path_reflected(
        &mut self,
        path: &GlyphPath,
        color: Rgba8,
        sigma: f32,
        ramp: &ReflectionRamp,
    ) {
        if let Some(pixmap) = self.pixmap.as_mut() {
            fill_glyph_path_reflected(pixmap, path, color, sigma, ramp);
        }
    }

    /// The one place a [`PathGradient`] becomes paint, shared by all four
    /// `fill_quad*_path_gradient` methods: they differ only in which
    /// outline they build, never in how the gradient itself is realized,
    /// and that realization now has two arms rather than one
    /// ([`radial_gradient_shader`] for `a:path path="circle"`,
    /// [`rect_path_gradient_tile`] for `path="rect"`/`path="shape"`).
    /// Keeping the split here means a new outline kind picks both arms up
    /// for free, and that the two can never drift apart per outline.
    ///
    /// The tile arm's `Pixmap` is a local, borrowed by the `Pattern`
    /// shader only for the single `fill_path` below — which is exactly
    /// why this is a method taking an already-built path rather than a
    /// `Shader<'static>`-returning free function like its circle sibling.
    fn fill_sk_path_with_path_gradient(
        &mut self,
        sk_path: &tiny_skia::Path,
        quad: &QuadPath,
        gradient: &PathGradient,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if gradient.path_kind == GradientPathKind::Circle {
            let Some(shader) = radial_gradient_shader(quad, gradient) else {
                return;
            };
            let mut paint = Paint {
                shader,
                ..Paint::default()
            };
            paint.anti_alias = true;
            pixmap.fill_path(
                sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            return;
        }
        let Some((tile, x0, y0)) =
            rect_path_gradient_tile(quad, gradient, pixmap.width(), pixmap.height())
        else {
            return;
        };
        let mut paint = Paint {
            shader: Pattern::new(
                tile.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Nearest,
                1.0,
                Transform::from_translate(x0, y0),
            ),
            ..Paint::default()
        };
        paint.anti_alias = true;
        pixmap.fill_path(
            sk_path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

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
    /// [`Self::fill_shape`]. `rect` (always axis-aligned, by [`RectPath`]'s
    /// own construction) runs through [`snap_hairline_axis`] on both axes
    /// before painting — a no-op unless `width_px` is a real hairline (see
    /// that function's own doc comment for the full account); falls back
    /// to the unsnapped `rect` if the snapped edges ever collapse into an
    /// invalid `left > right`/`top > bottom` box (`Rect::from_ltrb`
    /// returning `None` — only reachable for an already-degenerate, less
    /// than one device-px-wide input `rect`, not the normal case).
    fn stroke_shape(&mut self, path: &RectPath, paint: Rgba8, width_px: f32) {
        let (Some(pixmap), Some(rect)) = (self.pixmap.as_mut(), sk_rect(path)) else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let stroke = Stroke {
            // A band snapped onto the pixel grid is only crisp if it is
            // also a whole number of pixels wide -- see
            // `crisp_stroke_rows`.
            width: crisp_stroke_rows(width_px).unwrap_or(width_px),
            ..Stroke::default()
        };
        let (snapped_left, snapped_right) = snap_hairline_axis(rect.left(), rect.right(), width_px);
        let (snapped_top, snapped_bottom) = snap_hairline_axis(rect.top(), rect.bottom(), width_px);
        let snapped_rect =
            Rect::from_ltrb(snapped_left, snapped_top, snapped_right, snapped_bottom)
                .unwrap_or(rect);
        let mut pb = PathBuilder::new();
        pb.push_rect(snapped_rect);
        if let Some(sk_path) = pb.finish() {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }
}

/// Narrowest a table line is ever drawn, in pixels: PowerPoint draws a border under about 1.5 px as exactly one.
const TABLE_LINE_MIN_PX: f64 = 1.0;
/// Width, in pixels, under which PowerPoint draws a table line [`TABLE_LINE_MIN_PX`] wide.
const TABLE_LINE_THIN_BELOW_PX: f64 = 1.5;
/// Grid a horizontal table line's two edges go up to, as steps to the pixel (a quarter).
const TABLE_LINE_STEPS_Y: f64 = 4.0;
/// Grid a vertical table line's two edges go up to, as steps to the pixel (an eighth).
const TABLE_LINE_STEPS_X: f64 = 8.0;

/// `v` rounded UP to the next multiple of `1 / steps` (a hair of slack so a value that is a multiple to within `f32` rounding stays where it is).
fn ceil_to_steps(v: f64, steps: f64) -> f64 {
    ((v * steps) - 1e-3).ceil() / steps
}

/// Where PowerPoint puts a table's grid line (a quad collapsed onto a horizontal or vertical segment, `StrokeStyle::subpixel_position`) and how thick it
/// draws it, as the line's snapped centre-line quad and its stroke width.
///
/// **Measured on PowerPoint, not guessed** (`tools/ppt-calibration/gen_table_line_decks.py`, `report_table_borders.py`: 48 one-cell tables on the eighths
/// of a pixel in both axes and both sizes, with black cell borders of 0.5, 0.75, 1, 1.5, 2 and 3 pt on white): a line is `max(1, width)` pixels wide when
/// its width is 1.5 px or more and **exactly 1 px below that** (0.5, 0.75 and 1 pt all measure 1.000 px; 1.5 pt 2.000, 2 pt about 2.7, 3 pt 4.000), and
/// each of its two EDGES (centre -+ half the width), not its centre or the table's frame, is taken **up to the next quarter pixel across a horizontal
/// line and the next eighth pixel across a vertical one** (a 1 px line centred on 130.375 covers 130.000 to 131.000, on 350.125 349.750 to 350.750; a 2 pt
/// line on 20.0 covers 18.75 to 21.5, 2.75 px, on 130.375 129.25 to 131.75, 2.5 px; vertically the same edges give a measured width of 2.5 or 2.75 where
/// the exact one is 2.667). It was invisible while every table line sat on a quarter of a pixel; `poi_present1`'s one-row table at y = 146.667 px (a 1 px
/// white line, 146.167 to 147.167 exactly, painted by PowerPoint from 146.25) and its 3 pt (4 px) header separator under the cell at 185.6 (183.6 to
/// 187.6 exactly, PowerPoint 183.75 to 187.75) are the corpus case: the engine had painted both on their exact edges, row 147 at 0.16 where PowerPoint has
/// 0.25 and row 183 at 0.5 where PowerPoint has 0.25. The vertical edges agree with what `lo_oox_table-shadow` showed (its 1 px line at 213.333 covers
/// columns 212 and 213 by 0.125 and 0.875, i.e. 212.875 to 213.875).
///
/// `None` for anything that is not a single axis-aligned segment, which stays on the generic path.
fn table_line_snap(quad: &QuadPath, width_px: f32) -> Option<(QuadPath, f32)> {
    let xs = quad.corners.map(|(x, _)| x);
    let ys = quad.corners.map(|(_, y)| y);
    let min_x = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let max_x = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let min_y = ys.iter().copied().fold(f32::INFINITY, f32::min);
    let max_y = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let flat_x = min_x == max_x;
    let flat_y = min_y == max_y;
    if flat_x == flat_y || !width_px.is_finite() {
        return None;
    }
    let width = f64::from(width_px);
    let width = if width < TABLE_LINE_THIN_BELOW_PX {
        TABLE_LINE_MIN_PX
    } else {
        width
    };
    let (centre, steps) = if flat_y {
        (f64::from(min_y), TABLE_LINE_STEPS_Y)
    } else {
        (f64::from(min_x), TABLE_LINE_STEPS_X)
    };
    let start = ceil_to_steps(centre - width / 2.0, steps);
    let end = ceil_to_steps(centre + width / 2.0, steps);
    let snapped_centre = ((start + end) / 2.0) as f32;
    let snapped_width = (end - start) as f32;
    let corners = if flat_y {
        [
            (min_x, snapped_centre),
            (max_x, snapped_centre),
            (max_x, snapped_centre),
            (min_x, snapped_centre),
        ]
    } else {
        [
            (snapped_centre, min_y),
            (snapped_centre, min_y),
            (snapped_centre, max_y),
            (snapped_centre, max_y),
        ]
    };
    Some((QuadPath { corners }, snapped_width))
}

/// [`quad_path`]'s stroke-side sibling: the same closed polygon for an
/// ordinary box, but a **single open segment** for a quad that has
/// collapsed onto a line (zero width or zero height — a `p:cxnSp`
/// straight connector, or one of `xenon_core::render`'s synthetic table
/// grid lines).
///
/// A collapsed box still has four corners, so the closed path
/// [`quad_path`] builds walks the same segment out and back and strokes
/// it **twice**. With the hairline pixel-grid snap that was invisible:
/// both passes were fully opaque, and opaque over opaque is opaque. The
/// moment a stroke paints antialiased at a fractional position
/// ([`StrokeStyle::subpixel_position`]) the second pass is plainly
/// visible — two 50%-coverage passes composite to 75%, so a line
/// PowerPoint paints as `(127,127,127)` came out `(64,64,64)`. The same
/// double-paint also darkens any semi-transparent connector, snapped or
/// not, which is why this is fixed here for every caller rather than
/// gated behind the subpixel flag.
///
/// A fully collapsed quad (a point: both axes zero) keeps the closed
/// path — there is no segment to draw, and `PathBuilder::finish` already
/// rejects it.
fn quad_stroke_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let xs = quad.corners.map(|(x, _)| x);
    let ys = quad.corners.map(|(_, y)| y);
    let min_x = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let max_x = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let min_y = ys.iter().copied().fold(f32::INFINITY, f32::min);
    let max_y = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let flat_x = min_x == max_x;
    let flat_y = min_y == max_y;
    if flat_x == flat_y {
        // Neither axis collapsed (an ordinary box) or both (a point):
        // the closed path is right in the first case and harmless in the
        // second.
        return quad_path(quad);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(min_x, min_y);
    pb.line_to(max_x, max_y);
    pb.finish()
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

/// Build a closed path visiting `points`' three vertices in order —
/// [`quad_path`]'s three-corner sibling, backing
/// [`RasterBackend::fill_triangle`]. `PathBuilder::finish` itself
/// returns `None` for a degenerate zero-length path (e.g. all three
/// points coincident) — no separate degeneracy check needed here.
fn triangle_path(points: [(f32, f32); 3]) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let [(x0, y0), (x1, y1), (x2, y2)] = points;
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.line_to(x2, y2);
    pb.close();
    pb.finish()
}

/// [`triangle_path`]'s N-vertex generalization — backing
/// [`RasterBackend::fill_polygon`]. `None` for fewer than three points or
/// an otherwise degenerate path, the identical "let `PathBuilder::finish`
/// itself decide" posture [`triangle_path`]'s own doc comment already
/// states.
fn polygon_path(points: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let (&(x0, y0), rest) = points.split_first()?;
    if rest.len() < 2 {
        return None; // fewer than 3 vertices total
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    for &(x, y) in rest {
        pb.line_to(x, y);
    }
    pb.close();
    pb.finish()
}

/// [`GlyphPath`] -> `tiny_skia::Path`: a direct, one-to-one command
/// replay (`MoveTo`/`LineTo`/`QuadTo`/`CurveTo`/`Close` all have an exact
/// `PathBuilder` counterpart) — `None` on an empty/degenerate path
/// (e.g. a space character's glyph, which legitimately has zero contours;
/// `tiny_skia::PathBuilder::finish` itself returns `None` for that case).
/// One glyph outline painted as a **truly gaussian-blurred** shadow:
/// rasterized alone into a scratch coverage buffer, blurred separably at
/// `sigma` device px, then composited onto the target in `color`.
///
/// **Why this exists instead of the ring approximation.**
/// [`crate::render::paint_glyph_shadow`]'s ring model builds a blur out of
/// concentric strokes of the same outline, and its own doc comment already
/// records the half it cannot express: "a non-positive inflate has no
/// stroke-based erosion counterpart, so it clamps to an unstroked fill of
/// the same true silhouette rather than attempting to shrink it". The
/// inner four of its eight rings are exactly that case, so the band from
/// the outline's edge up to `2 * sigma` INSIDE it — which should ramp from
/// about half opacity up to the core value — is painted flat at the core
/// value instead.
///
/// That band is not an edge case for text: a shadow offset by `dist` shows
/// precisely the sliver of its own interior that the glyph on top does not
/// cover, so the over-darkened band IS the visible shadow. Measured on
/// `Test_Examples/pptx/poi_45541_Footer.pptx` slide 1, whose title runs
/// author `blurRad="38100" dist="38100" dir="2700000"` (4px blur, 4px
/// offset at 45 degrees, opaque black), against PowerPoint's own export:
///
/// | | mean shadow alpha | pixels at alpha > 0.95 |
/// |---|---|---|
/// | PowerPoint | 0.389 | 937 |
/// | ring model | 0.484 | 7768 |
///
/// A real gaussian of a stroke of finite width simply never reaches full
/// opacity at these radii; the ring model always does. Eight times as many
/// fully-opaque shadow pixels is what turns PowerPoint's soft halo into a
/// hard black offset copy of the text.
///
/// **Scope.** Deliberately per-glyph, matching the call site it replaces.
/// PowerPoint composites one shadow layer for a whole text body and then
/// paints the text over it, so two glyphs whose shadows overlap darken
/// each other slightly here where PowerPoint would not. That is a real,
/// disclosed narrowing — and an unchanged one: the ring model this
/// replaces painted per glyph too, so nothing about the overlap behaviour
/// is new.
///
/// A non-finite or non-positive `sigma`, a degenerate outline, or a
/// shadow whose blurred extent falls entirely outside the target all
/// paint nothing rather than falling back to a hard silhouette —
/// REL-REQ-5: a missing soft shadow is a far smaller error than an opaque
/// black one.
pub(crate) fn fill_glyph_path_blurred(
    pixmap: &mut Pixmap,
    path: &GlyphPath,
    color: Rgba8,
    sigma: f32,
) {
    if !sigma.is_finite() || sigma <= 0.0 || color.a == 0 {
        return;
    }
    let Some(sk_path) = glyph_sk_path(path) else {
        return;
    };
    // Three sigma captures 99.7% of the kernel; anything beyond it cannot
    // change a u8 coverage value.
    let radius = (sigma * 3.0).ceil().max(1.0);
    let bounds = sk_path.bounds();
    let x0 = (bounds.left() - radius).floor();
    let y0 = (bounds.top() - radius).floor();
    let w = (bounds.right() + radius).ceil() - x0;
    let h = (bounds.bottom() + radius).ceil() - y0;
    if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
        return;
    }
    // A pathological outline (a glyph scaled to fill a wall) must not turn
    // into a multi-gigabyte scratch allocation.
    const MAX_SCRATCH_PX: f32 = 4096.0;
    if w > MAX_SCRATCH_PX || h > MAX_SCRATCH_PX {
        return;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (sw, sh) = (w as u32, h as u32);
    let Some(mut scratch) = Pixmap::new(sw, sh) else {
        return;
    };
    let mut mask_paint = Paint::default();
    mask_paint.set_color_rgba8(255, 255, 255, 255);
    mask_paint.anti_alias = true;
    scratch.fill_path(
        &sk_path,
        &mask_paint,
        FillRule::Winding,
        Transform::from_translate(-x0, -y0),
        None,
    );
    let mut cov: Vec<f32> = scratch
        .data()
        .chunks_exact(4)
        .map(|px| f32::from(px[3]) / 255.0)
        .collect();
    gaussian_blur_alpha(&mut cov, sw as usize, sh as usize, sigma, radius as usize);
    // Composite: straight-alpha source-over, the same arithmetic
    // `tiny_skia` itself would do for a premultiplied fill, done by hand
    // because the source here is a per-pixel coverage buffer rather than
    // any shader `tiny_skia` can express.
    let peak = f32::from(color.a) / 255.0;
    let (pw, ph) = (pixmap.width() as i64, pixmap.height() as i64);
    let dst = pixmap.pixels_mut();
    for sy in 0..sh as i64 {
        let ty = sy + y0 as i64;
        if ty < 0 || ty >= ph {
            continue;
        }
        for sx in 0..sw as i64 {
            let tx = sx + x0 as i64;
            if tx < 0 || tx >= pw {
                continue;
            }
            let a = cov[(sy as usize) * (sw as usize) + sx as usize] * peak;
            if a <= 0.0 {
                continue;
            }
            let a = a.min(1.0);
            let idx = (ty * pw + tx) as usize;
            let d = dst[idx].demultiply();
            let blend = |s: u8, d: u8| -> u8 {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                {
                    (f32::from(s) * a + f32::from(d) * (1.0 - a)).round().clamp(0.0, 255.0) as u8
                }
            };
            let out_a = a + (f32::from(d.alpha()) / 255.0) * (1.0 - a);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let out_a8 = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            if let Some(px) = tiny_skia::ColorU8::from_rgba(
                blend(color.r, d.red()),
                blend(color.g, d.green()),
                blend(color.b, d.blue()),
                out_a8,
            )
            .premultiply()
            .into()
            {
                dst[idx] = px;
            }
        }
    }
}

/// [`fill_glyph_path_blurred`]'s sibling for a text REFLECTION: the glyph's coverage, blurred when `sigma` is positive (an unblurred mirror image is plain anti-aliased coverage), is
/// multiplied by `ramp.alpha_at(row centre)` and composited over `pixmap` in `color` -- straight-alpha source-over by hand, the same arithmetic as [`fill_glyph_path_blurred`]. A degenerate
/// outline or an outline entirely outside the target paints nothing.
pub(crate) fn fill_glyph_path_reflected(
    pixmap: &mut Pixmap,
    path: &GlyphPath,
    color: Rgba8,
    sigma: f32,
    ramp: &ReflectionRamp,
) {
    if color.a == 0 {
        return;
    }
    let Some(sk_path) = glyph_sk_path(path) else {
        return;
    };
    let sigma = if sigma.is_finite() && sigma > 0.0 {
        sigma
    } else {
        0.0
    };
    let radius = if sigma > 0.0 {
        (sigma * 3.0).ceil().max(1.0)
    } else {
        0.0
    };
    let bounds = sk_path.bounds();
    let x0 = (bounds.left() - radius).floor();
    let y0 = (bounds.top() - radius).floor();
    let w = (bounds.right() + radius).ceil() - x0;
    let h = (bounds.bottom() + radius).ceil() - y0;
    if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
        return;
    }
    const MAX_SCRATCH_PX: f32 = 4096.0;
    if w > MAX_SCRATCH_PX || h > MAX_SCRATCH_PX {
        return;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (sw, sh) = (w as u32, h as u32);
    let Some(mut scratch) = Pixmap::new(sw, sh) else {
        return;
    };
    let mut mask_paint = Paint::default();
    mask_paint.set_color_rgba8(255, 255, 255, 255);
    mask_paint.anti_alias = true;
    scratch.fill_path(
        &sk_path,
        &mask_paint,
        FillRule::Winding,
        Transform::from_translate(-x0, -y0),
        None,
    );
    let mut cov: Vec<f32> = scratch
        .data()
        .chunks_exact(4)
        .map(|px| f32::from(px[3]) / 255.0)
        .collect();
    if sigma > 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        gaussian_blur_alpha(&mut cov, sw as usize, sh as usize, sigma, radius as usize);
    }
    let peak = f32::from(color.a) / 255.0;
    let (pw, ph) = (i64::from(pixmap.width()), i64::from(pixmap.height()));
    let dst = pixmap.pixels_mut();
    #[allow(clippy::cast_possible_truncation)]
    let (origin_x, origin_y) = (x0 as i64, y0 as i64);
    for sy in 0..i64::from(sh) {
        let ty = sy + origin_y;
        if ty < 0 || ty >= ph {
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let row_alpha = ramp.alpha_at(ty as f32 + 0.5) * peak;
        if row_alpha <= 0.0 {
            continue;
        }
        for sx in 0..i64::from(sw) {
            let tx = sx + origin_x;
            if tx < 0 || tx >= pw {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let a = cov[(sy as usize) * (sw as usize) + sx as usize] * row_alpha;
            if a <= 0.0 {
                continue;
            }
            let a = a.min(1.0);
            #[allow(clippy::cast_sign_loss)]
            let idx = (ty * pw + tx) as usize;
            let d = dst[idx].demultiply();
            let blend = |s: u8, d: u8| -> u8 {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                {
                    (f32::from(s) * a + f32::from(d) * (1.0 - a))
                        .round()
                        .clamp(0.0, 255.0) as u8
                }
            };
            let out_a = a + (f32::from(d.alpha()) / 255.0) * (1.0 - a);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let out_a8 = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            if let Some(px) = tiny_skia::ColorU8::from_rgba(
                blend(color.r, d.red()),
                blend(color.g, d.green()),
                blend(color.b, d.blue()),
                out_a8,
            )
            .premultiply()
            .into()
            {
                dst[idx] = px;
            }
        }
    }
}

/// Separable gaussian blur over a single-channel coverage buffer, in
/// place.
///
/// Two 1-D passes rather than one 2-D kernel — the same `O(n * r)` split
/// [`crate::render`]'s own fidelity tooling uses, and the reason a 3-sigma
/// radius stays affordable at text sizes. Edges clamp to zero (a shadow
/// has nothing outside its own scratch buffer, which is already padded by
/// the full radius), so no coverage is invented at the border.
fn gaussian_blur_alpha(buf: &mut [f32], w: usize, h: usize, sigma: f32, radius: usize) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let mut kernel: Vec<f32> = (0..=2 * radius)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let x = i as f32 - radius as f32;
            (-(x * x) / (2.0 * sigma * sigma)).exp()
        })
        .collect();
    let sum: f32 = kernel.iter().sum();
    if sum <= 0.0 {
        return;
    }
    for k in &mut kernel {
        *k /= sum;
    }
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (i, &k) in kernel.iter().enumerate() {
                let sx = x as isize + i as isize - radius as isize;
                if sx >= 0 && (sx as usize) < w {
                    acc += k * buf[y * w + sx as usize];
                }
            }
            tmp[y * w + x] = acc;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (i, &k) in kernel.iter().enumerate() {
                let sy = y as isize + i as isize - radius as isize;
                if sy >= 0 && (sy as usize) < h {
                    acc += k * tmp[sy as usize * w + x];
                }
            }
            buf[y * w + x] = acc;
        }
    }
}

pub(crate) fn glyph_sk_path(path: &GlyphPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for cmd in &path.commands {
        match *cmd {
            GlyphPathCommand::MoveTo(x, y) => pb.move_to(x, y),
            GlyphPathCommand::LineTo(x, y) => pb.line_to(x, y),
            GlyphPathCommand::QuadTo(cx, cy, x, y) => pb.quad_to(cx, cy, x, y),
            GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                pb.cubic_to(cx0, cy0, cx1, cy1, x, y);
            }
            GlyphPathCommand::Close => pb.close(),
        }
    }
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

/// The whole-pixel box `(min_x, min_y, max_x, max_y)` of a quad that is the unrotated whole-pixel box an axis-aligned shape snaps to, else `None`.
fn whole_pixel_box(quad: &QuadPath) -> Option<(f64, f64, f64, f64)> {
    let [(tlx, tly), (trx, try_), (brx, bry), (blx, bly)] = quad.corners;
    let unrotated = tly == try_ && tlx == blx && trx == brx && bly == bry;
    let whole = quad
        .corners
        .iter()
        .all(|&(x, y)| (x - x.round()).abs() < 1e-3 && (y - y.round()).abs() < 1e-3);
    if !unrotated || !whole {
        return None;
    }
    Some((
        f64::from(tlx.min(trx)),
        f64::from(tly.min(bly)),
        f64::from(tlx.max(trx)),
        f64::from(tly.max(bly)),
    ))
}

/// Paint `paint` through `coverage` ([`crate::gdip::Coverage`]): the pixel-aligned block it covers is filled without anti-aliasing of its own and the per-pixel coverage is the mask,
/// so a solid colour, a gradient and an image take PowerPoint's edge alike. `scratch` is the canvas-sized mask kept between fills; only the block just written is ever read.
fn fill_with_coverage(
    pixmap: &mut Pixmap,
    scratch: &mut Option<tiny_skia::Mask>,
    coverage: &crate::gdip::Coverage,
    paint: &Paint,
) {
    let (w, h) = (pixmap.width(), pixmap.height());
    if scratch
        .as_ref()
        .is_none_or(|m| m.width() != w || m.height() != h)
    {
        *scratch = tiny_skia::Mask::new(w, h);
    }
    let Some(mask) = scratch.as_mut() else {
        return;
    };
    let (bx, by, bw, bh) = (
        coverage.x0 as usize,
        coverage.y0 as usize,
        coverage.width as usize,
        coverage.height as usize,
    );
    if bx + bw > w as usize || by + bh > h as usize {
        return;
    }
    let data = mask.data_mut();
    for row in 0..bh {
        let dst = (by + row) * w as usize + bx;
        data[dst..dst + bw].copy_from_slice(&coverage.data[row * bw..(row + 1) * bw]);
    }
    let Some(rect) = Rect::from_xywh(bx as f32, by as f32, bw as f32, bh as f32) else {
        return;
    };
    let mut paint = paint.clone();
    paint.anti_alias = false;
    pixmap.fill_rect(rect, &paint, Transform::identity(), Some(mask));
}

/// Whether a quad that is no whole-pixel box and no shape rotated off the grid (an upright shape at a fractional position: a staircase quad of an odd-height slide, say) is sampled too.
/// Measured both ways on the corpus; see `docs/PROGRESS.md`.
const SAMPLE_OFF_GRID_UPRIGHT_QUADS: bool = false;

/// `quad`'s four corners at their EXACT position, in `f64`: the shift the paint loop moved a shape rotated off the pixel grid by ([`TinySkiaBackend::begin_shape_fills`]) taken back out.
fn exact_corners(quad: &QuadPath, shift: (f32, f32)) -> [(f64, f64); 4] {
    quad.corners.map(|(x, y)| {
        (
            f64::from(x) - f64::from(shift.0),
            f64::from(y) - f64::from(shift.1),
        )
    })
}

/// The device affine of `quad`'s `[-1, 1]^2` local frame at its exact position: [`quad_ellipse_transform`]'s map, in `f64` and with the shift taken out.
fn exact_affine(quad: &QuadPath, shift: (f32, f32)) -> crate::gdip::Affine {
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = exact_corners(quad, shift);
    let (ax, ay) = ((trx - tlx) / 2.0, (try_ - tly) / 2.0);
    let (cx, cy) = ((blx - tlx) / 2.0, (bly - tly) / 2.0);
    [ax, ay, cx, cy, tlx + ax + cx, tly + ay + cy]
}

/// Whether `quad` is a box on whole pixels with its sides along the pixel grid (a quarter turn counts): the sampler and `tiny_skia` paint it identically, and `tiny_skia` is faster.
fn is_whole_pixel_box(quad: &QuadPath) -> bool {
    let c = quad.corners;
    let whole = c
        .iter()
        .all(|&(x, y)| (x - x.round()).abs() < 1e-3 && (y - y.round()).abs() < 1e-3);
    let axis = (0..4).all(|i| {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        (a.0 - b.0).abs() < 1e-3 || (a.1 - b.1).abs() < 1e-3
    });
    whole && axis
}

/// `quad` with the shift the paint loop moved it by taken back out, still in `f32` (for the path builders that take a [`QuadPath`]).
fn unshifted_quad(quad: &QuadPath, shift: (f32, f32)) -> QuadPath {
    QuadPath {
        corners: quad.corners.map(|(x, y)| (x - shift.0, y - shift.1)),
    }
}

/// The polylines of `path` (device pixels), each with whether it is closed: straight segments as they are and every curve flattened the way a fill's is ([`crate::gdip::PolyBuilder`]).
fn path_polylines(path: &tiny_skia::Path) -> Vec<(Vec<(f64, f64)>, bool)> {
    use tiny_skia::PathSegment;
    let snap = |v: f32| (f64::from(v) * 1024.0).round() / 1024.0;
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut out = Vec::new();
    let mut builder: Option<crate::gdip::PolyBuilder> = None;
    let mut cur = (0.0_f64, 0.0_f64);
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                if let Some(b) = builder.take() {
                    out.push((b.finish(), false));
                }
                let (x, y) = (snap(p.x), snap(p.y));
                let mut b = crate::gdip::PolyBuilder::new(identity);
                b.move_to(x, y);
                builder = Some(b);
                cur = (x, y);
            }
            PathSegment::LineTo(p) => {
                if let Some(b) = builder.as_mut() {
                    let (x, y) = (snap(p.x), snap(p.y));
                    b.line_to(x, y);
                    cur = (x, y);
                }
            }
            PathSegment::QuadTo(c, p) => {
                if let Some(b) = builder.as_mut() {
                    let (cx, cy, x, y) = (snap(c.x), snap(c.y), snap(p.x), snap(p.y));
                    let third = 2.0 / 3.0;
                    b.cubic_to(
                        cur.0 + third * (cx - cur.0),
                        cur.1 + third * (cy - cur.1),
                        x + third * (cx - x),
                        y + third * (cy - y),
                        x,
                        y,
                    );
                    cur = (x, y);
                }
            }
            PathSegment::CubicTo(c1, c2, p) => {
                if let Some(b) = builder.as_mut() {
                    let (x, y) = (snap(p.x), snap(p.y));
                    b.cubic_to(snap(c1.x), snap(c1.y), snap(c2.x), snap(c2.y), x, y);
                    cur = (x, y);
                }
            }
            PathSegment::Close => {
                if let Some(b) = builder.take() {
                    out.push((b.finish(), true));
                }
            }
        }
    }
    if let Some(b) = builder.take() {
        out.push((b.finish(), false));
    }
    out
}

/// The outline of a CLOSED path of `half` x 2 pixels' pen as PowerPoint widens it: the flattened centre polygon offset outwards and inwards by `half` with a miter at every vertex (a bevel past
/// `tiny_skia`'s miter limit of 8), the vertices rounded up to the fixed-point grid, the inner contour wound the other way so the ring is what non-zero winding leaves. Measured on `gen_stroke0_decks.py`'s
/// 60 x 40 ellipses: pens of 3, 4 and 6 px 130 / 142 / 164 units over nine cells with `tiny_skia`'s offset curves, 35 / 37 / 41 with this (two concentric ellipses: no better than `tiny_skia`).
/// A contour the pen swallows (the inner offset turns inside out) is a solid disc.
fn offset_ring_contours(path: &tiny_skia::Path, half: f64) -> Vec<Vec<(f64, f64)>> {
    fn signed_area(poly: &[(f64, f64)]) -> f64 {
        (0..poly.len())
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f64>()
            / 2.0
    }
    fn offset(poly: &[(f64, f64)], d: f64, sign: f64) -> Vec<(f64, f64)> {
        let n = poly.len();
        let normal = |a: (f64, f64), b: (f64, f64)| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            (sign * dy / len, -sign * dx / len)
        };
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let (p0, p1, p2) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let (n1, n2) = (normal(p0, p1), normal(p1, p2));
            let den = 1.0 + n1.0 * n2.0 + n1.1 * n2.1;
            let tip = (
                (n1.0 + n2.0) * d / den.max(1e-9),
                (n1.1 + n2.1) * d / den.max(1e-9),
            );
            if den > 1e-6 && tip.0.hypot(tip.1) <= 8.0 * d.abs() {
                out.push((p1.0 + tip.0, p1.1 + tip.1));
            } else {
                out.push((p1.0 + n1.0 * d, p1.1 + n1.1 * d));
                out.push((p1.0 + n2.0 * d, p1.1 + n2.1 * d));
            }
        }
        out
    }
    let mut out = Vec::new();
    for (mut points, _closed) in path_polylines(path) {
        points.dedup();
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() < 3 {
            continue;
        }
        let area = signed_area(&points);
        if area == 0.0 {
            continue;
        }
        // the sign that makes `offset` run outwards for this winding
        let sign = if area > 0.0 { 1.0 } else { -1.0 };
        let outer = offset(&points, half, sign);
        let inner = offset(&points, -half, sign);
        out.push(crate::gdip::fixed_polygon(&outer));
        let swallowed = signed_area(&inner) * area <= 0.0;
        if !swallowed {
            let mut inner = crate::gdip::fixed_polygon(&inner);
            inner.reverse();
            out.push(inner);
        }
    }
    out
}

/// Whether `path` is made only of closed sub-paths and has a curve in it: an ellipse, a round rect, a curved preset ([`offset_ring_contours`] widens those).
fn is_closed_curved_path(path: &tiny_skia::Path) -> bool {
    use tiny_skia::PathSegment;
    let mut curved = false;
    let mut open = false;
    let mut in_sub = false;
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(_) => {
                if in_sub {
                    open = true;
                }
                in_sub = true;
            }
            PathSegment::QuadTo(..) | PathSegment::CubicTo(..) => curved = true,
            PathSegment::Close => in_sub = false,
            PathSegment::LineTo(_) => {}
        }
    }
    curved && !open && !in_sub
}

/// PowerPoint's one-pixel pen: every segment of the path is a parallelogram whose thickness is `width` along the MINOR axis (a shallow segment is thick vertically, a steep one horizontally;
/// a 45 degree one is thick vertically), not perpendicular to the segment, so a diagonal line carries `1 / sqrt(2)` of the ink per pixel of length a perpendicular pen would: measured on
/// `gen_stroke0_decks.py`'s triangles, diamonds and ellipses (ink 0.923 / 0.707 / 0.910 of perimeter x width). Pieces share one winding so their overlaps stay inside.
fn thin_line_contours(path: &tiny_skia::Path, width: f64) -> Vec<Vec<(f64, f64)>> {
    let half = width / 2.0;
    let mut out = Vec::new();
    for (points, closed) in path_polylines(path) {
        let n = points.len();
        let segments = if closed { n } else { n.saturating_sub(1) };
        for i in 0..segments {
            let (p, q) = (points[i], points[(i + 1) % n]);
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            let o = if dx.abs() >= dy.abs() {
                (0.0, half)
            } else {
                (half, 0.0)
            };
            let mut piece = vec![
                (p.0 + o.0, p.1 + o.1),
                (q.0 + o.0, q.1 + o.1),
                (q.0 - o.0, q.1 - o.1),
                (p.0 - o.0, p.1 - o.1),
            ];
            let area: f64 = (0..4)
                .map(|k| {
                    let (a, b) = (piece[k], piece[(k + 1) % 4]);
                    a.0 * b.1 - b.0 * a.1
                })
                .sum();
            if area < 0.0 {
                piece.reverse();
            }
            out.push(crate::gdip::fixed_polygon(&piece));
        }
    }
    out
}

/// The polygons of a stroke's outline `path` (device pixels, from `tiny_skia`'s stroker): every sub-path of it, flattened by [`path_polylines`].
fn outline_contours(path: &tiny_skia::Path) -> Vec<Vec<(f64, f64)>> {
    path_polylines(path)
        .into_iter()
        .map(|(points, _closed)| points)
        .collect()
}

impl TinySkiaBackend {
    /// The paint loop is about to fill one shape's own interior: from here until [`Self::end_shape_fills`] a solid or gradient fill of a quad, ellipse, polygon or rounded rectangle takes
    /// PowerPoint's edge ([`crate::gdip`]: a flattened polygon counted on an 8 x 4 grid of point samples) instead of `tiny_skia`'s. `shift` is how far the quads handed over were moved from the
    /// shape's exact geometry (`render::slanted_shape_quad`'s `(3/32, 5/32)` for a shape rotated off the grid, zero otherwise): the sampler is that very shift, so the exact polygon is used.
    pub(crate) fn begin_shape_fills(&mut self, shift: (f32, f32)) {
        self.shape_shift = Some(shift);
    }

    /// Back to the ordinary fills: shadows, glows, text decorations and everything else that is not a shape's own interior.
    pub(crate) fn end_shape_fills(&mut self) {
        self.shape_shift = None;
    }

    /// A shape under `a:scene3d` is about to paint its own fill and outline: from here until [`Self::end_lit_layer`] everything goes into an empty layer of its own instead of onto the canvas,
    /// so that the shape's picture can be lit by itself ([`crate::light3d`]) -- the surface PowerPoint lights is the shape's fill AND its line, and nothing under it.
    pub(crate) fn begin_lit_layer(
        &mut self,
        paint: crate::light3d::Shape3dPaint,
        geometry: crate::light3d::LitGeometry,
    ) {
        self.end_lit_layer();
        let Some(canvas) = self.pixmap.take() else {
            return;
        };
        match Pixmap::new(canvas.width(), canvas.height()) {
            Some(layer) => {
                self.pixmap = Some(layer);
                self.lit_layer = Some((canvas, paint, geometry));
            }
            None => self.pixmap = Some(canvas),
        }
    }

    /// Light the layer [`Self::begin_lit_layer`] opened and lay it over the canvas (a no-op when none is open).
    pub(crate) fn end_lit_layer(&mut self) {
        let Some((canvas, paint, geometry)) = self.lit_layer.take() else {
            return;
        };
        let Some(mut layer) = self.pixmap.replace(canvas) else {
            return;
        };
        let (w, h) = (layer.width() as usize, layer.height() as usize);
        // everything the shape painted
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        {
            let data = layer.data();
            for y in 0..h {
                let row = &data[y * w * 4..(y + 1) * w * 4];
                let mut first = None;
                let mut last = 0;
                for x in 0..w {
                    if row[x * 4 + 3] != 0 {
                        if first.is_none() {
                            first = Some(x);
                        }
                        last = x;
                    }
                }
                if let Some(first) = first {
                    x0 = x0.min(first);
                    x1 = x1.max(last);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        if x0 > x1 || y0 > y1 {
            return; // the shape painted nothing
        }
        // one pixel of margin, so that the silhouette's outside is in the window wherever the canvas has room for it
        let (x0, y0) = (x0.saturating_sub(1), y0.saturating_sub(1));
        let (x1, y1) = ((x1 + 1).min(w - 1), (y1 + 1).min(h - 1));
        crate::light3d::light_layer(
            layer.data_mut(),
            w,
            (x0, y0, x1 - x0 + 1, y1 - y0 + 1),
            &paint,
            &geometry,
        );
        let Some(canvas) = self.pixmap.as_mut() else {
            return;
        };
        let (src, dst) = (layer.data(), canvas.data_mut());
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = (y * w + x) * 4;
                let a = u32::from(src[i + 3]);
                if a == 0 {
                    continue;
                }
                for c in 0..4 {
                    // premultiplied source over premultiplied destination, divided by 255 the way `tiny_skia`'s own source-over does it (`(v + 255) >> 8`), so that a
                    // see-through fill lands on the canvas exactly as it did when it was painted there directly
                    let under = (u32::from(dst[i + c]) * (255 - a) + 255) >> 8;
                    #[allow(clippy::cast_possible_truncation)]
                    {
                        dst[i + c] = (u32::from(src[i + c]) + under).min(255) as u8;
                    }
                }
            }
        }
    }

    /// Paint `paint` through the sample grid over `contours` (device pixels, non-zero winding).
    fn fill_sampled(&mut self, contours: &[Vec<(f64, f64)>], paint: &Paint) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(coverage) = crate::gdip::coverage(contours, pixmap.width(), pixmap.height()) {
            fill_with_coverage(pixmap, &mut self.mask, &coverage, paint);
        }
    }

    /// A shape's quad fill: `false` (paint it as before) outside a shape's fills, for a whole-pixel box, and for an upright quad off the grid unless [`SAMPLE_OFF_GRID_UPRIGHT_QUADS`].
    fn fill_quad_sampled(&mut self, quad: &QuadPath, paint: &Paint) -> bool {
        let Some(shift) = self.shape_shift else {
            return false;
        };
        if is_whole_pixel_box(quad) || (shift == (0.0, 0.0) && !SAMPLE_OFF_GRID_UPRIGHT_QUADS) {
            return false;
        }
        self.fill_sampled(
            &[crate::gdip::fixed_polygon(&exact_corners(quad, shift))],
            paint,
        );
        true
    }

    /// An ellipse fill: inside a shape's fills every ellipse (rotated, stretched or on a whole-pixel box) is sampled; elsewhere only the axis-aligned whole-pixel box, as it always was.
    fn fill_ellipse_sampled(&mut self, quad: &QuadPath, paint: &Paint) -> bool {
        let m = if let Some(shift) = self.shape_shift {
            exact_affine(quad, shift)
        } else {
            let Some((x0, y0, x1, y1)) = whole_pixel_box(quad) else {
                return false;
            };
            if x1 <= x0 || y1 <= y0 {
                return false;
            }
            crate::gdip::box_affine(x0, y0, x1, y1)
        };
        self.fill_sampled(&[crate::gdip::flatten_ellipse_affine(&m)], paint);
        true
    }

    /// A straight-edge polygon preset's fill.
    fn fill_polygon_sampled(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: &Paint,
    ) -> bool {
        let Some(shift) = self.shape_shift else {
            return false;
        };
        let Some(polygon) = crate::gdip::flatten_polygon(&exact_affine(quad, shift), local_points)
        else {
            return false;
        };
        self.fill_sampled(&[polygon], paint);
        true
    }

    /// A polygon preset with holes: every contour in one non-zero-winding fill.
    fn fill_polygon_multi_sampled(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        paint: &Paint,
    ) -> bool {
        let Some(shift) = self.shape_shift else {
            return false;
        };
        let m = exact_affine(quad, shift);
        let polygons: Vec<_> = contours
            .iter()
            .filter_map(|c| crate::gdip::flatten_polygon(&m, c))
            .collect();
        if polygons.is_empty() {
            return false;
        }
        self.fill_sampled(&polygons, paint);
        true
    }

    /// A shape's outline as PowerPoint draws it, counted on the sample grid like a fill; `path` is the shape's own geometry in device pixels at its EXACT position. `false` (paint it as
    /// before) outside a shape's own fills.
    ///
    /// **A shape turned off the pixel grid** keeps the pen's exact width (the caller hands it over unrounded) and its outline is the polygon `tiny_skia`'s stroker builds from the path
    /// (`gen_stroke_decks.py`: squares, lines and triangles at 5 to 85 degrees go from 2166 / 1378 / 1771 units off PowerPoint to 45 / 22 / 50 over 45 cells each).
    ///
    /// **A shape that is not turned** has a pen of a whole number of pixels, and an ODD pen (1, 3, 5) is centred on pixel centres, which moves the path `(+0.5, +0.5)` (3 px triangles:
    /// 1590 -> 0.0 over nine cells). A pen of one pixel is a thin line ([`thin_line_contours`]); a wider one is the stroker's outline.
    fn stroke_sampled(&mut self, path: &tiny_skia::Path, stroke: &Stroke, paint: &Paint) -> bool {
        let Some(shift) = self.shape_shift else {
            return false;
        };
        let turned = shift != (0.0, 0.0);
        let pen = stroke.width.round();
        if !turned && pen < 1.0 {
            return false;
        }
        let centred;
        let path = if !turned && pen % 2.0 == 1.0 {
            let Some(moved) = path.clone().transform(Transform::from_translate(0.5, 0.5)) else {
                return false;
            };
            centred = moved;
            &centred
        } else {
            path
        };
        let dashed;
        let path = match &stroke.dash {
            Some(dash) => {
                let Some(d) = path.dash(dash, 1.0) else {
                    return false;
                };
                dashed = d;
                &dashed
            }
            None => path,
        };
        let contours = if !turned && pen == 1.0 {
            thin_line_contours(path, 1.0)
        } else if is_closed_curved_path(path) && stroke.line_join == tiny_skia::LineJoin::Miter {
            offset_ring_contours(path, f64::from(stroke.width) / 2.0)
        } else {
            let Some(outline) = path.stroke(stroke, 1.0) else {
                return false;
            };
            outline_contours(&outline)
        };
        if contours.is_empty() {
            return false;
        }
        self.fill_sampled(&contours, paint);
        true
    }

    /// A rounded rectangle's fill.
    fn fill_round_rect_sampled(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        paint: &Paint,
    ) -> bool {
        let Some(shift) = self.shape_shift else {
            return false;
        };
        let Some(polygon) = crate::gdip::flatten_round_rect(
            &exact_affine(quad, shift),
            f64::from(corner_radius_pct),
        ) else {
            return false;
        };
        self.fill_sampled(&[polygon], paint);
        true
    }
}

/// The ellipse inscribed in `quad`'s true parallelogram: a unit circle
/// ([`push_unit_circle`]) with [`quad_ellipse_transform`] applied to its
/// control points — exact, not an approximation, since cubic Beziers are
/// affine-invariant (the image of a Bezier curve under an affine map is
/// exactly the Bezier curve of the mapped control points). The control
/// points are transformed into device space *before* filling/stroking
/// (rather than passing the transform to `fill_path`/`stroke_path`
/// directly), so a hairline `width_px` stroke stays a constant
/// device-pixel width regardless of the quad's aspect ratio — the same
/// posture [`quad_path`]'s already-device-space corners give `fill_quad`/
/// `stroke_quad`.
///
/// **Not [`PathBuilder::push_oval`] on the unit circle, which this used to
/// be.** `push_oval` is conics split into quadratic Beziers at a tolerance
/// of 0.25 in the path's OWN units, so on a radius-1 circle it is eight
/// quads, each bulging `+0.31%` of the radius at its middle, and scaling
/// the path up scales the bulge with it: 1.6 px on the 528 px semi-axis of
/// `lo_sd_crop-to-shape`'s ellipse-cropped picture, where PowerPoint and
/// LibreOffice are round to 0.02%. Built at device size `push_oval` would
/// have split finer, but the affine-invariance above needs the unit circle,
/// so the unit circle itself is now eight cubics.
fn quad_ellipse_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    push_unit_circle(&mut pb);
    pb.finish()?.transform(quad_ellipse_transform(quad))
}

/// [`quad_ellipse_path`]'s sibling for an OUTLINE that takes PowerPoint's rasteriser: the ellipse as the four quarter-arc cubics a fill is flattened from ([`crate::gdip::flatten_ellipse_affine`]),
/// not eight of 45 degrees, so the flattened outline has the vertices PowerPoint's has.
fn quad_ellipse_quarter_path(quad: &QuadPath) -> Option<tiny_skia::Path> {
    let k = QUARTER_ARC_KAPPA;
    let mut pb = PathBuilder::new();
    pb.move_to(1.0, 0.0);
    pb.cubic_to(1.0, k, k, 1.0, 0.0, 1.0);
    pb.cubic_to(-k, 1.0, -1.0, k, -1.0, 0.0);
    pb.cubic_to(-1.0, -k, -k, -1.0, 0.0, -1.0);
    pb.cubic_to(k, -1.0, 1.0, -k, 1.0, 0.0);
    pb.close();
    pb.finish()?.transform(quad_ellipse_transform(quad))
}

/// The unit circle as eight cubic Beziers, one per 45 degrees, round to about
/// a millionth of the radius. It starts at the rightmost point and runs
/// toward `+y` (clockwise on screen), as `push_oval` did, because a dashed
/// outline's phase starts there.
///
/// Each cubic goes from `p` to `q`, 45 degrees on, with its handles along the
/// circle's tangents there (`(-y, x)`) at the length `(4 / 3) * tan(pi / 16)`.
fn push_unit_circle(pb: &mut PathBuilder) {
    use std::f32::consts::FRAC_1_SQRT_2 as C;
    const HANDLE: f32 = 0.265_216_5;
    let points = [
        (1.0, 0.0),
        (C, C),
        (0.0, 1.0),
        (-C, C),
        (-1.0, 0.0),
        (-C, -C),
        (0.0, -1.0),
        (C, -C),
    ];
    pb.move_to(1.0, 0.0);
    for (&(px, py), &(qx, qy)) in points.iter().zip(points.iter().cycle().skip(1)) {
        pb.cubic_to(
            px - HANDLE * py,
            py + HANDLE * px,
            qx + HANDLE * qy,
            qy - HANDLE * qx,
            qx,
            qy,
        );
    }
    pb.close();
}

/// A closed straight-edge polygon inscribed in `quad`'s true
/// parallelogram: `local_points` (`crate::scene::PathKind`'s shared
/// centered `[-1,1]^2` local frame — the *same* frame/transform
/// [`quad_ellipse_path`] uses) mapped through [`quad_ellipse_transform`]
/// and connected in order. Unlike the ellipse case this needs no curve
/// fitting at all — an affine map sends straight line segments to
/// straight line segments exactly, so this is exact for the identical
/// reason [`quad_ellipse_path`]'s Bezier control-point mapping is exact
/// (affine-invariance), just without even needing a curve representation.
/// `None` if `local_points` has fewer than 3 vertices (nothing to
/// fill/stroke) or the finished path is otherwise degenerate.
fn quad_polygon_path(quad: &QuadPath, local_points: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let (&(x0, y0), rest) = local_points.split_first()?;
    if rest.len() < 2 {
        return None; // fewer than 3 vertices total
    }
    let transform = quad_ellipse_transform(quad);
    let mut pb = PathBuilder::new();
    let (dx0, dy0) = map_point(transform, x0, y0);
    pb.move_to(dx0, dy0);
    for &(lx, ly) in rest {
        let (dx, dy) = map_point(transform, lx, ly);
        pb.line_to(dx, dy);
    }
    pb.close();
    pb.finish()
}

/// Several closed straight-edge contours inscribed in `quad`'s true
/// parallelogram, assembled into **one** `tiny_skia::Path` — the builder
/// behind [`RasterBackend::fill_quad_polygon_multi`]. Each contour is
/// mapped and connected exactly as [`quad_polygon_path`] maps its single
/// one (same frame, same [`quad_ellipse_transform`], same exactness
/// argument), and each gets its own `move_to`/`close` pair, which is what
/// makes them sub-paths of one path rather than separate paths.
///
/// That distinction is the entire point: a nonzero-winding fill counts
/// crossings across the whole path, so a contour wound against the one
/// containing it leaves a hole. Contours with fewer than 3 vertices are
/// skipped; `None` if that leaves no contour at all, or if the finished
/// path is otherwise degenerate.
fn quad_polygon_multi_path(
    quad: &QuadPath,
    contours: &[Vec<(f32, f32)>],
) -> Option<tiny_skia::Path> {
    let transform = quad_ellipse_transform(quad);
    let mut pb = PathBuilder::new();
    let mut emitted = false;
    for contour in contours {
        let Some((&(x0, y0), rest)) = contour.split_first() else {
            continue;
        };
        if rest.len() < 2 {
            continue; // fewer than 3 vertices total
        }
        let (dx0, dy0) = map_point(transform, x0, y0);
        pb.move_to(dx0, dy0);
        for &(lx, ly) in rest {
            let (dx, dy) = map_point(transform, lx, ly);
            pb.line_to(dx, dy);
        }
        pb.close();
        emitted = true;
    }
    if !emitted {
        return None;
    }
    pb.finish()
}

/// An **open** (never closed, unlike [`quad_polygon_path`]) cubic-Bezier
/// path inscribed in `quad`'s true parallelogram — `crate::scene::
/// PathKind::{CurvedConnector2,CurvedConnector3,CurvedConnector4,
/// CurvedConnector5}`'s own shared entry point, backing
/// [`RasterBackend::stroke_quad_curve`]. `local_points` in the identical
/// centered `[-1,1]^2` local frame [`quad_polygon_path`]'s own doc
/// comment establishes, mapped through the identical
/// [`quad_ellipse_transform`] (an affine map sends cubic Beziers to cubic
/// Beziers exactly, the same affine-invariance argument
/// [`quad_round_rect_path`]'s own doc comment already makes for its own
/// hand-built corner arcs) — but laid out as `[moveTo, (control1,
/// control2, end)*]` (see `crate::scene::PathKind::curve_points`'s own
/// doc comment for the exact shape and per-preset derivation) rather than
/// a plain vertex list, and never `close()`d: every `curvedConnector*`
/// preset's own real `<a:pathLst><a:path fill="none">` is a single open
/// sub-path from the box's own top-left to bottom-right corner, not a
/// closed loop back to its own start.
///
/// `None` if `local_points` has fewer than 4 entries or `(len - 1) % 3 !=
/// 0` (not a valid `[start, then whole cubic triples]` shape) or the
/// finished path is otherwise degenerate.
fn quad_curve_path(quad: &QuadPath, local_points: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let (&(x0, y0), rest) = local_points.split_first()?;
    if rest.is_empty() || rest.len() % 3 != 0 {
        return None;
    }
    let transform = quad_ellipse_transform(quad);
    let mut pb = PathBuilder::new();
    let (dx0, dy0) = map_point(transform, x0, y0);
    pb.move_to(dx0, dy0);
    for chunk in rest.chunks_exact(3) {
        let (c1x, c1y) = map_point(transform, chunk[0].0, chunk[0].1);
        let (c2x, c2y) = map_point(transform, chunk[1].0, chunk[1].1);
        let (ex, ey) = map_point(transform, chunk[2].0, chunk[2].1);
        pb.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
    }
    pb.finish()
}

/// The standard cubic-Bezier constant for a one-quarter-turn circular (or,
/// scaled per axis, elliptical) arc: `4/3 * (sqrt(2) - 1)`. The same
/// value every mainstream 2D graphics library uses for this exact
/// approximation — not independently re-derived here, just reused for
/// [`quad_round_rect_path`]'s own hand-built corner arcs, which need a
/// *per-axis* radius `PathBuilder::push_oval` itself has no parameter for.
/// (`tiny_skia`'s own `push_oval` is NOT a four-cubic circle: it is conics
/// split into quads, see [`quad_ellipse_path`].)
pub(crate) const QUARTER_ARC_KAPPA: f32 = 0.552_284_75;

/// A closed rounded-rectangle path inscribed in `quad`'s true
/// parallelogram: axis-aligned in the same centered `[-1,1]^2` local
/// frame [`quad_ellipse_path`]/[`quad_polygon_path`] already share,
/// corner radius `adj_pct` — `prstGeom prst="roundRect"`'s own `adj`
/// guide restated as ECMA-376 20.1.9.20's own `adj/100000` fraction
/// (`0.0` = square corners, the formula's own documented maximum `0.5` =
/// a full "stadium" capsule on the shape's shorter side) — of *the
/// shape's own shorter local axis*, i.e. ECMA's own `radius = adj/100000
/// * min(w, h)` formula, evaluated in the shape's local (unrotated) EMU
/// space exactly as the spec defines it, *before* the affine map to
/// device space carries it to wherever the shape's actual rotation/flip
/// puts it (RN-REQ-16). `adj_pct` is clamped to `0.0..=0.5` here — the
/// preset's own real `<a:gdLst><a:gd name="a" fmla="pin 0 adj
/// 50000"/></a:gdLst>` guide constraint, not an invented safety clamp:
/// without it an authored `adj` above 50000 would compute a radius
/// larger than half the shorter side, producing self-overlapping corner
/// arcs (a "bowtie", the same failure mode this crate's own polygon
/// winding-order discipline elsewhere in this module exists to avoid).
///
/// **Why the local radius must be anisotropic, not a single fixed value
/// (this function's own central correctness argument):** [`quad_ellipse_
/// transform`]'s two basis-vector lengths — `len_x` along local +x,
/// `len_y` along local +y — are each half this *specific* shape's own
/// device-px width/height (post-rotation-and-scale, but pre-aspect-
/// distortion: a PowerPoint shape's own local-to-device map is always a
/// pure rotation/flip of a per-axis scale, never a shear). Whenever the
/// shape itself is not square, `len_x != len_y`. A single fixed local
/// radius `r` (the same value on both axes) would map to a device-space
/// ellipse of semi-axes `(len_x*r, len_y*r)` — visibly non-circular
/// corners on any wide-or-tall round rectangle, not the equal-radius-
/// in-both-axes circular arc ECMA-376 actually defines. This function
/// instead computes one target *device*-px radius, `r_device = adj_pct *
/// 2 * min(len_x, len_y)` (ECMA's own `min(w,h)` restated in half-extent
/// terms), then a *separate* local radius per axis — `rx = r_device /
/// len_x`, `ry = r_device / len_y` — so that mapping `(len_x*rx,
/// len_y*ry)` back out of local space gives `(r_device, r_device)` in
/// *both* axes: a true circle (or, under the shape's own rotation, a
/// true rotated circle — not an ellipse), for the identical affine-
/// invariance reason [`quad_ellipse_path`]'s own doc comment already
/// argues for the general rotated-ellipse case, just applied per corner
/// instead of to the whole shape at once. Each corner is one cubic
/// Bezier, control points at the standard `kappa * radius` tangent-line
/// offset from each corner's own straight-edge endpoints (the textbook
/// rounded-rect approximation, applied per axis) — affine-invariant for
/// the same reason [`quad_ellipse_path`]'s own control points are, so
/// mapping the finished *local* path through `quad_ellipse_transform`
/// preserves this exactly, approximation error included, not
/// introducing any new one.
///
/// `None` if `quad`'s own basis vectors are degenerate (zero width or
/// height — nothing to inscribe a rounded rectangle in) or the finished
/// path is otherwise degenerate.
fn quad_round_rect_path(quad: &QuadPath, adj_pct: f32) -> Option<tiny_skia::Path> {
    let transform = quad_ellipse_transform(quad);
    let len_x = transform.sx.hypot(transform.ky);
    let len_y = transform.kx.hypot(transform.sy);
    if len_x <= 0.0 || len_y <= 0.0 {
        return None;
    }
    let r_device = adj_pct.clamp(0.0, 0.5) * 2.0 * len_x.min(len_y);
    let rx = (r_device / len_x).min(1.0);
    let ry = (r_device / len_y).min(1.0);
    let k = QUARTER_ARC_KAPPA;

    // Top edge (left to right), then clockwise through the four corners —
    // the same perimeter winding [`quad_path`]'s own corner order already
    // establishes. Each corner is a quarter-turn cubic Bezier from the
    // straight edge just walked onto the next one, control points at
    // `kappa * r` (per axis) along each edge's own tangent direction from
    // the corner's straight-edge endpoint — see this function's own doc
    // comment for the full derivation.
    let mut pb = PathBuilder::new();
    pb.move_to(-1.0 + rx, -1.0);
    pb.line_to(1.0 - rx, -1.0);
    pb.cubic_to(
        1.0 - rx * (1.0 - k),
        -1.0,
        1.0,
        -1.0 + ry * (1.0 - k),
        1.0,
        -1.0 + ry,
    );
    pb.line_to(1.0, 1.0 - ry);
    pb.cubic_to(
        1.0,
        1.0 - ry * (1.0 - k),
        1.0 - rx * (1.0 - k),
        1.0,
        1.0 - rx,
        1.0,
    );
    pb.line_to(-1.0 + rx, 1.0);
    pb.cubic_to(
        -1.0 + rx * (1.0 - k),
        1.0,
        -1.0,
        1.0 - ry * (1.0 - k),
        -1.0,
        1.0 - ry,
    );
    pb.line_to(-1.0, -1.0 + ry);
    pb.cubic_to(
        -1.0,
        -1.0 + ry * (1.0 - k),
        -1.0 + rx * (1.0 - k),
        -1.0,
        -1.0 + rx,
        -1.0,
    );
    pb.close();
    pb.finish()?.transform(transform)
}

/// The affine map from an image's own local pixel-index frame (`(0, 0)`
/// at its own top-left, `(width, height)` at its own bottom-right, +y
/// down — ordinary raster/device-space convention, no y-flip needed
/// unlike [`glyph_sk_path`]'s font-outline case) to `quad`'s true
/// device-space parallelogram: local `(0, 0) -> corners[0]` (top-left),
/// `(width, 0) -> corners[1]` (top-right), `(0, height) -> corners[3]`
/// (bottom-left) — the exact same "3 corners fully determine a
/// parallelogram map, 4th is implied" technique
/// [`quad_ellipse_transform`] already uses, just with the image's own
/// width/height as the unit basis instead of a centered unit circle's
/// half-extents. `None` when `width`/`height` is zero (a degenerate
/// image with nothing to map).
fn quad_image_transform(quad: &QuadPath, width: f32, height: f32) -> Option<Transform> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let sx = (trx - tlx) / width;
    let ky = (try_ - tly) / width;
    let kx = (blx - tlx) / height;
    let sy = (bly - tly) / height;
    Some(Transform::from_row(sx, ky, kx, sy, tlx, tly))
}

/// The affine map from a glyph run's own shape-local, **un-rotated**
/// pen-space frame — `(0, 0)` at the shape's own un-rotated top-left
/// corner, `+x` along the shape's own un-rotated width axis, `+y` along
/// its own un-rotated height axis, both already expressed in device px
/// at the caller's own render scale, exactly the frame every
/// `pen_x`/`baseline_y` quantity in [`crate::render::paint_glyph_run`]
/// already computes in — onto `quad`'s own true, possibly rotated/
/// flipped device-space parallelogram (RN-REQ-16). This is
/// [`quad_image_transform`]'s identical "3 corners fully determine a
/// parallelogram map" technique, with one difference: an image supplies
/// its own local width/height (a property of the decoded pixel buffer,
/// unrelated to `quad`'s own size), but a glyph run's local pen-space
/// frame has no independent size of its own — its implied width/height
/// **is** the shape's own un-rotated box size, which is recoverable
/// directly from `quad`'s own edge lengths since rotation preserves
/// length (`quad`'s `TL`-`TR` edge is exactly the shape's real
/// un-rotated width in device px, whatever its rotation; likewise
/// `TL`-`BL` for height).
///
/// **A collapsed axis is not "nothing to paint" for text**, which is why
/// this no longer just forwards to [`quad_image_transform`]. A shape may
/// author `a:ext cy="0"` (or `cx="0"`) and still hold a full text body:
/// real PowerPoint lays that text out at its natural size and lets it
/// overflow the box, rather than hiding it. Forwarding gave `None` on
/// such a quad, and `transform_glyph_path_into_quad` then dropped every
/// glyph silently — `poi_with_japanese.pptx`'s own `Rectangle 3`
/// (`<a:off x="0" y="457200"/><a:ext cx="9144000" cy="0"/>`) carries most
/// of that slide's body text and rendered completely blank.
///
/// A zero-length edge also carries no direction, so there is no rotation
/// to recover along it: the only defined answer for the collapsed axis is
/// the un-rotated unit basis, which is what an unrotated shape's map is
/// anyway. Every non-degenerate quad takes the identical expressions this
/// always computed, so nothing that painted before changes.
fn glyph_frame_transform(quad: &QuadPath) -> Option<Transform> {
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let width = (trx - tlx).hypot(try_ - tly);
    let height = (blx - tlx).hypot(bly - tly);
    let (sx, ky) = if width > 0.0 {
        ((trx - tlx) / width, (try_ - tly) / width)
    } else {
        (1.0, 0.0)
    };
    let (kx, sy) = if height > 0.0 {
        ((blx - tlx) / height, (bly - tly) / height)
    } else {
        (0.0, 1.0)
    };
    Some(Transform::from_row(sx, ky, kx, sy, tlx, tly))
}

impl TextWarpBand {
    /// This band's own upper and lower envelope curves, evaluated at one
    /// local-pen-space `x` inside a shape whose own frame is
    /// `frame_w` x `frame_h` device px ([`glyph_frame_transform`]'s frame,
    /// so `(0, 0)` is the shape's un-rotated top-left corner).
    ///
    /// **`textDeflateInflate`.** ECMA-376's preset warp table defines it
    /// over the shape's rect (`h` = rect height) as
    ///
    /// ```text
    /// a   = pin(5000, adj, 95000)     dy  = a*h/100000     del = 5h/100
    /// dh1 = 45h/100                   dh2 = 55h/100
    /// y3  = 2*(dy - del) - dh1        y4  = 2*(dy + del) - dh2
    /// ```
    ///
    /// with four paths: a flat `y = 0`; a quadratic Bézier from
    /// `(l, dh1)` through control `(hc, y3)` to `(r, dh1)`; the same from
    /// `(l, dh2)` through `(hc, y4)` to `(r, dh2)`; and a flat `y = h`.
    /// Band 0 is bounded by the first pair, band 1 by the second.
    ///
    /// **Checked against real PowerPoint, not assumed.** For
    /// `Test_Examples/pptx/lo_oox_tdf139618_WordArtBitmapFill.pptx`
    /// slide 1 (`adj` = 24108, rect 755.9 x 453.5 px at 96 DPI with its
    /// top edge at y = 75.6), this evaluates to — against the measured ink
    /// extents of `ppt_png/lo_oox_tdf139618_WordArtBitmapFill.png`:
    ///
    /// | curve | at | predicted | PowerPoint |
    /// |-------|----|-----------|------------|
    /// | band 0 lower | rect centre  | 162.3 | 161 |
    /// | band 1 upper | rect centre  | 207.6 | 208 |
    /// | band 1 upper | x = 90       | 316.3 | 316 |
    /// | band 1 lower | anywhere     | 529.1 | 529 |
    ///
    /// **`textWave1`, `textWave2`, `textDoubleWave1`, `textWave4`.** One band of constant height `h - 2*y1`, its own two edges `y1` inside the rect's top and bottom, carried
    /// bodily up and down as [`wave_at`] runs through one period (`textWave1` / `textWave2`) or two (`textDoubleWave1` / `textWave4`) across the width:
    ///
    /// ```text
    /// y1 = pin(0, adj1, 20000 or 12500) * h / 100000     t = x/w
    /// d  = sign * y1 * wave(t * periods)                  wave(p) = 10 p (1 - p) (2p - 1)
    /// upper(t) = y1 + d          lower(t) = h - y1 + d
    /// ```
    ///
    /// `sign` is `+1` for `textWave1` / `textDoubleWave1` (up first) and `-1` for `textWave2` / `textWave4` (down first). The wave is ECMA-376's own cubic, which swings
    /// `0.962 y1` either way, so the band's top edge comes within `0.038 y1` of the rect's top at the crest and never quite touches it. `adj1` defaults to 12500 for the
    /// one-period presets and 6250 for the two-period ones.
    ///
    /// **`textCanUp`, `textCanDown`.** One band of constant height between two copies of one half-ellipse over the rect's whole width (`arcTo wR = w/2`, half a turn), so
    /// the band's edges stand VERTICAL at the rect's two side edges:
    ///
    /// ```text
    /// arch(t) = sqrt(1 - (2t - 1)^2)
    /// CanUp:    dy = pin(66667, adj, 100000) * h / 100000   y1 = h - dy   upper = y1 - y1 arch   lower = h - y1 arch
    /// CanDown:  dy = pin(0, adj, 33333) * h / 100000                      upper = dy arch        lower = h - dy + dy arch
    /// ```
    ///
    /// `adj` defaults to 85714 (`textCanUp`: a band six sevenths of the rect under an arc a seventh of it high) and 14286 (`textCanDown`: the same arc hanging over the
    /// same band).
    ///
    /// **Measured in PowerPoint on sixteen upright bars per preset** (`tools/ppt-calibration/gen_warp_decks.py` with `warp_cases_bars.json`, `report_warp_bars.py`), in
    /// the 296.70 x 96.94 px rect `lo_sd_tdf114848` slide 2 gives each of these six presets and in 700 x 300 and 500 x 400 px ones: every bar's two ends sit on these
    /// curves to 0.2 - 0.5 px. Two earlier readings off that slide's own glyph tops are superseded: the wave as two parabolic half-periods (up to 1.4 px off), and the cans
    /// as a parabola `a (2t - 1)^2` with `adj` 9500 and a 0.042 h inset, which is 10 px off the half-ellipse near the rect's edges.
    ///
    /// A band index past the preset's own last band clamps to that last
    /// band rather than returning a degenerate `(0, 0)` — REL-REQ-5's
    /// "degrade, don't fabricate": producers already refuse to emit a warp
    /// whose line count disagrees with its band count, so this arm is
    /// unreachable from real input and exists only so a hand-built value
    /// cannot collapse a glyph onto the rect's top edge.
    #[must_use]
    pub fn envelope_at(self, x: f32, frame_w: f32, frame_h: f32) -> (f32, f32) {
        match self.preset {
            TextWarpPreset::DeflateInflate => {
                let h = frame_h;
                let a = self.adj.clamp(5_000, 95_000) as f32;
                let dy = a * h / 100_000.0;
                let del = h * 0.05;
                let dh1 = h * 0.45;
                let dh2 = h * 0.55;
                let y3 = 2.0 * (dy - del) - dh1;
                let y4 = 2.0 * (dy + del) - dh2;
                // `t` is the position across the rect, so a glyph sitting
                // outside the rect (a line wider than its own shape)
                // extrapolates along the same Bézier rather than snapping
                // to its endpoint — clamping here would put a visible
                // kink exactly at the rect edge.
                let t = if frame_w > 0.0 { x / frame_w } else { 0.0 };
                let quad = |p0: f32, p1: f32, p2: f32| {
                    let u = 1.0 - t;
                    u * u * p0 + 2.0 * t * u * p1 + t * t * p2
                };
                if self.band == 0 {
                    (0.0, quad(dh1, y3, dh1))
                } else {
                    (quad(dh2, y4, dh2), h)
                }
            }
            TextWarpPreset::Wave1 => {
                wave_band(x, frame_w, frame_h, self.adj, WAVE_MAX_ADJ, 1.0, 1.0)
            }
            TextWarpPreset::Wave2 => {
                wave_band(x, frame_w, frame_h, self.adj, WAVE_MAX_ADJ, 1.0, -1.0)
            }
            TextWarpPreset::DoubleWave1 => {
                wave_band(x, frame_w, frame_h, self.adj, DOUBLE_WAVE_MAX_ADJ, 2.0, 1.0)
            }
            TextWarpPreset::Wave4 => wave_band(
                x,
                frame_w,
                frame_h,
                self.adj,
                DOUBLE_WAVE_MAX_ADJ,
                2.0,
                -1.0,
            ),
            TextWarpPreset::CanUp | TextWarpPreset::CanDown => {
                let h = frame_h;
                let t = if frame_w > 0.0 { x / frame_w } else { 0.0 };
                // The half-ellipse over the rect's width, as a fraction of its own height: 0 at either rect edge (where it stands vertical), 1 at the centre. Both guide
                // paths of a can are this one arc (`arcTo wR = w/2`, half a turn), a band's height apart; past the rect's edges there is no arc, so it stays 0.
                let arch = (1.0 - (2.0 * t - 1.0) * (2.0 * t - 1.0)).max(0.0).sqrt();
                if self.preset == TextWarpPreset::CanUp {
                    // `dy = pin(66667, adj, 100000) * h / 100000` is the band's height, `y1 = h - dy` the arc's.
                    #[allow(clippy::cast_precision_loss)]
                    let dy = self.adj.clamp(CAN_UP_MIN_ADJ, 100_000) as f32 * h / 100_000.0;
                    let y1 = h - dy;
                    (y1 - y1 * arch, h - y1 * arch)
                } else {
                    // `dy = pin(0, adj, 33333) * h / 100000` is the arc's height here, and the band is what is left.
                    #[allow(clippy::cast_precision_loss)]
                    let dy = self.adj.clamp(0, CAN_DOWN_MAX_ADJ) as f32 * h / 100_000.0;
                    (dy * arch, h - dy + dy * arch)
                }
            }
            TextWarpPreset::Triangle | TextWarpPreset::TriangleInverted => {
                let h = frame_h;
                let a = self.adj.clamp(0, 100_000) as f32 / 100_000.0;
                let t = if frame_w > 0.0 { x / frame_w } else { 0.0 };
                // `|2t - 1|`: 1 at either rect edge, 0 at the centre, and
                // extrapolated (not clamped) past the edges like every
                // other envelope here.
                let v = (2.0 * t - 1.0).abs();
                if self.preset == TextWarpPreset::Triangle {
                    (a * v * h, h)
                } else {
                    (0.0, h * (1.0 - (1.0 - a) * v))
                }
            }
            // A ring moves a point sideways as well as up and down, so it has no envelope: [`warp_glyph_path`] maps it through [`RingWarp`] and never asks. The whole rect is the
            // honest answer for a caller that does.
            TextWarpPreset::RingInside | TextWarpPreset::RingOutside => (0.0, frame_h),
        }
    }
}

/// [`TextWarpPreset::RingInside`] / [`TextWarpPreset::RingOutside`] for one frame: the ellipse both guide paths share and its perimeter by arc length (a table of
/// [`RingWarp::STEPS`] chords, far finer than a pixel at any frame a slide holds).
pub(crate) struct RingWarp {
    centre_x: f32,
    half_w: f32,
    r: f32,
    band: f32,
    /// `+1` when the path runs over the top first (`RingInside`), `-1` under the bottom first.
    turn: f32,
    /// Cumulative chord length at `phi = k * 2 pi / STEPS`, `k = 0..=STEPS`.
    arc: Vec<f32>,
}

impl RingWarp {
    const STEPS: usize = 720;
    /// The share of the perimeter the line is spread over. PowerPoint spreads a line over the WHOLE path or over 48/49 of it, each of the two paths on its own and with no
    /// rule this engine could find: in `gen_warp_decks.py`'s ring sweep (21 frames and `adj` values) a 700 x 300 frame at `adj` 60000 has the top path whole and the bottom one
    /// short (the letters lean, 2% of the perimeter by the end of the line), 700 x 301 has both whole, 701 x 300 both short, 500 x 200 the other way round; the ratio between
    /// the two paths is always one of 0.9799 / 1.0000 / 1.0207. The short state is the commoner one (13 of 21 top paths, 11 of 21 bottom ones) and the one both rings of
    /// `lo_sd_tdf114848` slide 2 are in (its blur by span, both paths alike: 0.97 5.47, 0.98 5.21, 0.99 5.33, 1.00 5.70), so both paths take it: upright letters, at most 2%
    /// of the perimeter from PowerPoint's at the very end of a line whose path PowerPoint happened to take whole.
    const SPAN: f32 = 48.0 / 49.0;

    pub(crate) fn new(warp: TextWarpBand, frame_w: f32, frame_h: f32) -> Self {
        #[allow(clippy::cast_precision_loss)]
        let a = warp.adj.clamp(50_000, 99_000) as f32 / 100_000.0;
        let r = a * frame_h / 2.0;
        let half_w = frame_w / 2.0;
        let mut arc = Vec::with_capacity(Self::STEPS + 1);
        let mut total = 0.0_f32;
        let mut prev = (-half_w, 0.0_f32);
        arc.push(0.0);
        for k in 1..=Self::STEPS {
            #[allow(clippy::cast_precision_loss)]
            let phi = k as f32 * std::f32::consts::TAU / Self::STEPS as f32;
            let p = (-half_w * phi.cos(), r * phi.sin());
            total += (p.0 - prev.0).hypot(p.1 - prev.1);
            arc.push(total);
            prev = p;
        }
        Self {
            centre_x: half_w,
            half_w,
            r,
            band: frame_h - 2.0 * r,
            turn: if warp.preset == TextWarpPreset::RingOutside {
                -1.0
            } else {
                1.0
            },
            arc,
        }
    }

    /// The angle from the left vertex at `u` of the way round the perimeter by arc length (`u` wraps: a line wider than its frame goes on round).
    fn phi_at(&self, u: f32) -> f32 {
        let total = self.arc[Self::STEPS];
        if total <= 0.0 {
            return 0.0;
        }
        let s = (u - u.floor()) * total;
        let k = self
            .arc
            .partition_point(|&len| len <= s)
            .clamp(1, Self::STEPS);
        let (lo, hi) = (self.arc[k - 1], self.arc[k]);
        let within = if hi > lo { (s - lo) / (hi - lo) } else { 0.0 };
        #[allow(clippy::cast_precision_loss)]
        let step = std::f32::consts::TAU / Self::STEPS as f32;
        #[allow(clippy::cast_precision_loss)]
        let base = (k - 1) as f32;
        (base + within) * step
    }

    /// Where a point `u` of the way along the line (its extent: see [`warp_glyph_path`]'s `ink_x`) and `v` of the way down its ink lands in the frame: on the ellipse
    /// `u * SPAN` of the way round, `v` of the way from the top path to the bottom one.
    pub(crate) fn point(&self, u: f32, v: f32) -> (f32, f32) {
        let phi = self.phi_at(u * Self::SPAN);
        (
            self.centre_x - self.half_w * phi.cos(),
            self.r + v * self.band - self.turn * self.r * phi.sin(),
        )
    }
}

/// [`glyph_path_vertical_ink`] turned on its side: the outline's true left and right ink edges (curve extrema solved, not control points).
#[must_use]
pub(crate) fn glyph_path_horizontal_ink(path: &GlyphPath) -> Option<(f32, f32)> {
    let turned = GlyphPath {
        commands: path
            .commands
            .iter()
            .map(|cmd| match *cmd {
                GlyphPathCommand::MoveTo(x, y) => GlyphPathCommand::MoveTo(y, x),
                GlyphPathCommand::LineTo(x, y) => GlyphPathCommand::LineTo(y, x),
                GlyphPathCommand::QuadTo(cx, cy, x, y) => GlyphPathCommand::QuadTo(cy, cx, y, x),
                GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                    GlyphPathCommand::CurveTo(cy0, cx0, cy1, cx1, y, x)
                }
                GlyphPathCommand::Close => GlyphPathCommand::Close,
            })
            .collect(),
    };
    glyph_path_vertical_ink(&turned)
}

/// ECMA-376's pin on `textWave1` / `textWave2`'s `adj1` (`pin 0 adj1 20000`).
const WAVE_MAX_ADJ: i32 = 20_000;

/// ECMA-376's pin on `textDoubleWave1` / `textWave4`'s `adj1` (`pin 0 adj1 12500`).
const DOUBLE_WAVE_MAX_ADJ: i32 = 12_500;

/// ECMA-376's pin on `textCanUp`'s `adj` (`pin 66667 adj 100000`): the band is at least two thirds of the rect's height. Measured in PowerPoint: an authored `adj` of 30000
/// gives a band of exactly 200 px in a 300 px rect.
const CAN_UP_MIN_ADJ: i32 = 66_667;

/// ECMA-376's pin on `textCanDown`'s `adj` (`pin 0 adj 33333`).
const CAN_DOWN_MAX_ADJ: i32 = 33_333;

/// One glyph outline's own true vertical ink extent, `(top, bottom)`, in
/// whatever frame its points are already expressed in — or `None` for an
/// outline that paints nothing at all (a space, or a codepoint the face
/// carries no contours for).
///
/// **Exact, not the control polygon's bounds.** A `QuadTo`/`CurveTo`
/// control point sits *outside* the curve it steers: for a quadratic
/// whose endpoints share a `y`, the apex is only halfway to the control,
/// so reading control points as extremes overstates a round letter's
/// bowl by half its own sagitta — several device px on a glyph painted
/// 300px tall, which is exactly the size WordArt paints at. Each
/// segment's stationary points are therefore solved for directly (one
/// for a quadratic, up to two for a cubic) and evaluated on the curve.
///
/// Exists for [`warp_glyph_path`]'s own caller, which needs the **ink**
/// box of a warped line and not that line's font-metrics box. Measured
/// against PowerPoint's own export of `Test_Examples/pptx/
/// lo_oox_tdf139618_WordArtBitmapFill.pptx`: scanned column by column,
/// the two lines' ink reaches all four of their bands' own edges to
/// within 0.6px (band 0's ink top against the rect top, -0.6; its bottom
/// against the dividing curve, +0.4; band 1's ink top against that same
/// curve, -0.4; its bottom against the rect bottom, -0.1). A face's
/// `hhea` ascent sits well above its own tallest ink, so mapping the
/// metrics box instead leaves part of every band unpainted — measured on
/// this engine's own render of that fixture, band 0's ink started 27.4px
/// below its band top and band 1's 50.5px below its own, a quarter to a
/// third of each band's height.
#[must_use]
pub(crate) fn glyph_path_vertical_ink(path: &GlyphPath) -> Option<(f32, f32)> {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    // The segment start `y`. A `QuadTo`/`CurveTo` does not carry its own
    // first point — it continues from wherever the pen already is — so
    // the stationary-point solve needs this tracked rather than read off
    // the command.
    let mut from_y = 0.0_f32;
    let mut any = false;
    for cmd in &path.commands {
        match *cmd {
            GlyphPathCommand::MoveTo(_, y) | GlyphPathCommand::LineTo(_, y) => {
                lo = lo.min(y);
                hi = hi.max(y);
                from_y = y;
                any = true;
            }
            GlyphPathCommand::QuadTo(_, cy, _, y) => {
                lo = lo.min(y);
                hi = hi.max(y);
                // y(t) = (1-t)^2 p0 + 2t(1-t) c + t^2 p1, so y'(t) = 0 at
                // t = (p0 - c) / (p0 - 2c + p1). A zero denominator is a
                // segment with no stationary point (y is linear in t),
                // whose extremes are already its two endpoints.
                let denom = from_y - 2.0 * cy + y;
                if denom.abs() > 0.0 {
                    let t = (from_y - cy) / denom;
                    if t > 0.0 && t < 1.0 {
                        let u = 1.0 - t;
                        let at = u * u * from_y + 2.0 * t * u * cy + t * t * y;
                        lo = lo.min(at);
                        hi = hi.max(at);
                    }
                }
                from_y = y;
                any = true;
            }
            GlyphPathCommand::CurveTo(_, cy0, _, cy1, _, y) => {
                lo = lo.min(y);
                hi = hi.max(y);
                // y'(t)/3 = a t^2 + b t + c for a cubic's own four `y`s.
                let a = y - 3.0 * cy1 + 3.0 * cy0 - from_y;
                let b = 2.0 * (cy1 - 2.0 * cy0 + from_y);
                let c = cy0 - from_y;
                let mut roots = [f32::NAN, f32::NAN];
                if a.abs() > 0.0 {
                    let disc = b * b - 4.0 * a * c;
                    if disc >= 0.0 {
                        let s = disc.sqrt();
                        roots[0] = (-b + s) / (2.0 * a);
                        roots[1] = (-b - s) / (2.0 * a);
                    }
                } else if b.abs() > 0.0 {
                    roots[0] = -c / b;
                }
                for t in roots {
                    // A NaN root (no real stationary point) fails both
                    // comparisons, which is the intended skip.
                    if t > 0.0 && t < 1.0 {
                        let u = 1.0 - t;
                        let at = u * u * u * from_y
                            + 3.0 * t * u * u * cy0
                            + 3.0 * t * t * u * cy1
                            + t * t * t * y;
                        lo = lo.min(at);
                        hi = hi.max(at);
                    }
                }
                from_y = y;
                any = true;
            }
            GlyphPathCommand::Close => {}
        }
    }
    (any && lo <= hi).then_some((lo, hi))
}

/// One WordArt guide path in frame px: ECMA's own path sampled as a polyline, with its cumulative length. PowerPoint places a point of a warped line BY ARC LENGTH along
/// each of its band's two guide paths ([`WarpGuides`]).
pub(crate) struct GuidePath {
    points: Vec<(f32, f32)>,
    /// Cumulative chord length at each point.
    arc: Vec<f32>,
    /// The share of the path the line is spread over: 1, or 48/49 for a path PowerPoint cuts short ([`GuidePath::cut_short`]).
    span: f32,
}

impl GuidePath {
    fn new(points: Vec<(f32, f32)>, span: f32) -> Self {
        let mut arc = Vec::with_capacity(points.len());
        let mut total = 0.0_f32;
        let mut prev = points.first().copied().unwrap_or((0.0, 0.0));
        for &p in &points {
            total += (p.0 - prev.0).hypot(p.1 - prev.1);
            arc.push(total);
            prev = p;
        }
        Self { points, arc, span }
    }

    /// Whether PowerPoint spreads a line over only 48/49 of the path through `vertices` (a straight guide path's own corners, in px at 96 DPI from the frame's corner).
    ///
    /// **PowerPoint walks a guide path in 49 equal steps and loses the last one to a rounding error.** It holds the path's points in single precision, adds up the
    /// segments' lengths in double precision (`L`), takes `step = L / 49` and keeps the samples `k * step` that are not past `L`: whenever `(L / 49) * 49` rounds to MORE
    /// than `L`, the fiftieth sample is past the end, the path it walks stops at `48/49 L`, and the whole line is spread over that -- every letter a little left of where
    /// the path's own length would put it, 18 px at the end of a 900 px line. Measured on `tools/ppt-calibration` (`gen_warp_decks.py` with `warp_cases_span.json`:
    /// `textPlain` at every whole pixel width from 780 to 905 plus fractional ones, `textTriangleInverted` at 37 frames): the short widths are exactly 786, 789, 799, 802,
    /// 809, 812, 822, 825, 835, 838, 848, 851, 858, 861, 871, 874, 884, 887, 897, 900 (the residues 2, 5, 15, 18, 25, 28, 38, 41 modulo 49) and none under 784 px, which is
    /// this test to the last one of 151 widths; a triangle's two-segment path follows it too with its length summed from single-precision points, 41 frames of 41
    /// (`report_warp_span.py`). A path can only be cut short where `L / 49` falls in the upper half of `L`'s own binade: 784 to 1024 px, 392 to 512, 196 to 256.
    ///
    /// A CURVED guide path (the waves, the cans, `textDeflateInflate`'s middle curve) is flattened by PowerPoint before it is measured, and its state turns on the last bit
    /// of a length this engine cannot reproduce: such a path is taken whole, which is what five in six of them are.
    fn cut_short(vertices: &[(f32, f32)]) -> bool {
        let mut length = 0.0_f64;
        for pair in vertices.windows(2) {
            let dx = f64::from(pair[1].0) - f64::from(pair[0].0);
            let dy = f64::from(pair[1].1) - f64::from(pair[0].1);
            length += (dx * dx + dy * dy).sqrt();
        }
        (length / 49.0) * 49.0 > length
    }

    /// [`GuidePath::cut_short`] as the share of the path the line gets.
    fn span_of(vertices: Option<&[(f32, f32)]>) -> f32 {
        if vertices.is_some_and(Self::cut_short) {
            48.0 / 49.0
        } else {
            1.0
        }
    }

    /// The point `u` of the way along the path by arc length. Past either end the path goes on along its end chord, so ink a hair outside the line's own extent (a faux-bold
    /// stroke's half width) is carried on smoothly rather than folded back.
    fn at(&self, u: f32) -> (f32, f32) {
        let n = self.points.len();
        let total = self.arc.last().copied().unwrap_or(0.0);
        if n < 2 || total <= 0.0 {
            return self.points.first().copied().unwrap_or((0.0, 0.0));
        }
        let s = u * self.span * total;
        // the chord `k - 1 .. k` holding `s`; the first and the last chord also serve everything before and after the path
        let k = self.arc.partition_point(|&len| len <= s).clamp(1, n - 1);
        let (lo, hi) = (self.arc[k - 1], self.arc[k]);
        let within = if hi > lo { (s - lo) / (hi - lo) } else { 0.0 };
        let (a, b) = (self.points[k - 1], self.points[k]);
        (a.0 + (b.0 - a.0) * within, a.1 + (b.1 - a.1) * within)
    }
}

/// One warped line's guides in one frame: the TOP and the BOTTOM path its ink is hung between.
///
/// **PowerPoint's WordArt map, measured.** A point `u` of the way along the line and `v` of the way down its ink lands `v` of the way along the STRAIGHT segment from the
/// top path's point at `u` to the bottom path's point at `u`, and "at `u`" is `u` of the way along each path BY ARC LENGTH -- not at `x = u w`. So where the two paths differ
/// in shape a letter LEANS: under `textDeflateInflate` the foot of a letter a quarter of the way along sits 4 px left of its head in a 700 px frame, 8 px in the corpus's own
/// 756 x 454 px one. Read from `tools/ppt-calibration/gen_warp_decks.py` with sixteen upright bars per line (`report_warp_bars.py`): every bar's side is straight to 0.06 px,
/// and its two ends sit on ECMA-376's own guide paths at their arc-length fraction to 0.1 - 0.5 px for `textDeflateInflate` (five frames and three `adj` values), the four
/// waves, the two cans and the two triangles; `x = u w` is 1.5 to 8 px off. On some paths PowerPoint spreads the line over 48/49 of the path instead of the whole of it:
/// [`GuidePath::cut_short`] has the rule and where this engine can follow it.
pub(crate) enum WarpGuides {
    /// Every band preset: two open paths across the frame.
    Band {
        /// The path the top of the line's ink follows.
        top: GuidePath,
        /// The path its bottom follows.
        bottom: GuidePath,
    },
    /// The two ring presets: one closed ellipse, twice.
    Ring(RingWarp),
}

impl WarpGuides {
    /// How many chords a band's guide path is sampled into: a 2000 px path has 4 px chords, whose sagitta on the tightest arc a preset has is a hundredth of a pixel.
    const STEPS: usize = 512;

    pub(crate) fn new(warp: TextWarpBand, frame_w: f32, frame_h: f32) -> Self {
        if matches!(
            warp.preset,
            TextWarpPreset::RingInside | TextWarpPreset::RingOutside
        ) {
            return Self::Ring(RingWarp::new(warp, frame_w, frame_h));
        }
        let mut top = Vec::with_capacity(Self::STEPS + 1);
        let mut bottom = Vec::with_capacity(Self::STEPS + 1);
        for k in 0..=Self::STEPS {
            // Sampled at `x = w (1 - cos theta) / 2`: closer together towards the rect's two edges, where the can presets' half-ellipses stand vertical, and with the centre
            // itself a sample, which is where the triangles have their point.
            #[allow(clippy::cast_precision_loss)]
            let theta = k as f32 * std::f32::consts::PI / Self::STEPS as f32;
            let x = frame_w * 0.5 * (1.0 - theta.cos());
            let (upper, lower) = warp.envelope_at(x, frame_w, frame_h);
            top.push((x, upper));
            bottom.push((x, lower));
        }
        let (top_corners, bottom_corners) = straight_guide_corners(warp, frame_w, frame_h);
        Self::Band {
            top: GuidePath::new(top, GuidePath::span_of(top_corners.as_deref())),
            bottom: GuidePath::new(bottom, GuidePath::span_of(bottom_corners.as_deref())),
        }
    }

    /// Where a point `u` of the way along the frame and `v` of the way down its line's ink lands, in frame px.
    pub(crate) fn point(&self, u: f32, v: f32) -> (f32, f32) {
        match self {
            Self::Ring(ring) => ring.point(u, v),
            Self::Band { top, bottom } => {
                let (tx, ty) = top.at(u);
                let (bx, by) = bottom.at(u);
                (tx + (bx - tx) * v, ty + (by - ty) * v)
            }
        }
    }
}

/// The corners of a band's two guide paths where they are made of straight segments, `(top, bottom)`, in px at 96 DPI from the frame's corner and in single precision --
/// the numbers PowerPoint itself holds, which is what [`GuidePath::cut_short`] needs. `None` for a curved path.
///
/// The frame is the shape's own authored size where the band carries one ([`TextWarpBand::frame_emu`]: exact, whatever scale the slide is rendered at), else the frame
/// the line is painted into.
fn straight_guide_corners(
    warp: TextWarpBand,
    frame_w: f32,
    frame_h: f32,
) -> (GuideCorners, GuideCorners) {
    #[allow(clippy::cast_precision_loss)] // a slide's EMU, far below 2^53
    let (w, h) = if warp.frame_emu.0 > 0 && warp.frame_emu.1 > 0 {
        (
            warp.frame_emu.0 as f64 / EMU_PER_PX_96,
            warp.frame_emu.1 as f64 / EMU_PER_PX_96,
        )
    } else {
        (f64::from(frame_w), f64::from(frame_h))
    };
    #[allow(clippy::cast_possible_truncation)] // single precision is the point
    let pt = |x: f64, y: f64| (x as f32, y as f32);
    let level = |y: f64| Some(vec![pt(0.0, y), pt(w, y)]);
    let tent = |edge: f64, centre: f64| Some(vec![pt(0.0, edge), pt(w / 2.0, centre), pt(w, edge)]);
    let a = f64::from(warp.adj.clamp(0, 100_000)) / 100_000.0;
    match warp.preset {
        TextWarpPreset::Triangle => (tent(a * h, 0.0), level(h)),
        TextWarpPreset::TriangleInverted => (level(0.0), tent(a * h, h)),
        TextWarpPreset::DeflateInflate if warp.band == 0 => (level(0.0), None),
        TextWarpPreset::DeflateInflate => (None, level(h)),
        TextWarpPreset::Wave1
        | TextWarpPreset::Wave2
        | TextWarpPreset::DoubleWave1
        | TextWarpPreset::Wave4
        | TextWarpPreset::CanUp
        | TextWarpPreset::CanDown
        | TextWarpPreset::RingInside
        | TextWarpPreset::RingOutside => (None, None),
    }
}

/// A straight guide path's own corners ([`straight_guide_corners`]), or `None` for a curved one.
type GuideCorners = Option<Vec<(f32, f32)>>;

/// EMU in a pixel at 96 DPI, the resolution PowerPoint's own slide export (and its guide-path arithmetic) works at.
const EMU_PER_PX_96: f64 = 9525.0;

/// One warped line's own box, in the shape's local frame (px): what [`warp_glyph_path`] reads a point's `u` and `v` off.
///
/// `left` and `width` are where the FRAME's width stands in the line's own coordinates: the shape's widest line has its ink exactly on them, a narrower one sits inside by its
/// alignment ([`TextWarpAlign`]). `top` and `height` are the line's own ink ([`glyph_path_vertical_ink`] across every glyph of the line).
///
/// **PowerPoint fits the INK, edge to edge, both ways.** Measured on `gen_warp_decks.py` (rows of H, I, T, L, J, A in a 700 x 300 px frame, 14 to 72 pt, `wrap` none and
/// square, insets 0 to 48 px): the first letter's left ink edge is ON the frame's left edge and the last letter's right ink edge ON its right one (0.00 .. 700.00) at every
/// size, wrap mode and inset, and the ink's top and bottom are on the band's; a leading or a trailing space counts for its advance (`" IIII"` starts 183 px in, `"IIII "` ends
/// at 518). The letters keep the positions of the line laid out at its AUTHORED size -- whole pixels there, so four I's at 14 pt are 5, 5 and 6 layout pixels apart and
/// 187, 187 and 224 px in the frame -- with unhinted outlines at the rounded em. This engine used to fit the line's ADVANCE to the frame, which left the ink a side bearing
/// short at either end (17.75 .. 681.19 for four H's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WarpLineBox {
    /// The x the frame's left edge stands at.
    pub left: f32,
    /// The width the frame's width stands for: the ink width of the shape's widest line.
    pub width: f32,
    /// The line's ink top.
    pub top: f32,
    /// The line's ink height.
    pub height: f32,
    /// Where the frame's own top-left corner sits in the coordinates the outline is in. PowerPoint warps into the shape's EXACT rectangle, not the whole-pixel one a shape
    /// is otherwise drawn on: sixteen bars in a frame at 75.6 px, 755.9 px wide, have their ink on 75.62 .. 831.45, where the whole-pixel quad would put it on 76 .. 832.
    pub frame_origin: (f32, f32),
}

/// The longest piece, in device px, a segment of a warped outline is cut into before its points go through the map ([`warp_glyph_path`]).
const WARP_PIECE_PX: f32 = 4.0;

/// The most pieces one segment is cut into: a segment 1000 px long after the map keeps 4 px pieces.
const WARP_MAX_PIECES: usize = 256;

/// Map one glyph outline's own local-pen-space points through a line's WordArt guides ([`WarpGuides::point`]), **before** [`transform_glyph_path_into_quad`] takes it into
/// device space.
///
/// Every segment is first cut into pieces at most [`WARP_PIECE_PX`] long (measured AFTER the map, so a line laid out at 14 pt and stretched ninefold is cut as finely as one
/// laid out at its painted size): the map is not affine, and an outline's own points are far apart wherever a letter has a long straight edge. PowerPoint draws a warped
/// outline through the map point by point -- a single bold "I" under `textWave1` is a wave-shaped band in its export, where mapping only the bar's four corners gave a
/// parallelogram. A curve's pieces are sub-curves of it (de Casteljau), their control points mapped as points: across 4 px the guides are as good as straight.
///
/// A line box with no height or no width maps nothing: the outline is handed back as it is.
#[must_use]
pub(crate) fn warp_glyph_path(
    path: &GlyphPath,
    guides: &WarpGuides,
    line: WarpLineBox,
) -> GlyphPath {
    if !(line.height > 0.0 && line.width > 0.0) {
        return GlyphPath {
            commands: path.commands.clone(),
        };
    }
    let map = |p: (f32, f32)| -> (f32, f32) {
        let (x, y) = guides.point(
            (p.0 - line.left) / line.width,
            (p.1 - line.top) / line.height,
        );
        (x + line.frame_origin.0, y + line.frame_origin.1)
    };
    // How many pieces a segment with this control polygon needs: its mapped length over the piece length.
    let pieces = |polygon: &[(f32, f32)]| -> usize {
        let mut length = 0.0_f32;
        let mut prev = map(polygon[0]);
        for &p in &polygon[1..] {
            let q = map(p);
            length += (q.0 - prev.0).hypot(q.1 - prev.1);
            prev = q;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // a small positive count, clamped
        let n = (length / WARP_PIECE_PX).ceil() as usize;
        n.clamp(1, WARP_MAX_PIECES)
    };
    let lerp =
        |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mut commands = Vec::with_capacity(path.commands.len() * 2);
    let mut cur = (0.0_f32, 0.0_f32);
    let mut start = cur;
    let line_to = |commands: &mut Vec<GlyphPathCommand>, from: (f32, f32), to: (f32, f32)| {
        let n = pieces(&[from, to]);
        for k in 1..=n {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = map(lerp(from, to, k as f32 / n as f32));
            commands.push(GlyphPathCommand::LineTo(x, y));
        }
    };
    for cmd in &path.commands {
        match *cmd {
            GlyphPathCommand::MoveTo(x, y) => {
                cur = (x, y);
                start = cur;
                let (x, y) = map(cur);
                commands.push(GlyphPathCommand::MoveTo(x, y));
            }
            GlyphPathCommand::LineTo(x, y) => {
                line_to(&mut commands, cur, (x, y));
                cur = (x, y);
            }
            GlyphPathCommand::QuadTo(cx, cy, x, y) => {
                let (p0, p1, p2) = (cur, (cx, cy), (x, y));
                let n = pieces(&[p0, p1, p2]);
                // the sub-curve over `t0 .. t1` of a quadratic has the control point `b(t0, t1)` (its blossom) and ends at `b(t1, t1)`
                let blossom = |s: f32, t: f32| lerp(lerp(p0, p1, s), lerp(p1, p2, s), t);
                for k in 0..n {
                    #[allow(clippy::cast_precision_loss)]
                    let (t0, t1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                    let (cx, cy) = map(blossom(t0, t1));
                    let (x, y) = map(blossom(t1, t1));
                    commands.push(GlyphPathCommand::QuadTo(cx, cy, x, y));
                }
                cur = p2;
            }
            GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                let (p0, p1, p2, p3) = (cur, (cx0, cy0), (cx1, cy1), (x, y));
                let n = pieces(&[p0, p1, p2, p3]);
                // a cubic's blossom `b(r, s, t)`: the sub-curve over `t0 .. t1` is `b(t0,t0,t0) b(t0,t0,t1) b(t0,t1,t1) b(t1,t1,t1)`
                let blossom = |r: f32, s: f32, t: f32| {
                    let (a, b, c) = (lerp(p0, p1, r), lerp(p1, p2, r), lerp(p2, p3, r));
                    lerp(lerp(a, b, s), lerp(b, c, s), t)
                };
                for k in 0..n {
                    #[allow(clippy::cast_precision_loss)]
                    let (t0, t1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                    let (cx0, cy0) = map(blossom(t0, t0, t1));
                    let (cx1, cy1) = map(blossom(t0, t1, t1));
                    let (x, y) = map(blossom(t1, t1, t1));
                    commands.push(GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y));
                }
                cur = p3;
            }
            GlyphPathCommand::Close => {
                // the edge that closes a contour is an edge like any other: a bold "I" is a rectangle whose fourth side is this one
                if cur != start {
                    line_to(&mut commands, cur, start);
                }
                commands.push(GlyphPathCommand::Close);
                cur = start;
            }
        }
    }
    GlyphPath { commands }
}

/// Map one point through `transform` — a thin wrapper around
/// `Transform::map_point`'s own in-place `&mut Point` signature, adapted
/// to this module's own plain `(f32, f32)` tuple convention so callers
/// never need to import `tiny_skia::Point` themselves.
fn map_point(transform: Transform, x: f32, y: f32) -> (f32, f32) {
    let mut p = Point::from_xy(x, y);
    transform.map_point(&mut p);
    (p.x, p.y)
}

/// [`transform_glyph_path_into_quad`]/[`quad_from_local_rect`]'s shared
/// degenerate-case posture: `None` propagates outward rather than ever
/// silently falling back to painting at the wrong (untransformed)
/// position — RN-REQ-16/REL-REQ-5's "never fabricate a plausible-but-
/// wrong answer" rule applied to this new rotation-aware text path the
/// same way every other `quad`-based paint primitive in this module
/// already applies it.
///
/// Map one glyph outline, expressed in [`glyph_frame_transform`]'s own
/// local pen-space frame (exactly what [`crate::glyph::glyph_path_at`]
/// produces when a caller passes local pen coordinates — not actual
/// device coordinates — as its own `origin_x`/`origin_y`), onto `quad`'s
/// true device-space parallelogram: every `MoveTo`/`LineTo`/`QuadTo`/
/// `CurveTo` control point is individually remapped (`Close` carries no
/// coordinates, so it passes through unchanged) — the same "cubic
/// Beziers are affine-invariant, so mapping control points is exact, not
/// an approximation" reasoning [`quad_ellipse_path`]'s own doc comment
/// already states for its own affine-mapped oval. An axis-aligned `quad`
/// (no rotation anywhere in the shape's own ancestor chain) makes this
/// mapping the identity-plus-translation `quad_image_transform` itself
/// degrades to in that case, so this renders byte-identical to the old
/// direct-device-coordinate scheme whenever nothing is actually rotated.
pub(crate) fn transform_glyph_path_into_quad(
    quad: &QuadPath,
    path: &GlyphPath,
) -> Option<GlyphPath> {
    let transform = glyph_frame_transform(quad)?;
    let commands = path
        .commands
        .iter()
        .map(|cmd| match *cmd {
            GlyphPathCommand::MoveTo(x, y) => {
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::MoveTo(x, y)
            }
            GlyphPathCommand::LineTo(x, y) => {
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::LineTo(x, y)
            }
            GlyphPathCommand::QuadTo(cx, cy, x, y) => {
                let (cx, cy) = map_point(transform, cx, cy);
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::QuadTo(cx, cy, x, y)
            }
            GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y) => {
                let (cx0, cy0) = map_point(transform, cx0, cy0);
                let (cx1, cy1) = map_point(transform, cx1, cy1);
                let (x, y) = map_point(transform, x, y);
                GlyphPathCommand::CurveTo(cx0, cy0, cx1, cy1, x, y)
            }
            GlyphPathCommand::Close => GlyphPathCommand::Close,
        })
        .collect();
    Some(GlyphPath { commands })
}

/// [`transform_glyph_path_into_quad`]'s rect sibling, for text
/// decorations (underline/strikethrough, [`crate::render::
/// paint_text_decoration`]): maps a local-pen-space-frame axis-aligned
/// rect's own four corners onto `quad`'s true device-space
/// parallelogram, returning the resulting (generally no-longer-axis-
/// aligned) quadrilateral — paintable via the existing
/// [`RasterBackend::fill_quad`], so this needs no new trait method of
/// its own. `None` propagates [`glyph_frame_transform`]'s own
/// degenerate case.
pub(crate) fn quad_from_local_rect(quad: &QuadPath, rect: &RectPath) -> Option<QuadPath> {
    let transform = glyph_frame_transform(quad)?;
    Some(QuadPath {
        corners: [
            map_point(transform, rect.x, rect.y),
            map_point(transform, rect.x + rect.w, rect.y),
            map_point(transform, rect.x + rect.w, rect.y + rect.h),
            map_point(transform, rect.x, rect.y + rect.h),
        ],
    })
}

/// `local_points` (`crate::scene::PathKind`'s shared centered `[-1,1]^2`
/// local frame), mapped through [`quad_ellipse_transform`] into `quad`'s
/// own true device-space parallelogram — the *exact same* transform
/// [`quad_polygon_path`] itself uses to build the ordinary crisp fill/
/// stroke path for every straight-edge preset (`PathKind::Diamond`/
/// `Triangle`/…), deliberately reused rather than independently
/// recomputed, so `crate::render::paint_soft_edge_fill`'s own ring-0
/// vertex list lands exactly on that same crisp outline with no seam —
/// exposed here (rather than kept `quad_polygon_path`-private) because
/// that ring stack needs the actual `(f32, f32)` device coordinates to
/// compute each ring's own per-vertex miter offset, not just a paintable
/// `tiny_skia::Path`. Returns one device point per input point, in the
/// same order; an empty `local_points` maps to an empty result.
pub(crate) fn quad_polygon_device_points(
    quad: &QuadPath,
    local_points: &[(f32, f32)],
) -> Vec<(f32, f32)> {
    let transform = quad_ellipse_transform(quad);
    local_points
        .iter()
        .map(|&(x, y)| map_point(transform, x, y))
        .collect()
}

/// Build a `tiny_skia` linear-gradient shader for `gradient`, its axis
/// spanning `quad`'s device-space AABB along `gradient.angle_60000ths`
/// (App K/spec05.tex: "ang in 60000ths clockwise from 3 o'clock", "the
/// gradient line spans the shape's bounding box projection").
///
/// **The direction vector comes from [`sincos_60kdeg`]** — the exact
/// same pinned, integer, 1440-step-per-circle trig table
/// `xenon-layout::affine` already uses for shape *rotation* (`a:xfrm@rot`
/// shares the identical 60000ths-of-a-degree unit) — rather than a
/// runtime `f32::sin`/`cos` call, even though this function already sits
/// at the crate's one sanctioned float boundary (`QuadPath`'s own
/// corners are `f32`, same as every other geometry value `tiny_skia`
/// itself consumes): the *direction* is the one number in this whole
/// computation with real determinism stakes (a libm `sin`/`cos` can
/// differ in its last bit across platforms — the exact reason this
/// workspace built that table in the first place, per `affine.rs`'s own
/// module docs); the bounding-box projection arithmetic that follows is
/// ordinary `f32` geometry, the same posture [`quad_ellipse_transform`]'s
/// own corner midpoints already use.
///
/// **Scope note**: the axis spans `quad`'s AABB, not its true rotated
/// parallelogram — see [`RasterBackend::fill_quad_gradient`]'s own doc
/// comment for why. `None` when `gradient` has fewer than two stops, or
/// `tiny_skia::LinearGradient::new` itself rejects the computed axis
/// (start == end, a `quad` collapsed to a single point).
/// [`image_pattern_paint`]'s own `a:tile` map: the source image's pixel
/// space onto **one tile** anchored at `quad`'s own top-left corner
/// (plus `a:tile@tx`/`@ty` phase), rather than stretched once across the
/// whole quad. Paired with `SpreadMode::Repeat`, that is ECMA-376's
/// tiled picture fill.
///
/// **`algn`/`flip` scope, stated plainly**: the grid is always anchored
/// at the shape's own top-left and every tile paints identically —
/// `a:tile@algn`'s other eight anchors and `@flip`'s alternate-tile
/// mirroring are not implemented, the same disclosed narrowing
/// [`crate::render::paint_tiled_background`] already states for the
/// slide-background case. `Test_Examples/pptx/poi_aascu.org_workarea_
/// downloadasset.aspx_id=5864.pptx`'s own layout authors `algn="t"`
/// (top-centre) on a fine noise texture, where the anchor is not
/// visually distinguishable; a fixture where it is would be the thing
/// that justifies implementing it.
///
/// **`a:srcRect` is not applied to a tiled fill**: [`ImageCrop`]'s own
/// four insets are ignored on this path (`xenon_core` never resolves a
/// crop for a shape's direct `a:blipFill` in the first place — see
/// `crate::image::collect_images`' own note — so the combination is not
/// reachable today, and guessing at its semantics unfixtured would be
/// fabrication).
///
/// `None` — falling the caller back to its pre-existing stretch map —
/// when the image authors no tile at all, when either resolved period is
/// non-positive, or on a degenerate zero-area image or quad.
fn tiled_image_transform(quad: &QuadPath, image: &ImagePaint) -> Option<Transform> {
    let tile = image.tile_px?;
    if tile.w_subpx <= 0 || tile.h_subpx <= 0 || image.width == 0 || image.height == 0 {
        return None;
    }
    // The quad's own un-rotated device width/height, recovered from its
    // edge lengths -- rotation preserves length, so this is the shape's
    // real device size whatever its `a:xfrm@rot`. Exactly the technique
    // [`glyph_frame_transform`] already uses for the same reason.
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let (quad_w, quad_h) = (
        (trx - tlx).hypot(try_ - tly),
        (blx - tlx).hypot(bly - tly),
    );
    if quad_w <= 0.0 || quad_h <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let subpx = SUBPX_UNITS_PER_PX as f32;
    #[allow(clippy::cast_precision_loss)]
    let (tile_w, tile_h) = (tile.w_subpx as f32 / subpx, tile.h_subpx as f32 / subpx);
    // `quad_image_transform(quad, W, H)` maps source `[0, W] x [0, H]`
    // onto the whole quad. Feeding it a *larger* nominal source extent
    // therefore shrinks the mapped image: choosing
    // `W = image_w * quad_w / tile_w` makes source column `image_w` land
    // exactly `tile_w` device px along the quad's own width axis, i.e.
    // one tile. `SpreadMode::Repeat` supplies every other tile.
    #[allow(clippy::cast_precision_loss)]
    let (img_w, img_h) = (image.width as f32, image.height as f32);
    let nominal_w = img_w * quad_w / tile_w;
    let nominal_h = img_h * quad_h / tile_h;
    let base = quad_image_transform(quad, nominal_w, nominal_h)?;
    // `a:tile@tx`/`@ty` phase. `pre_translate(d)` maps source `p` to the
    // device position of `p + d`, so the image's own origin lands at
    // `TL + tx` device px along the width axis when
    // `d_x = tx * nominal_w / quad_w` -- which is just `tx` re-expressed
    // in this transform's own nominal source units.
    #[allow(clippy::cast_precision_loss)]
    let (tx, ty) = (
        tile.tx_subpx as f32 / subpx,
        tile.ty_subpx as f32 / subpx,
    );
    Some(base.pre_translate(tx * nominal_w / quad_w, ty * nominal_h / quad_h))
}

/// The `Paint` shared by [`TinySkiaBackend::fill_quad_image`] and its
/// ellipse/polygon/round-rect siblings — they differ only in which clip
/// path they fill it through, so this factors out the identical image-
/// sampling half (the affine corner map, `Pattern`/
/// [`image_filter_quality`], anti-aliasing). Borrows `image`'s own pixel
/// bytes for the returned `Paint`'s own lifetime
/// (`PixmapRef::from_bytes` is a reference, not a copy) — unlike
/// [`linear_gradient_shader`]'s owned `Shader<'static>`, which never
/// needed one. `None` on a zero-sized image or a `quad` collapsed to a
/// degenerate parallelogram ([`quad_image_transform`]'s own `None`
/// cases).
fn image_pattern_paint<'a>(quad: &QuadPath, image: &'a ImagePaint) -> Option<Paint<'a>> {
    let image_ref = PixmapRef::from_bytes(&image.premultiplied_rgba, image.width, image.height)?;
    // ECMA-376 `a:tile`: the source maps onto ONE TILE anchored at the
    // quad's own top-left, and the shader repeats it, instead of
    // stretching once across the whole quad. Doing it in the shader
    // rather than by painting a grid of quads is what makes this work
    // for every shape outline at once -- `fill_quad_image`,
    // `fill_quad_ellipse_image`, `fill_quad_polygon_image` and
    // `fill_quad_round_rect_image` all route through this one function,
    // so a tiled fill clips to a custGeom polygon or an ellipse exactly
    // as a stretched one already does, with no new per-kind paint code.
    // `SpreadMode::Repeat` also samples *across* the wrap boundary
    // correctly under the magnifying filter, which a hand-built grid of
    // independent quads cannot (each quad's edge would clamp).
    let (transform, spread) = match tiled_image_transform(quad, image) {
        Some(t) => (t, SpreadMode::Repeat),
        // `Pad` stays even now that `fill_quad_image` clips a negative
        // crop's overhang away entirely ([`image_decal_subquad`]):
        // sub-pixel filtered sampling right at the image's own edge
        // still wants nearest-edge clamping, and with the overhang never
        // painted the clamp can no longer smear an edge row/column
        // across it.
        None => (
            cropped_image_transform(quad, image.width, image.height, image.crop)?,
            SpreadMode::Pad,
        ),
    };
    let shader = Pattern::new(
        image_ref,
        spread,
        image_filter_quality(transform),
        1.0,
        transform,
    );
    let mut paint = Paint {
        shader,
        ..Paint::default()
    };
    paint.anti_alias = true;
    Some(paint)
}

/// Which `tiny_skia` sampling filter [`image_pattern_paint`] hands to
/// `Pattern::new` for a given image→device `transform`: **`Bicubic` when
/// the map magnifies, `Bilinear` when it minifies**.
///
/// **This split is measured, not assumed** (RN-REQ-18 fidelity). Rendering
/// this workspace's own CLI against real PowerPoint 16.0 COM-automation
/// exports of the same slides and diffing pixels, over every
/// `Test_Examples` fixture that both embeds a raster image and has a
/// PowerPoint export, mean absolute channel diff moved like this:
///
/// | fixture (image scale)                | Nearest | Bilinear | Bicubic |
/// |--------------------------------------|---------|----------|---------|
/// | `lo_sd_n821567` (bg, 1.12x/1.21x up) | 2.6381  | 0.9520   | **0.6457** |
/// | `lo_sd_altdescription` (1.33x up)    | 1.5066  | 0.5401   | **0.3853** |
/// | `lo_sd_mirrored-graphic` (0.44x down)| 0.2796  | **0.1310** | 0.1398 |
/// | `lo_sd_tdf134174` (0.33x down)       | 0.5245  | **0.3330** | 0.3570 |
/// | `oxpt_PB001-Input2` (0.26–0.51x down)| 11.4301 | **11.1608** | 11.1777 |
/// | `lo_sd_narration` (0.20x down)       | 0.0081  | **0.0075** | 0.0076 |
///
/// `Nearest` loses on every fixture, so it is never chosen. Between the
/// other two the split is entirely by direction: on `lo_sd_n821567` the
/// fraction of pixels differing from PowerPoint by more than 20/255 falls
/// from 0.3954% to 0.0124% (a 32x reduction) and the worst channel error
/// from 49 to 30, while on each minifying fixture Bicubic is slightly
/// worse than Bilinear.
///
/// The mechanism explains the direction. `tiny_skia`'s `Bicubic` is a
/// fixed 4-tap Mitchell kernel (`B = C = 1/3`, `highp::bicubic_near`/
/// `bicubic_far`) whose support is always ±2 *source* texels. Magnifying,
/// that wider, smoother reconstruction is much closer to PowerPoint's own
/// high-order filter than a 2-tap tent. Minifying, the kernel does *not*
/// widen to cover the source texels collapsing into one destination
/// pixel, so it undersamples exactly like the tent does but adds negative
/// lobes on top — PowerPoint evidently area-averages instead, and the
/// tent's lack of ringing lands closer to that.
///
/// **Widening the kernel on minification — the "real fix" this comment
/// used to name and defer — was then built and measured, and it loses.**
/// The deferral's stated blocker was a resampling dependency
/// `tiny_skia` does not provide (ARCH-REQ-9), and that blocker is not
/// real: a box pre-reduction needs no dependency at all, just one
/// integer-factor averaging pass over the already-premultiplied buffer
/// before the pattern is built. 183 of the 313 pictures this corpus'
/// slide parts draw are minified 2x or more and 136 of those by 8x or
/// more, so the case is the common one rather than an exotic one, and
/// an offline check against a true area filter said the pre-reduction
/// should help: a 2-tap tent sits 6.248 mean-abs from an area-filtered
/// reference on `oxpt_PB001-Input2`'s own largest logo, a box
/// pre-reduction plus the same tent 4.171.
///
/// Measured against real PowerPoint over all 3 383 ground-truth points
/// it comes back **+0.5751 blur: 45 slides worse against 9 better**,
/// and the two the offline check predicted most for are among the
/// losses (`lo_sd_tdf134174` +0.089, `oxpt_PB001-Input2` +0.002). So
/// "PowerPoint area-averages" is the wrong inference from the table
/// above, or at least not an area filter this reduction reproduces; the
/// `Bilinear` tent really is nearer whatever PowerPoint does on the
/// downscale side than a box-reduced tent is. The downscale path stays
/// exactly where it was, now on a measurement rather than on a
/// dependency constraint.
///
/// **Determinism (RN-INV-1 / LR-INV-2)** is unaffected. The predicate is
/// pure `f32` multiply/add/compare on the already-deterministic
/// `transform` — no `libm` call (`hypot`/`sqrt` are deliberately avoided
/// by comparing *squared* axis lengths against `1.0`), no table, no
/// platform-conditional path. `tiny_skia` is a software rasterizer this
/// workspace pins at `=0.12.0` with `default-features = false, features =
/// ["std"]`, i.e. its own `simd` feature **off**, so `f32x4`/`f32x8`
/// resolve to the scalar array fallback on every target rather than
/// SSE2/NEON/WASM intrinsics, and Rust never contracts `a * b + c` into a
/// differently-rounded FMA. Both `Bilinear` and `Bicubic` are `null_fn`
/// in `tiny_skia`'s `lowp` stage table, so both already ran through the
/// same `highp` `f32` pipeline before this change — the arithmetic
/// *kind* is unchanged, only the tap count.
///
/// Note `tiny_skia` itself downgrades **any** identity-or-translate-only
/// pattern transform to `Nearest` before consulting this value
/// (`shaders/pattern.rs`), so images painted at native 1:1 — notably the
/// `a:tile` background grid ([`crate::render::paint_tiled_background`]) —
/// are sampled identically whatever this returns. Confirmed empirically:
/// `poi_pptx2svg` slide 1 renders **byte-identical** under all three
/// qualities.
fn image_filter_quality(transform: Transform) -> FilterQuality {
    // Columns of the linear part: the image's own unit x/y basis vectors
    // mapped into device space. `Transform` applies
    // `x' = sx*x + kx*y + tx`, `y' = ky*x + sy*y + ty`, so image-local
    // (1,0) lands on (sx, ky) and (0,1) on (kx, sy). Their squared
    // lengths against 1.0 answer "does one source texel cover at least
    // one device pixel on this axis" without a `sqrt`, and stay correct
    // under rotation/flip (a mirrored image has a negative component but
    // the same length, so `lo_sd_mirrored-graphic` classifies by its true
    // 0.44x minification, not by its sign).
    let x_axis_len_sq = transform.sx * transform.sx + transform.ky * transform.ky;
    let y_axis_len_sq = transform.kx * transform.kx + transform.sy * transform.sy;
    if x_axis_len_sq >= 1.0 && y_axis_len_sq >= 1.0 {
        FilterQuality::Bicubic
    } else {
        FilterQuality::Bilinear
    }
}

/// [`quad_image_transform`], extended to map the **cropped** sub-rect of
/// the image's own local frame onto `quad` — `a:srcRect`'s own real
/// meaning (ECMA-376 `CT_RelativeRect`, each side an inset from that side
/// of the *source image's own bounds*), not the full `(0,0)..(width,
/// height)` rect every image previously used unconditionally.
///
/// Derivation: [`quad_image_transform`] already maps local `(0,0)` to
/// `quad`'s own top-left corner using *whatever width/height it is given*
/// as the unit basis — calling it with the crop rect's own width/height
/// (`crop_w`/`crop_h`) instead of the full image's produces exactly the
/// map this function needs, except its own local origin is still `(0,0)`
/// rather than the crop rect's own top-left corner `(crop_x0, crop_y0)`.
/// `Transform::pre_translate` composes a translation *before* the
/// existing map is applied (`result(p) = base(p + (dx, dy))`), so
/// translating by `(-crop_x0, -crop_y0)` first turns "map the crop
/// rect's own local (0,0)" into "map image-local `(crop_x0, crop_y0)`" —
/// exactly `a:srcRect`'s own corner — onto `quad`'s own top-left corner,
/// with every other point following the same shift.
///
/// `None` on a degenerate crop (non-positive width or height after
/// applying `crop`'s own insets — a crop of `>=100%` combined width/
/// height, adversarial or authored, REL-REQ-5: nothing painted, never a
/// panic or a fabricated fallback rect) or a degenerate `quad`, the same
/// "nothing to paint" posture [`quad_image_transform`] already has.
fn cropped_image_transform(
    quad: &QuadPath,
    width: u32,
    height: u32,
    crop: ImageCrop,
) -> Option<Transform> {
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (width as f32, height as f32);
    let pct = |v: i32| v as f32 / 100_000.0;
    let crop_x0 = width * pct(crop.l_pct1000);
    let crop_y0 = height * pct(crop.t_pct1000);
    let crop_x1 = width * (1.0 - pct(crop.r_pct1000));
    let crop_y1 = height * (1.0 - pct(crop.b_pct1000));
    let crop_w = crop_x1 - crop_x0;
    let crop_h = crop_y1 - crop_y0;
    let base = quad_image_transform(quad, crop_w, crop_h)?;
    Some(base.pre_translate(-crop_x0, -crop_y0))
}

/// The sub-parallelogram of `quad` that an `a:srcRect` crop window's
/// **in-bounds** portion covers — PowerPoint's *decal* semantics for an
/// out-of-bounds crop (any negative `ImageCrop` inset, ECMA-376
/// `CT_RelativeRect` allowing them explicitly): the part of the window
/// hanging past the source image's own edge is left **unpainted** (the
/// paint behind the picture shows through), never filled with a
/// `SpreadMode::Pad`-style edge-clamped smear of the nearest source row/
/// column. Diagnosed against a real PowerPoint export:
/// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx` slide1 "Picture 7"
/// (`<a:srcRect t="52941" b="-17647"/>`) leaves its 17.647% bottom
/// overhang transparent — the blue rectangle shape behind it shows
/// through — where the pre-decal Pad clamp painted an opaque smear of
/// the source's white bottom row (~9,600 diff px on that one picture).
///
/// Derivation, all in the crop window's own unit source space (`[0, 1]`
/// spans the real image bounds): the window is `x0 = l, x1 = 1 - r,
/// y0 = t, y1 = 1 - b` (each inset as a fraction; a negative inset
/// pushes that edge past the source's bounds). Its in-bounds
/// intersection with `[0, 1]^2` is `(ix0..ix1, iy0..iy1)`; expressed as
/// *fractions along the window* (`fx0 = (ix0 - x0) / (x1 - x0)`, …),
/// those are exactly bilinear coordinates over `quad`'s own
/// parallelogram (`P(u, v) = TL + u*(TR - TL) + v*(BL - TL)`, the same
/// implied-fourth-corner affine frame [`quad_image_transform`] maps the
/// window onto), so the four sub-corners drop straight out. The divides
/// are safe: `ix1 > ix0` forces `x1 > x0` (`ix0 >= x0`, `ix1 <= x1`),
/// likewise for `y`.
///
/// `None` when the intersection is empty (`ix1 <= ix0` or `iy1 <= iy0`)
/// — nothing of the window overlaps the real source, so nothing paints;
/// this subsumes the degenerate `>=100%` combined-inset case
/// [`cropped_image_transform`] already returns `None` for (REL-REQ-5:
/// nothing painted, never a panic or fabricated fallback). For every
/// all-non-negative crop the fractions come out exactly `0`/`1` (IEEE:
/// `(x1 - x0) / (x1 - x0)` is exactly `1.0` for finite nonzero widths),
/// and `quad` is returned **verbatim** — bit-identical paths, zero
/// behavior change for every previously-supported crop.
fn image_decal_subquad(quad: &QuadPath, crop: ImageCrop) -> Option<QuadPath> {
    let pct = |v: i32| v as f32 / 100_000.0;
    let x0 = pct(crop.l_pct1000);
    let x1 = 1.0 - pct(crop.r_pct1000);
    let y0 = pct(crop.t_pct1000);
    let y1 = 1.0 - pct(crop.b_pct1000);
    let ix0 = x0.max(0.0);
    let ix1 = x1.min(1.0);
    let iy0 = y0.max(0.0);
    let iy1 = y1.min(1.0);
    if ix1 <= ix0 || iy1 <= iy0 {
        return None;
    }
    let fx0 = (ix0 - x0) / (x1 - x0);
    let fx1 = (ix1 - x0) / (x1 - x0);
    let fy0 = (iy0 - y0) / (y1 - y0);
    let fy1 = (iy1 - y0) / (y1 - y0);
    if fx0 == 0.0 && fy0 == 0.0 && fx1 == 1.0 && fy1 == 1.0 {
        return Some(*quad);
    }
    let [(tlx, tly), (trx, try_), _, (blx, bly)] = quad.corners;
    let at = |u: f32, v: f32| {
        (
            tlx + u * (trx - tlx) + v * (blx - tlx),
            tly + u * (try_ - tly) + v * (bly - tly),
        )
    };
    Some(QuadPath {
        corners: [at(fx0, fy0), at(fx1, fy0), at(fx1, fy1), at(fx0, fy1)],
    })
}

/// The most device pixels an [`AlphaRamp`] strip may span; no slide is this wide at any scale the engine renders at.
const ALPHA_RAMP_MAX_TEXELS: i64 = 1 << 14;

/// A one-texel-thick strip of premultiplied pixels, one texel per device pixel along a fade's axis, painted with `Nearest` sampling and `Pad`:
/// [`alpha_fade_ramp`]'s result.
struct AlphaRamp {
    strip: Pixmap,
    transform: Transform,
}

impl AlphaRamp {
    fn shader(&self) -> Shader<'_> {
        Pattern::new(
            self.strip.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.0,
            self.transform,
        )
    }
}

/// How a linear gradient is shaded: by `tiny_skia`'s own gradient, or, for the one kind PowerPoint quantises its own way, by an [`AlphaRamp`].
enum LinearShading {
    Skia(Shader<'static>),
    Ramp(AlphaRamp),
}

impl LinearShading {
    /// The anti-aliased paint for this shading, borrowing the strip when there is one.
    fn paint(&self) -> Paint<'_> {
        let shader = match self {
            Self::Skia(shader) => shader.clone(),
            Self::Ramp(ramp) => ramp.shader(),
        };
        let mut paint = Paint {
            shader,
            ..Paint::default()
        };
        paint.anti_alias = true;
        paint
    }
}

/// [`linear_gradient_shader`], except that a fade [`alpha_fade_ramp`] takes is shaded by its strip.
fn linear_gradient_shading(quad: &QuadPath, gradient: &LinearGradient) -> Option<LinearShading> {
    if let Some(ramp) = alpha_fade_ramp(quad, gradient) {
        return Some(LinearShading::Ramp(ramp));
    }
    linear_gradient_shader(quad, gradient).map(LinearShading::Skia)
}

/// The alpha of `stops` at gradient parameter `t` (0 to 1), in 8-bit levels but not rounded: linear between neighbouring stops, flat before the first and
/// after the last, and the later stop wins at a repeated position.
fn fade_levels_at(stops: &[GradientStop], t: f64) -> f64 {
    let pos = |s: &GradientStop| f64::from(s.pos.min(100_000)) / 100_000.0;
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return 0.0;
    };
    if t <= pos(first) {
        return f64::from(first.color.a);
    }
    if t >= pos(last) {
        return f64::from(last.color.a);
    }
    for pair in stops.windows(2) {
        let (p0, p1) = (pos(&pair[0]), pos(&pair[1]));
        if t >= p0 && t < p1 {
            let (a0, a1) = (f64::from(pair[0].color.a), f64::from(pair[1].color.a));
            return a0 + (a1 - a0) * (t - p0) / (p1 - p0);
        }
    }
    f64::from(last.color.a)
}

/// How fast `stops`' alpha changes at gradient parameter `t`, in 8-bit levels per device pixel along a gradient axis `len` pixels long: the slope of the
/// segment `t` falls in (the later one at a stop), 0 outside the stops.
fn fade_slope_at(stops: &[GradientStop], t: f64, len: f64) -> f64 {
    let pos = |s: &GradientStop| f64::from(s.pos.min(100_000)) / 100_000.0;
    for pair in stops.windows(2) {
        let (p0, p1) = (pos(&pair[0]), pos(&pair[1]));
        if t >= p0 && t < p1 {
            let delta = f64::from(pair[1].color.a) - f64::from(pair[0].color.a);
            return delta.abs() / ((p1 - p0) * len);
        }
    }
    0.0
}

/// Where a fade's alpha changes faster than this many 8-bit levels per device pixel (one level every two pixels, the edge of PowerPoint's table cells, see
/// [`alpha_fade_ramp`]) it is truncated; where it changes slower it is rounded.
const FADE_STEEP_LEVELS_PER_PX: f64 = 0.5;

/// PowerPoint's quantisation of a **fade**: an axis-aligned linear gradient whose stops share one colour and differ only in alpha (white to clear over a
/// picture, a dark scrim, the idiom of every fade-out in a modern template).
///
/// `tiny_skia` evaluates a gradient at each pixel centre in `f32` and rounds the blended colour to nearest. PowerPoint's export quantises the alpha its own way,
/// and which way depends on how fast the alpha changes. **Measured on PowerPoint, not guessed** (`tools/ppt-calibration/gen_alpha_ramp_decks.py`: white
/// fades over black, so the output IS the alpha, and over blue to see the blend; ramps of 256 to 1,100 px, steep and shallow, in all four directions, a
/// five-stop copy of the corpus slide's fade and flat fills; the model is compared with every row in `fade_models.py`'s table, summed blurred error 4.97
/// for plain centre rounding, 4.05 for always truncating and 2.89 for this):
///
/// * **Steep** (more than half a level per pixel, i.e. a band per level at most two pixels wide): the alpha of device pixel `x` is `floor(255 * alpha(t))`
///   with `t = p / W` clamped to 0..=1 and `p` the sample position along the axis from the gradient's start: for **right** (`ang` 0) and **down** (90
///   degrees) `p = x + 1.5 - left` (the pixel's centre one pixel further on), for **left** (180) and **up** (270) `p = right - (x + 0.5)` (the centre
///   itself). A 256 px ramp from 0 to 100% gives 1, 2, ... 127, 127, 128, ... 255 to the right (the first pixel already 1, one level repeated at
///   `left + 126`) and 254, 253, ... 1, 0 to the left, exactly, in all four directions (match rate 1.000 on 256 pixels each). Plain rounding at the centre
///   is 0.5 of a level too low to the right and down and 0.5 too high to the left and up there.
/// * **Shallow**: PowerPoint's ramp is a 256-entry table, a staircase of `W / 256`-pixel cells (4 px at W = 1024) whose levels sit on the exact line, so
///   rounding at the pixel's centre is already unbiased there (a 1,024 px ramp from 100% to 79% or from 79% to 100%: PowerPoint minus centre rounding
///   -0.004 of a level, minus truncation with the lead +0.55 and +0.44). Truncating shallow ramps would make the engine 0.5 of a level too clear; the
///   half-level-per-pixel cut is where the cell width crosses two pixels, and the lab rows are on its right side in every case (the two-pixel cells of a
///   512 px ramp are equal either way).
///
/// On the corpus slide's five-stop fade (a white fade over blue, 1,024 px, left, two steep segments and one shallow) the engine's blurred error across the
/// ramp goes from 0.27 to 0.13 and its mean sits at PowerPoint's instead of 0.6 of a level above it. The blend that follows is plain round-to-nearest, as the
/// lab's flat fills (alpha n/255 over black and over blue, 16 of each) and the first pixels of a blue-page ramp show; the alpha attribute itself rounds to
/// nearest too (50% is 128, 10% is 26: 16 flat fills).
///
/// **What is not modelled.** The cells' exact boundaries and the side a tie falls on (the lab's boundaries sit half a cell late, and for W = 768 a whole
/// pixel differently from W = 1,024): zero-mean structure the blur removes. A fade-out (alpha falling along the axis) on a steep ramp is truncated like the
/// rest and matches no better than rounding (blurred 0.62 either way in the lab: PowerPoint's value there is higher than `floor(255 * alpha)` by a third of
/// a level). Gradients whose stops change colour, at other angles, or on a rotated shape stay on `tiny_skia`'s shader: the colour channels of an opaque
/// gradient follow centre sampling and rounding in the lab (the engine's own behaviour), and a fade whose colour changes along with its alpha does not
/// follow the straight-alpha model (a red-to-clear-blue lab ramp is 3 to 6 levels off it).
fn alpha_fade_ramp(quad: &QuadPath, gradient: &LinearGradient) -> Option<AlphaRamp> {
    let stops = &gradient.stops;
    let first = stops.first()?;
    if stops.len() < 2
        || stops.iter().any(|s| {
            (s.color.r, s.color.g, s.color.b) != (first.color.r, first.color.g, first.color.b)
        })
        || stops.iter().all(|s| s.color.a == first.color.a)
    {
        return None;
    }
    let angle = gradient.angle_60000ths.rem_euclid(21_600_000);
    if angle % 5_400_000 != 0 {
        return None;
    }
    let [(tlx, tly), (trx, try_), (brx, bry), (blx, bly)] = quad.corners;
    if tly != try_ || bly != bry || tlx != blx || trx != brx {
        return None;
    }
    let horizontal = angle == 0 || angle == 10_800_000;
    let forward = angle < 10_800_000;
    let (lo, hi) = if horizontal {
        (tlx.min(trx), tlx.max(trx))
    } else {
        (tly.min(bly), tly.max(bly))
    };
    let len = f64::from(hi - lo);
    if len <= 0.0 || !len.is_finite() {
        return None;
    }
    let first_px = f64::from(lo).floor() as i64 - 1;
    let count = f64::from(hi).ceil() as i64 + 1 - first_px;
    if !(1..=ALPHA_RAMP_MAX_TEXELS).contains(&count) {
        return None;
    }
    let texels = u32::try_from(count).ok()?;
    let mut strip = if horizontal {
        Pixmap::new(texels, 1)?
    } else {
        Pixmap::new(1, texels)?
    };
    for (i, texel) in strip.pixels_mut().iter_mut().enumerate() {
        let px = (first_px + i as i64) as f64;
        // the pixel's centre, in pixels along the axis from the gradient's start
        let centre = if forward {
            px + 0.5 - f64::from(lo)
        } else {
            f64::from(hi) - (px + 0.5)
        };
        let t_centre = (centre / len).clamp(0.0, 1.0);
        let levels = if fade_slope_at(stops, t_centre, len) > FADE_STEEP_LEVELS_PER_PX {
            // steep: truncated, sampled one pixel on when the axis points right or down
            let lead = if forward { 1.0 } else { 0.0 };
            let t = ((centre + lead) / len).clamp(0.0, 1.0);
            (fade_levels_at(stops, t) + 1e-9).floor()
        } else {
            // shallow: the table's cells sit on the exact line, so round at the centre
            (fade_levels_at(stops, t_centre) + 0.5).floor()
        };
        let a8 = levels.clamp(0.0, 255.0) as u8;
        let premul = |c: u8| ((u32::from(c) * u32::from(a8) + 127) / 255) as u8;
        *texel = PremultipliedColorU8::from_rgba(
            premul(first.color.r),
            premul(first.color.g),
            premul(first.color.b),
            a8,
        )?;
    }
    let transform = if horizontal {
        Transform::from_translate(first_px as f32, 0.0)
    } else {
        Transform::from_translate(0.0, first_px as f32)
    };
    Some(AlphaRamp { strip, transform })
}

fn linear_gradient_shader(quad: &QuadPath, gradient: &LinearGradient) -> Option<Shader<'static>> {
    if gradient.stops.len() < 2 {
        return None;
    }
    let sk_stops: Vec<tiny_skia::GradientStop> = gradient
        .stops
        .iter()
        .map(|s| {
            let t = (s.pos.min(100_000) as f32 / 100_000.0).clamp(0.0, 1.0);
            tiny_skia::GradientStop::new(
                t,
                Color::from_rgba8(s.color.r, s.color.g, s.color.b, s.color.a),
            )
        })
        .collect();

    let (min_x, min_y, max_x, max_y) = quad.corners.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(min_x, min_y, max_x, max_y), &(x, y)| {
            (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
        },
    );
    let cx = (min_x + max_x) / 2.0;
    let cy = (min_y + max_y) / 2.0;
    let (sin_fx, cos_fx) = sincos_60kdeg(i32::try_from(gradient.angle_60000ths).unwrap_or(0));
    let dx = cos_fx as f32 / FX_ONE as f32;
    let dy = sin_fx as f32 / FX_ONE as f32;
    // `a:lin@scaled`: the square's gradient stretched to the box. Its bands run along `(-w sin a, h cos a)`, so the axis, which is square to them, points
    // `(h cos a, w sin a)`. Measured on PowerPoint's own export of one straight ramp at eleven angles in three box shapes
    // (`tools/ppt-calibration/report_gradient_angle.py`): 45 degrees comes out at 53.13 in a 280 x 210 px box, 71.57 in 420 x 140 and 33.69 in 200 x 300, all
    // 33 boxes to 0.03 of a degree, and the ramp runs corner to corner along that axis exactly as an unscaled one does along its own.
    let (dx, dy) = if gradient.scaled {
        let (sx, sy) = ((max_y - min_y) * dx, (max_x - min_x) * dy);
        let length = sx.hypot(sy);
        if length > 0.0 {
            (sx / length, sy / length)
        } else {
            (dx, dy)
        }
    } else {
        (dx, dy)
    };

    let corners = [
        (min_x, min_y),
        (max_x, min_y),
        (max_x, max_y),
        (min_x, max_y),
    ];
    let (mut t_min, mut t_max) = (f32::MAX, f32::MIN);
    for &(x, y) in &corners {
        let t = (x - cx) * dx + (y - cy) * dy;
        t_min = t_min.min(t);
        t_max = t_max.max(t);
    }
    let start = Point::from_xy(cx + dx * t_min, cy + dy * t_min);
    let end = Point::from_xy(cx + dx * t_max, cy + dy * t_max);
    tiny_skia::LinearGradient::new(start, end, sk_stops, SpreadMode::Pad, Transform::identity())
}

/// [`linear_gradient_shader`]'s `a:path path="circle"` sibling. `None`
/// when `gradient` has fewer than two stops, or its `path_kind` isn't
/// [`GradientPathKind::Circle`] (`Rect`/`Shape` have their own
/// rectangular-ramp geometry — [`rect_path_gradient_tile`]).
///
/// **Geometry, measured against PowerPoint's own exports**:
/// `a:fillToRect`'s own `l`/`t`/`r`/`b` edge insets (percent of `quad`'s
/// own device-space **axis-aligned bounding box** -- the same
/// AABB-not-true-rotated-quad scope [`linear_gradient_shader`] already
/// uses for `a:lin`, not a new narrowing this function introduces)
/// locate a focus point: the midpoint of the inset sub-rectangle's own
/// left/right and top/bottom edges. The gradient's first stop (`pos=0`)
/// sits at that focus, and the rings are **circles in device pixels**
/// (never an ellipse normalised to the box) whose last one
/// (`pos=100_000`) passes through the box's **farthest corner**: the
/// radius is the Euclidean focus-to-farthest-corner distance, not the
/// per-axis center-to-edge distance. `SpreadMode::Pad` repeats the last
/// stop's own color past that circle, matching PowerPoint's own "solid
/// past the outermost ring" look wherever the circle leaves the box.
///
/// Both facts are measurements, not guesses, taken from the PowerPoint
/// COM exports under `PPTX_PNG's`:
///
/// * `poi_minimal-gradient-fill-issue.pptx` slide1's "radial 2 steps
///   @ .5" square (144x144 px, focus on one corner via `a:fillToRect
///   l="100000" t="100000"` plus `a:tileRect r="-100000" b="-100000"`)
///   authors *both* stops at `pos=50000`, so its hard step traces one
///   exact iso-radius -- and that step is a **circular** arc of radius
///   101.91 px (measured: median over 102 scanlines, spread 0.68 px)
///   against 101.82 px predicted by half the focus-to-farthest-corner
///   distance (`144 * sqrt(2) / 2`). Half the center-to-edge distance
///   would be 72 px.
/// * `lo_sd_tdf114848.pptx` slide4's shape is 435.0 x 38.8 px -- nearly
///   11:1 -- with the focus on its top-right corner. Along its top edge
///   the three-stop ramp's `pos=50000` kink sits 218.3 px from the focus
///   (measured by extrapolating the two straight blue-channel segments)
///   against `436.73 / 2 = 218.37` predicted. A box-normalised ellipse
///   would spend a whole unit of gradient parameter across the 38.8 px
///   height; the export instead shows *no* vertical variation at all far
///   from the focus (identical pixels at y=323 and y=360 for every x
///   below ~700) and real variation only near it, which is the circle's
///   signature and not the ellipse's.
/// * `poi_themes.pptx` slide3 (a 960x720 slide whose layout's
///   `p:bgRef idx="1003"` resolves to a two-stop centered
///   `path="circle"` theme background) is isotropic to within 0.003 of
///   gradient parameter across all angles at fixed radius, and reaches
///   its last stop's exact color at radius 600 px -- the slide's own
///   center-to-corner distance (`sqrt(480^2 + 360^2)`), not its
///   center-to-edge 480 or 360.
///
/// **The focal case** ([`focal_circle`]) is the one fact the rings above do
/// not cover: a focus that is *not* the centre of the last ring. That is what
/// `fillToRect` authors whenever no `a:tileRect` has been grown to re-centre
/// the tile on it, and PowerPoint's export of it is not rings around the
/// focus rectangle's middle but **circles that all touch at the focus**:
/// each pixel's parameter is the fraction of the way from the focus to the
/// tile's circumscribed circle *along the ray through the pixel*.
///
/// * `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slides 2 and 3: the
///   layout's `p:bgRef idx="1002"` is `<a:fillToRect l="65000" b="98000"/>`
///   on a 960x720 slide with no `a:tileRect`. With every parameter left free
///   a fit to the export's 447,000 clean pixels lands on focus
///   `(959.94, 0.07)`, circle centre `(479.93, 360.01)`, radius `599.99`, at
///   0.29 of a code value rms -- the slide's top-right corner, the circle
///   through its four corners (radius `sqrt(480^2 + 360^2) = 600`), and
///   nothing else. The concentric model it replaces is 17.1 levels rms.
///   The focus is the rectangle's **right edge and top edge** `(960, 0)`, not
///   its middle `(792, 7.2)`; the free fit lands within a tenth of a pixel
///   of that corner.
///
/// Every other `path="circle"` gradient in the corpus either centres its
/// focus (an exact point at the middle of the tile) or authors a corner point
/// *plus* a grown `a:tileRect` that makes that corner the tile's centre, so
/// the focus is concentric and the rings above, unchanged, apply.
///
/// Implementation technique: a unit circle (center `(0, 0)`, radius `1`)
/// defined in the shader's own local space, scaled to the target radius
/// via `tiny_skia::RadialGradient::new`'s
/// own `transform` parameter — the identical "define a unit shape, place
/// it with an explicit affine transform" technique `quad_ellipse_transform`
/// already uses elsewhere in this crate for true-rotated-ellipse geometry,
/// applied here to the gradient *shader* itself (a plain scale + translate
/// only, since this v1 slice's own AABB-anchored, non-rotation-aware scope
/// never needs a shear/rotation term). The focal case is a two-point
/// conical gradient (radius `0` at the focus, the tile's circle at the far
/// end), placed directly in device pixels.
fn radial_gradient_shader(quad: &QuadPath, gradient: &PathGradient) -> Option<Shader<'static>> {
    if gradient.stops.len() < 2 {
        return None;
    }
    if gradient.path_kind != GradientPathKind::Circle {
        return None;
    }
    let sk_stops: Vec<tiny_skia::GradientStop> = gradient
        .stops
        .iter()
        .map(|s| {
            let t = (s.pos.min(100_000) as f32 / 100_000.0).clamp(0.0, 1.0);
            tiny_skia::GradientStop::new(
                t,
                Color::from_rgba8(s.color.r, s.color.g, s.color.b, s.color.a),
            )
        })
        .collect();

    let (min_x, min_y, max_x, max_y) = quad.corners.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(min_x, min_y, max_x, max_y), &(x, y)| {
            (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
        },
    );
    if let Some(focal) = focal_circle((min_x, min_y, max_x, max_y), gradient) {
        return tiny_skia::RadialGradient::new(
            Point::from_xy(focal.focus.0, focal.focus.1),
            0.0,
            Point::from_xy(focal.centre.0, focal.centre.1),
            focal.radius,
            sk_stops,
            SpreadMode::Pad,
            Transform::identity(),
        );
    }
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);

    // Generous clamp, not a strict `0..=100_000` validation: a handful of
    // real-world files author slightly-out-of-range or negative insets,
    // and clamping keeps the center inside a sane multiple of the box
    // rather than producing an off-screen or degenerate shader for those.
    let frac = |v: i64| (v as f32 / 100_000.0).clamp(-4.0, 4.0);
    let left = frac(gradient.fill_to_rect.l);
    let top = frac(gradient.fill_to_rect.t);
    let right = 1.0 - frac(gradient.fill_to_rect.r);
    let bottom = 1.0 - frac(gradient.fill_to_rect.b);
    let center_x = min_x + ((left + right) / 2.0) * w;
    let center_y = min_y + ((top + bottom) / 2.0) * h;

    let radius = [
        (min_x, min_y),
        (max_x, min_y),
        (max_x, max_y),
        (min_x, max_y),
    ]
    .iter()
    .map(|&(x, y)| ((x - center_x) * (x - center_x) + (y - center_y) * (y - center_y)).sqrt())
    .fold(0.5f32, f32::max);

    let transform = Transform::from_row(radius, 0.0, 0.0, radius, center_x, center_y);
    tiny_skia::RadialGradient::new(
        Point::from_xy(0.0, 0.0),
        0.0,
        Point::from_xy(0.0, 0.0),
        1.0,
        sk_stops,
        SpreadMode::Pad,
        transform,
    )
}

/// An `a:path path="circle"` gradient laid out in device pixels as a **focal**
/// two-point conical gradient: stop `pos=0` at `focus`, the last stop along
/// the circle `(centre, radius)`, each pixel's parameter being its fraction of
/// the way from the focus to that circle along the ray through it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FocalCircle {
    /// Where `pos=0` sits.
    focus: (f32, f32),
    /// Centre of the circle `pos=100_000` runs along.
    centre: (f32, f32),
    /// Radius of that circle.
    radius: f32,
}

/// How far *beyond* its circle a focus may sit, as a fraction of the radius,
/// and still be read as lying on it. The corner of a tile is on the circle
/// through the tile's corners exactly, and only rounding puts it outside.
const FOCAL_RIM_SLACK: f32 = 0.005;

/// [`FocalCircle`] for `gradient` over a shape whose axis-aligned device
/// bounding box is `bbox` (`min_x, min_y, max_x, max_y`), or `None` when the
/// gradient is not the focal case [`radial_gradient_shader`]'s own doc comment
/// measures and the concentric arm applies instead:
///
/// * the focus is within half a device pixel of the tile's centre -- an
///   exact centre point, or a corner point with a grown `a:tileRect` that
///   re-centres the tile on it;
/// * the focus lies outside the circle (the stock Office 2007 backgrounds
///   park it above the slide), where no measurement says what PowerPoint
///   draws;
/// * `a:fillToRect` is inverted (a left edge right of its right edge, or a
///   top below its bottom), so it names no right/top edge to take.
///
/// The tile is the bounding box moved outward by `a:tileRect`'s insets; the
/// circle is the one through its corners. The focus is `a:fillToRect`'s right
/// edge and top edge, measured from the bounding box: the one non-degenerate
/// rectangle with a measurement (GeomLec1) lands there, and for every
/// rectangle that is a point -- all the others -- the edges coincide.
fn focal_circle(bbox: (f32, f32, f32, f32), gradient: &PathGradient) -> Option<FocalCircle> {
    let (min_x, min_y, max_x, max_y) = bbox;
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);
    // The same generous clamp `radial_gradient_shader` applies to its insets.
    let frac = |v: i64| (v as f32 / 100_000.0).clamp(-4.0, 4.0);
    let rect = gradient.fill_to_rect;
    let (left, top) = (frac(rect.l), frac(rect.t));
    let (right, bottom) = (1.0 - frac(rect.r), 1.0 - frac(rect.b));
    if left > right + 1e-4 || top > bottom + 1e-4 {
        return None;
    }
    let tile = gradient.tile_rect;
    let (tile_l, tile_r) = (min_x + frac(tile.l) * w, max_x - frac(tile.r) * w);
    let (tile_t, tile_b) = (min_y + frac(tile.t) * h, max_y - frac(tile.b) * h);
    if tile_r <= tile_l || tile_b <= tile_t {
        return None;
    }
    let centre = ((tile_l + tile_r) / 2.0, (tile_t + tile_b) / 2.0);
    let radius = 0.5 * (tile_r - tile_l).hypot(tile_b - tile_t);
    let focus = (min_x + right * w, min_y + top * h);
    let (dx, dy) = (focus.0 - centre.0, focus.1 - centre.1);
    let dist = dx.hypot(dy);
    if dist <= 0.5 || dist > radius * (1.0 + FOCAL_RIM_SLACK) + 0.5 {
        return None;
    }
    // A focus on (or a hair past) the circle goes a quarter-pixel inside it:
    // the shift moves no pixel's parameter by more than a thousandth, and the
    // conical shader then never meets its focal-on-circle special case.
    let rim = radius - 0.25f32.min(radius * 0.25);
    let focus = if dist > rim {
        let k = rim / dist;
        (centre.0 + dx * k, centre.1 + dy * k)
    } else {
        focus
    };
    Some(FocalCircle {
        focus,
        centre,
        radius,
    })
}

/// One sample of an already-densified gradient stop ladder at gradient
/// parameter `t` (`0..=1`), interpolated the same plain-8-bit-sRGB way
/// `tiny_skia`'s own gradient shaders interpolate between two adjacent
/// stops — so a gradient painted through [`rect_path_gradient_tile`]'s
/// own per-pixel evaluation and one painted through a `tiny_skia`
/// gradient shader agree to within a rounding step on the same stop
/// ladder. `t` outside `0..=1` clamps to the end stop's own color
/// (`SpreadMode::Pad`'s behaviour, stated here rather than relied on
/// implicitly).
///
/// # Panics
/// If `stops` is empty — every call site is guarded by the same
/// `stops.len() < 2` check [`radial_gradient_shader`] already applies.
fn path_gradient_color_at(stops: &[GradientStop], t: f32) -> Rgba8 {
    let p = t.clamp(0.0, 1.0) * 100_000.0;
    #[allow(clippy::cast_precision_loss)]
    let hi = stops.partition_point(|s| (s.pos as f32) <= p);
    if hi == 0 {
        return stops[0].color;
    }
    if hi >= stops.len() {
        return stops[stops.len() - 1].color;
    }
    let (lo_stop, hi_stop) = (&stops[hi - 1], &stops[hi]);
    #[allow(clippy::cast_precision_loss)]
    let (lo_pos, hi_pos) = (lo_stop.pos as f32, hi_stop.pos as f32);
    let span = hi_pos - lo_pos;
    let f = if span > 0.0 {
        ((p - lo_pos) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mix = |a: u8, b: u8| -> u8 {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * f + 0.5).clamp(0.0, 255.0) as u8
    };
    Rgba8 {
        r: mix(lo_stop.color.r, hi_stop.color.r),
        g: mix(lo_stop.color.g, hi_stop.color.g),
        b: mix(lo_stop.color.b, hi_stop.color.b),
        a: mix(lo_stop.color.a, hi_stop.color.a),
    }
}

/// [`radial_gradient_shader`]'s `a:path path="rect"` / `a:path
/// path="shape"` sibling: the device-space tile such a gradient is
/// painted through, paired with the device `(x, y)` its own top-left
/// texel occupies. `None` when `gradient` has fewer than two stops, when
/// its `path_kind` is [`GradientPathKind::Circle`]
/// ([`radial_gradient_shader`]'s own arm), or when the quad's own AABB
/// does not meet the canvas at all.
///
/// A tile rather than a `tiny_skia` gradient shader because `tiny_skia`
/// has no rectangular-ramp gradient and this ramp is not expressible as
/// a linear or radial one: it is evaluated per device pixel here and
/// handed back as a `Pattern` source, which keeps the *clipping* to the
/// shape's own outline exactly where it already was (the caller still
/// fills its own `tiny_skia::Path`), costs one canvas-sized temporary,
/// and — because the tile is cut on integer device pixels and sampled
/// `Nearest` through a pure integer translate — reproduces the evaluated
/// value texel-for-texel instead of resampling it.
///
/// **Geometry, measured against PowerPoint's own export.** The iso-color
/// contour at gradient parameter `t` is the **axis-aligned rectangle
/// whose four edges each interpolate independently** from the focus
/// rectangle's own edge (`t = 0`) to the bounding box's edge on that same
/// side (`t = 1`); `a:fillToRect`'s four `ST_Percentage` insets (of the
/// box's own width/height, the same AABB-not-true-rotated-quad scope
/// [`radial_gradient_shader`] and `linear_gradient_shader` already use)
/// locate that focus rectangle. Equivalently `t` at a point is the
/// largest of the four per-side ratios, `0` inside the focus rectangle
/// and `1` on the box's own edge. For a rectangular outline — which is
/// every case this engine resolves one for, the slide background's own
/// full-canvas quad — `path="shape"`'s "follow the shape's outline" and
/// `path="rect"`'s "concentric rectangles" are the same contour, so both
/// kinds share this one arm.
///
/// The measurement is `lo_sd_tdf114848.pptx` slide5 (960x720 export, a
/// three-stop `path="shape"` background with `shadeToTitle="1"`, whose
/// focus rectangle is therefore the title placeholder's own box, device
/// `x 48..912`, `y 28.83..148.83`):
///
/// * Along the export's row `y = 360` the color is **constant from
///   `x = 31` through `x = 929`** and ramps only outside that span. A
///   point focus would ramp across that whole row; the plateau is the
///   signature of a *rectangular* contour, and its two ends are exactly
///   where the left/right ratios overtake the vertical one — predicted
///   `30.3` and `929.7` for that row's own `t = 0.370`.
/// * The plateau narrows with `t` exactly as the model requires: at
///   `y = 700` (`t = 0.965`) it runs `x = 2` through `x = 958`, against
///   `1.7` and `958.3` predicted.
/// * Reading `t` back from the color at every clean background pixel and
///   comparing against this model: the whole background agrees to within
///   **0.31 of one 8-bit level on average**, including the band above
///   the focus rectangle (`y < 28.83`), which fixes the top edge at the
///   title box's own top rather than at a reflected copy of the bottom
///   ramp.
fn rect_path_gradient_tile(
    quad: &QuadPath,
    gradient: &PathGradient,
    canvas_w: u32,
    canvas_h: u32,
) -> Option<(Pixmap, f32, f32)> {
    if gradient.stops.len() < 2 {
        return None;
    }
    if gradient.path_kind == GradientPathKind::Circle {
        return None;
    }
    let (min_x, min_y, max_x, max_y) = quad.corners.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(min_x, min_y, max_x, max_y), &(x, y)| {
            (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
        },
    );
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);

    // The tile only has to cover the part of the box that can actually be
    // painted, so it is the AABB clipped to the canvas: that bounds the
    // temporary by the output's own size however far off-slide the quad
    // reaches, and `SpreadMode::Pad` covers the (never visible) rest.
    #[allow(clippy::cast_precision_loss)]
    let (canvas_w_f32, canvas_h_f32) = (canvas_w as f32, canvas_h as f32);
    let x0 = min_x.floor().max(0.0);
    let y0 = min_y.floor().max(0.0);
    let x1 = max_x.ceil().min(canvas_w_f32);
    let y1 = max_y.ceil().min(canvas_h_f32);
    if !(x1 > x0) || !(y1 > y0) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (tile_w, tile_h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut tile = Pixmap::new(tile_w.max(1), tile_h.max(1))?;

    // Same generous clamp (not a strict `0..=100_000` validation) and the
    // same reason as `radial_gradient_shader`'s own: real files author
    // slightly-out-of-range insets, and clamping keeps the focus
    // rectangle inside a sane multiple of the box.
    #[allow(clippy::cast_precision_loss)]
    let frac = |v: i64| (v as f32 / 100_000.0).clamp(-4.0, 4.0);
    let mut focus_l = min_x + frac(gradient.fill_to_rect.l) * w;
    let mut focus_r = max_x - frac(gradient.fill_to_rect.r) * w;
    let mut focus_t = min_y + frac(gradient.fill_to_rect.t) * h;
    let mut focus_b = max_y - frac(gradient.fill_to_rect.b) * h;
    // Insets summing past 100% invert the focus rectangle; collapse it to
    // its own midline rather than producing a negative-width ramp.
    if focus_l > focus_r {
        let mid = 0.5 * (focus_l + focus_r);
        focus_l = mid;
        focus_r = mid;
    }
    if focus_t > focus_b {
        let mid = 0.5 * (focus_t + focus_b);
        focus_t = mid;
        focus_b = mid;
    }
    // A zero-width side (the focus edge already sitting on the box's own
    // edge) imposes no ramp in that direction at all -- that side's
    // contour edge never moves -- so it contributes 0 rather than an
    // infinity.
    let ratio = |v: f32, edge: f32, span: f32| -> f32 {
        if span > 0.0 {
            (v - edge) / span
        } else {
            0.0
        }
    };
    let (span_l, span_r) = (focus_l - min_x, max_x - focus_r);
    let (span_t, span_b) = (focus_t - min_y, max_y - focus_b);

    #[allow(clippy::cast_precision_loss)]
    let t_x: Vec<f32> = (0..tile_w)
        .map(|i| {
            let x = x0 + i as f32 + 0.5;
            ratio(focus_l - x, 0.0, span_l)
                .max(ratio(x - focus_r, 0.0, span_r))
                .clamp(0.0, 1.0)
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let t_y: Vec<f32> = (0..tile_h)
        .map(|j| {
            let y = y0 + j as f32 + 0.5;
            ratio(focus_t - y, 0.0, span_t)
                .max(ratio(y - focus_b, 0.0, span_b))
                .clamp(0.0, 1.0)
        })
        .collect();

    let pixels = tile.pixels_mut();
    for (j, ty) in t_y.iter().enumerate() {
        let row = j * tile_w as usize;
        for (i, tx) in t_x.iter().enumerate() {
            let c = path_gradient_color_at(&gradient.stops, ty.max(*tx));
            pixels[row + i] = ColorU8::from_rgba(c.r, c.g, c.b, c.a).premultiply();
        }
    }
    Some((tile, x0, y0))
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
        let sk_paint = sk_paint(paint);
        if self.fill_quad_sampled(quad, &sk_paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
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

    fn fill_glyph_path(
        &mut self,
        path: &GlyphPath,
        paint: Rgba8,
        bold_stroke_width_px: Option<f32>,
    ) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        let Some(sk_path) = glyph_sk_path(path) else {
            return;
        };
        pixmap.fill_path(
            &sk_path,
            &sk_paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // Faux bold: stroke the identical outline on top, in the same
        // color, at a caller-resolved width -- the fill above already
        // painted this glyph at its normal weight, so the stroke's own
        // inner half (which self-overlaps the fill) is invisible and
        // only its outer half actually thickens the glyph, the same
        // "embolden by growing the outline outward" technique real font
        // stacks use when no true bold face is available (this type's
        // own doc comment). `width_px <= 0.0` is treated the same as
        // `None` -- a defensive no-op, not a `tiny_skia::Stroke` panic on
        // a degenerate width.
        if let Some(width_px) = bold_stroke_width_px {
            if width_px > 0.0 {
                let stroke = Stroke {
                    width: width_px,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
            }
        }
    }

    fn fill_glyph_path_image(
        &mut self,
        path: &GlyphPath,
        quad: &QuadPath,
        image: &ImagePaint,
        bold_stroke_width_px: Option<f32>,
    ) {
        // The pattern shader is built from the SHAPE's quad, not from the
        // glyph's own bounds -- see this method's own trait doc comment
        // for why the tile grid has to be anchored one level up.
        let Some(sk_paint) = image_pattern_paint(quad, image) else {
            return;
        };
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(sk_path) = glyph_sk_path(path) else {
            return;
        };
        pixmap.fill_path(
            &sk_path,
            &sk_paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // Identical faux-bold outward stroke to `fill_glyph_path`, in the
        // same paint -- see that method for the technique and for why a
        // non-positive width is a no-op rather than an error.
        if let Some(width_px) = bold_stroke_width_px {
            if width_px > 0.0 {
                let stroke = Stroke {
                    width: width_px,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
            }
        }
    }

    fn stroke_quad(&mut self, quad: &QuadPath, paint: Rgba8, width_px: f32, style: StrokeStyle) {
        // A shape turned off the grid keeps the pen's exact width (the caller hands it over unrounded) and its outline is the polygon the sampler counts.
        if let Some(shift) = self.shape_shift.filter(|&s| s != (0.0, 0.0)) {
            if !style.subpixel_position {
                let sk_paint = sk_paint(paint);
                let stroke = sk_stroke(width_px, style);
                if let Some(sk_path) = quad_stroke_path(&unshifted_quad(quad, shift)) {
                    if self.stroke_sampled(&sk_path, &stroke, &sk_paint) {
                        return;
                    }
                }
            }
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        // Same whole-pixel width the snap below assumes, and skipped
        // for a caller that opted out of snapping altogether.
        // A table grid line (the only `subpixel_position` caller) keeps its fractional centre-line but takes PowerPoint's edge grid and minimum width.
        let table_line = if style.subpixel_position {
            table_line_snap(quad, width_px)
        } else {
            None
        };
        let width_px = table_line.map_or(width_px, |(_, w)| w);
        let stroke = if style.subpixel_position {
            sk_stroke(width_px, style)
        } else {
            sk_stroke(crisp_stroke_rows(width_px).unwrap_or(width_px), style)
        };
        // Hairline pixel-grid snap ([`snap_hairline_quad`]'s own doc
        // comment for the full account) — a no-op for a rotated/diagonal
        // quad or any non-hairline width, so this never changes a
        // diagonal connector's or a thick border's existing AA'd render.
        //
        // `style.subpixel_position` opts a caller out of the snap
        // entirely, painting `quad` exactly where it was handed over
        // (that field's own doc comment carries the real-PowerPoint pixel
        // evidence for both behaviours). The caller that sets it also
        // hands this method a *fractional* quad
        // (`crate::render`'s `stroke_quad_path`, from
        // `SceneNode::Path::quad_subpx`) — the two halves are useless
        // apart: snapping would discard the fractional position, and a
        // fractional position handed to the snap would land half a pixel
        // off where either PowerPoint behaviour puts it.
        let snapped = if style.subpixel_position {
            table_line.map_or(*quad, |(q, _)| q)
        } else {
            snap_hairline_quad(quad, width_px)
        };
        if let Some(sk_path) = quad_stroke_path(&snapped) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_ellipse(&mut self, quad: &QuadPath, paint: Rgba8) {
        let sk_paint = sk_paint(paint);
        if self.fill_ellipse_sampled(quad, &sk_paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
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
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(shift) = self.shape_shift {
            if let Some(sk_path) = quad_ellipse_quarter_path(&unshifted_quad(quad, shift)) {
                if self.stroke_sampled(&sk_path, &stroke, &sk_paint) {
                    return;
                }
            }
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient) {
        let Some(shading) = linear_gradient_shading(quad, gradient) else {
            return;
        };
        let paint = shading.paint();
        if self.fill_quad_sampled(quad, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_ellipse_gradient(&mut self, quad: &QuadPath, gradient: &LinearGradient) {
        let Some(shading) = linear_gradient_shading(quad, gradient) else {
            return;
        };
        let paint = shading.paint();
        if self.fill_ellipse_sampled(quad, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_path_gradient(&mut self, quad: &QuadPath, gradient: &PathGradient) {
        if let Some(sk_path) = quad_path(quad) {
            self.fill_sk_path_with_path_gradient(&sk_path, quad, gradient);
        }
    }

    fn fill_quad_ellipse_path_gradient(&mut self, quad: &QuadPath, gradient: &PathGradient) {
        if let Some(sk_path) = quad_ellipse_path(quad) {
            self.fill_sk_path_with_path_gradient(&sk_path, quad, gradient);
        }
    }

    fn fill_quad_polygon(&mut self, quad: &QuadPath, local_points: &[(f32, f32)], paint: Rgba8) {
        let sk_paint = sk_paint(paint);
        if self.fill_polygon_sampled(quad, local_points, &sk_paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_polygon(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(shift) = self.shape_shift {
            if let Some(sk_path) = quad_polygon_path(&unshifted_quad(quad, shift), local_points) {
                if self.stroke_sampled(&sk_path, &stroke, &sk_paint) {
                    return;
                }
            }
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_polygon_gradient(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        gradient: &LinearGradient,
    ) {
        let Some(shading) = linear_gradient_shading(quad, gradient) else {
            return;
        };
        let paint = shading.paint();
        if self.fill_polygon_sampled(quad, local_points, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_polygon_path_gradient(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        gradient: &PathGradient,
    ) {
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            self.fill_sk_path_with_path_gradient(&sk_path, quad, gradient);
        }
    }

    fn fill_quad_polygon_multi(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        paint: Rgba8,
    ) {
        let sk_paint = sk_paint(paint);
        if self.fill_polygon_multi_sampled(quad, contours, &sk_paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_polygon_multi_path(quad, contours) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_polygon_multi(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(shift) = self.shape_shift {
            if let Some(sk_path) = quad_polygon_multi_path(&unshifted_quad(quad, shift), contours) {
                if self.stroke_sampled(&sk_path, &stroke, &sk_paint) {
                    return;
                }
            }
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_polygon_multi_path(quad, contours) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_polygon_multi_gradient(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        gradient: &LinearGradient,
    ) {
        let Some(shading) = linear_gradient_shading(quad, gradient) else {
            return;
        };
        let paint = shading.paint();
        if self.fill_polygon_multi_sampled(quad, contours, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_polygon_multi_path(quad, contours) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_polygon_multi_path_gradient(
        &mut self,
        quad: &QuadPath,
        contours: &[Vec<(f32, f32)>],
        gradient: &PathGradient,
    ) {
        // One fill of the whole multi-contour path, not one per contour:
        // see this method's trait doc for why that is what preserves the
        // hole *and* the single shape-space gradient frame.
        if let Some(sk_path) = quad_polygon_multi_path(quad, contours) {
            self.fill_sk_path_with_path_gradient(&sk_path, quad, gradient);
        }
    }

    fn stroke_quad_curve(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(shift) = self.shape_shift {
            if let Some(sk_path) = quad_curve_path(&unshifted_quad(quad, shift), local_points) {
                if self.stroke_sampled(&sk_path, &stroke, &sk_paint) {
                    return;
                }
            }
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_curve_path(quad, local_points) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_round_rect(&mut self, quad: &QuadPath, corner_radius_pct: f32, paint: Rgba8) {
        let sk_paint = sk_paint(paint);
        if self.fill_round_rect_sampled(quad, corner_radius_pct, &sk_paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_round_rect_path(quad, corner_radius_pct) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn stroke_quad_round_rect(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        paint: Rgba8,
        width_px: f32,
        style: StrokeStyle,
    ) {
        let sk_paint = sk_paint(paint);
        let stroke = sk_stroke(width_px, style);
        if let Some(shift) = self.shape_shift {
            if let Some(sk_path) =
                quad_round_rect_path(&unshifted_quad(quad, shift), corner_radius_pct)
            {
                if self.stroke_sampled(&sk_path, &stroke, &sk_paint) {
                    return;
                }
            }
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_round_rect_path(quad, corner_radius_pct) {
            pixmap.stroke_path(&sk_path, &sk_paint, &stroke, Transform::identity(), None);
        }
    }

    fn fill_quad_round_rect_gradient(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        gradient: &LinearGradient,
    ) {
        let Some(shading) = linear_gradient_shading(quad, gradient) else {
            return;
        };
        let paint = shading.paint();
        if self.fill_round_rect_sampled(quad, corner_radius_pct, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = quad_round_rect_path(quad, corner_radius_pct) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_image(&mut self, quad: &QuadPath, image: &ImagePaint) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let Some(paint) = image_pattern_paint(quad, image) else {
            return;
        };
        // Decal semantics for an out-of-bounds `a:srcRect` window: fill
        // only the in-bounds sub-parallelogram, not the full quad — the
        // overhang of a negative crop stays unpainted instead of getting
        // the pattern's Pad-clamped edge smear ([`image_decal_subquad`];
        // the pattern transform itself is unchanged, it maps the full
        // window onto the full quad, so painting a smaller area does not
        // change which texel any covered pixel samples).
        //
        // Skipped entirely for a tiled fill: there is no single "window"
        // to leave an overhang of — the pattern repeats to cover the
        // whole quad by construction, and `tiled_image_transform`'s own
        // doc comment states that `a:srcRect` is not applied on that
        // path at all, so the insets must not shrink the painted area
        // either.
        let sub_quad = if image.tile_px.is_some() {
            *quad
        } else {
            let Some(sub_quad) = image_decal_subquad(quad, image.crop) else {
                return;
            };
            sub_quad
        };
        if let Some(sk_path) = quad_path(&sub_quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_ellipse_image(&mut self, quad: &QuadPath, image: &ImagePaint) {
        let Some(paint) = image_pattern_paint(quad, image) else {
            return;
        };
        if self.fill_ellipse_sampled(quad, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        // Deliberately no `image_decal_subquad` clipping here yet — see
        // the trait declaration's own scope note on the ellipse variant.
        if let Some(sk_path) = quad_ellipse_path(quad) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_polygon_image(
        &mut self,
        quad: &QuadPath,
        local_points: &[(f32, f32)],
        image: &ImagePaint,
    ) {
        let Some(paint) = image_pattern_paint(quad, image) else {
            return;
        };
        if self.fill_polygon_sampled(quad, local_points, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        // Deliberately no `image_decal_subquad` clipping here yet — see
        // the trait declaration's own scope note (same posture as
        // `fill_quad_ellipse_image`).
        if let Some(sk_path) = quad_polygon_path(quad, local_points) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_quad_round_rect_image(
        &mut self,
        quad: &QuadPath,
        corner_radius_pct: f32,
        image: &ImagePaint,
    ) {
        let Some(paint) = image_pattern_paint(quad, image) else {
            return;
        };
        if self.fill_round_rect_sampled(quad, corner_radius_pct, &paint) {
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        // Deliberately no `image_decal_subquad` clipping here yet — see
        // the trait declaration's own scope note (same posture as
        // `fill_quad_ellipse_image`/`fill_quad_polygon_image`).
        if let Some(sk_path) = quad_round_rect_path(quad, corner_radius_pct) {
            pixmap.fill_path(
                &sk_path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_triangle(&mut self, points: [(f32, f32); 3], paint: Rgba8) {
        let sk_paint = sk_paint(paint);
        if let Some(shift) = self.shape_shift {
            let corners = points.map(|(x, y)| {
                (
                    f64::from(x) - f64::from(shift.0),
                    f64::from(y) - f64::from(shift.1),
                )
            });
            self.fill_sampled(&[crate::gdip::fixed_polygon(&corners)], &sk_paint);
            return;
        }
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        if let Some(sk_path) = triangle_path(points) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn fill_polygon(&mut self, points: &[(f32, f32)], paint: Rgba8) {
        let Some(pixmap) = self.pixmap.as_mut() else {
            return;
        };
        let sk_paint = sk_paint(paint);
        if let Some(sk_path) = polygon_path(points) {
            pixmap.fill_path(
                &sk_path,
                &sk_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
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

    /// A glyph warp is `x + D(x)`, `D` linear between the nodes and constant beyond the first and the last; a row of an [`OutlineFit`] is in
    /// 2048ths of an em and a glyph the table does not list is not moved.
    #[test]
    fn a_glyph_warp_is_linear_between_its_nodes_and_constant_beyond_them() {
        static FIT: OutlineFit = OutlineFit {
            gids: &[7, 9],
            nodes: &[
                [
                    0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200,
                ],
                [
                    0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200,
                ],
            ],
            shifts: &[
                [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120],
                [-10; OUTLINE_FIT_NODES],
            ],
            y_nodes: &[
                [
                    0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200,
                ],
                [
                    0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200,
                ],
            ],
            y_shifts: &[
                [
                    0, -10, -20, -30, -40, -50, -60, -70, -80, -90, -100, -110, -120,
                ],
                [7; OUTLINE_FIT_NODES],
            ],
            grid_box: &[],
            grid_dx: &[],
            grid_dy: &[],
        };
        let em = |fu: f32| fu / 2048.0;
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        let ramp = FIT.get(7).unwrap();
        assert!(
            close(ramp.map(em(-50.0)), em(-50.0)),
            "before the first node: its shift (0)"
        );
        assert!(
            close(ramp.map(em(300.0)), em(330.0)),
            "on a node: that node's shift"
        );
        assert!(
            close(ramp.map(em(150.0)), em(165.0)),
            "midway between two nodes: their mean"
        );
        assert!(
            close(ramp.map(em(1500.0)), em(1620.0)),
            "past the last node: its shift"
        );
        let flat = FIT.get(9).unwrap();
        assert!(
            close(flat.map(0.25), 0.25 - em(10.0)),
            "a flat row moves every x alike"
        );
        assert!(
            close(ramp.map_y(em(150.0)), em(135.0)),
            "heights have a row of their own"
        );
        assert!(
            close(flat.map_y(0.25), 0.25 + em(7.0)),
            "a flat height row moves every height alike"
        );
        assert!(
            FIT.get(8).is_none() && FIT.get(10).is_none(),
            "a glyph not listed is not moved"
        );
        let at_100_ppem = ramp.scaled(100.0);
        assert!(
            (at_100_ppem.map(em(150.0) * 100.0) - em(165.0) * 100.0).abs() < 1e-3,
            "scaled to pixels it is the same warp"
        );
    }

    /// A glyph's 2-D residual grid moves a point by the bilinear blend of the four nodes around it, by the nearest border node's beyond its box, and a
    /// glyph without one (or a table without grid rows at all) not at all.
    #[test]
    fn outline_fit_grid_blends_bilinearly_inside_its_box_and_clamps_outside() {
        const ROW: [i16; OUTLINE_FIT_NODES] = [0; OUTLINE_FIT_NODES];
        // a box one em wide and half an em high; the x shift grows 8 units per column, the height shift 4 units per row (row-major, lowest row first)
        let mut dx = [0i8; OUTLINE_GRID_NODES];
        let mut dy = [0i8; OUTLINE_GRID_NODES];
        for row in 0..OUTLINE_GRID_NY {
            for col in 0..OUTLINE_GRID_NX {
                dx[row * OUTLINE_GRID_NX + col] = (8 * col) as i8;
                dy[row * OUTLINE_GRID_NX + col] = (4 * row) as i8;
            }
        }
        let table = OutlineFit {
            gids: &[5, 6],
            nodes: &[ROW, ROW],
            shifts: &[ROW, ROW],
            y_nodes: &[ROW, ROW],
            y_shifts: &[ROW, ROW],
            grid_box: &[[0, 2048, 0, 1024], [0, 0, 0, 0]],
            grid_dx: Box::leak(vec![dx, [0; OUTLINE_GRID_NODES]].into_boxed_slice()),
            grid_dy: Box::leak(vec![dy, [0; OUTLINE_GRID_NODES]].into_boxed_slice()),
        };
        let em = |fu: f32| fu / 2048.0;
        let close =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        let gridded = table.get(5).unwrap();
        // the middle of the box is half way along both lattices: (NX - 1) / 2 columns (8 units each) and (NY - 1) / 2 rows (4 units each)
        let (mid_dx, mid_dy) = (
            8.0 * (OUTLINE_GRID_NX - 1) as f32 / 2.0,
            4.0 * (OUTLINE_GRID_NY - 1) as f32 / 2.0,
        );
        assert!(
            close(
                gridded.map_grid(0.5, 0.25),
                (0.5 + em(mid_dx), 0.25 + em(mid_dy))
            ),
            "{:?}",
            gridded.map_grid(0.5, 0.25)
        );
        // a node's own shift: the last column and the last row are the top-right corner
        let (far_dx, far_dy) = (
            8.0 * (OUTLINE_GRID_NX - 1) as f32,
            4.0 * (OUTLINE_GRID_NY - 1) as f32,
        );
        assert!(close(
            gridded.map_grid(1.0, 0.5),
            (1.0 + em(far_dx), 0.5 + em(far_dy))
        ));
        // beyond the box: the border node's shift, whatever the distance
        assert!(close(
            gridded.map_grid(3.0, 2.0),
            (3.0 + em(far_dx), 2.0 + em(far_dy))
        ));
        assert!(
            close(gridded.map_grid(-1.0, -1.0), (-1.0, -1.0)),
            "the bottom-left node shifts nothing"
        );
        // in pixels it is the same grid
        let at_100 = gridded.scaled(100.0).map_grid(50.0, 25.0);
        assert!(
            close(
                at_100,
                (50.0 + em(mid_dx) * 100.0, 25.0 + em(mid_dy) * 100.0)
            ),
            "{at_100:?}"
        );
        // a glyph whose box is empty carries no grid; neither does a table without grid rows
        let plain = table.get(6).unwrap();
        assert!(close(plain.map_grid(0.3, 0.3), (0.3, 0.3)));
        let bare = OutlineFit {
            gids: &[5],
            nodes: &[ROW],
            shifts: &[ROW],
            y_nodes: &[ROW],
            y_shifts: &[ROW],
            grid_box: &[],
            grid_dx: &[],
            grid_dy: &[],
        };
        assert!(close(bare.get(5).unwrap().map_grid(0.3, 0.3), (0.3, 0.3)));
    }

    /// A shape may author `a:ext cy="0"` (or `cx="0"`) and still hold a
    /// full text body -- PowerPoint lays that text out at its natural
    /// size and lets it overflow the box.
    /// `poi_with_japanese.pptx`'s own `Rectangle 3`
    /// (`<a:off x="0" y="457200"/><a:ext cx="9144000" cy="0"/>`) carries
    /// most of that slide's body text; while `glyph_frame_transform`
    /// forwarded a degenerate quad to `quad_image_transform`'s own
    /// `None`, every one of those glyphs was dropped silently and the
    /// slide rendered without them.
    #[test]
    fn glyph_frame_transform_still_maps_text_in_a_zero_height_box() {
        let flat = QuadPath {
            corners: [(10.0, 20.0), (110.0, 20.0), (110.0, 20.0), (10.0, 20.0)],
        };
        let t = glyph_frame_transform(&flat).expect("a zero-height box still lays text out");
        // The collapsed axis carries no direction, so it takes the
        // un-rotated unit basis: local (0,0) is the box's own corner and
        // local (x, y) lands x right and y down from it, unscaled.
        assert_eq!(map_point(t, 0.0, 0.0), (10.0, 20.0));
        assert_eq!(map_point(t, 30.0, 0.0), (40.0, 20.0));
        assert_eq!(map_point(t, 0.0, 12.0), (10.0, 32.0));

        // Same for a zero-*width* box.
        let thin = QuadPath {
            corners: [(10.0, 20.0), (10.0, 20.0), (10.0, 90.0), (10.0, 90.0)],
        };
        let t = glyph_frame_transform(&thin).expect("a zero-width box still lays text out");
        assert_eq!(map_point(t, 0.0, 0.0), (10.0, 20.0));
        assert_eq!(map_point(t, 30.0, 0.0), (40.0, 20.0));
    }

    /// The non-degenerate path must be untouched by that change -- an
    /// ordinary axis-aligned box still maps local pen space one-to-one
    /// onto itself plus a translation, exactly as before.
    #[test]
    fn glyph_frame_transform_is_unchanged_for_an_ordinary_box() {
        let quad = QuadPath {
            corners: [(10.0, 20.0), (110.0, 20.0), (110.0, 90.0), (10.0, 90.0)],
        };
        let t = glyph_frame_transform(&quad).expect("ordinary box");
        assert_eq!(map_point(t, 0.0, 0.0), (10.0, 20.0));
        assert_eq!(map_point(t, 30.0, 12.0), (40.0, 32.0));
    }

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
        assert_eq!(s.dash, None, "Solid (the default) carries no dash array");

        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: DashPattern::Solid,
                subpixel_position: false,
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
                dash: DashPattern::Solid,
                subpixel_position: false,
            },
        );
        assert_eq!(s.line_cap, tiny_skia::LineCap::Square);
        assert_eq!(s.line_join, tiny_skia::LineJoin::Bevel);
    }

    /// `DashPattern` -> `tiny_skia::StrokeDash`: each preset's own
    /// line-width multiples ([`DashPattern::multiples`]) scaled by the
    /// call's `width_px` -- checked via `StrokeDash`'s own `PartialEq`
    /// (no public accessor exists, so equality against an independently
    /// constructed expected value is the only way to check this from
    /// outside `tiny_skia_path::dash`, and this module is not that crate,
    /// so this is exactly as much inspection as is possible).
    #[test]
    fn sk_stroke_scales_the_dash_pattern_by_the_resolved_stroke_width() {
        let s = sk_stroke(
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Dash,
                subpixel_position: false,
            },
        );
        assert_eq!(
            s.dash,
            StrokeDash::new(vec![8.0, 6.0], 0.0),
            "Dash's 4,3 multiples scaled by width_px=2.0"
        );

        let s = sk_stroke(
            1.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::SysDashDotDot,
                subpixel_position: false,
            },
        );
        assert_eq!(
            s.dash,
            StrokeDash::new(vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0], 0.0),
            "SysDashDotDot's own multiples, unscaled at width_px=1.0"
        );
    }

    #[test]
    fn sk_stroke_solid_has_no_dash_array_regardless_of_width() {
        let s = sk_stroke(
            5.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Solid,
                subpixel_position: false,
            },
        );
        assert_eq!(s.dash, None);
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

    /// [`snap_hairline_axis`]'s own core case, direct on the pure
    /// function: a hairline (`width_px == 1.0`) axis whose two endpoints
    /// coincide exactly on an integer pixel boundary (`min == max ==
    /// 100.0`, the [`QuadPath`]-degenerate-connector shape) snaps both
    /// ends to `100.5` — the center of pixel row/column 100 under the
    /// `[n, n+1)` half-open convention this crate's EMU->px rounding
    /// already commits to.
    #[test]
    fn snap_hairline_axis_snaps_a_boundary_centerline_to_the_pixel_center() {
        assert_eq!(snap_hairline_axis(100.0, 100.0, 1.0), (100.5, 100.5));
    }

    /// A real (non-degenerate) hairline rectangle edge: `min`/`max` each
    /// snap *independently* to their own pixel row/column's center (not a
    /// single shared centerline) — `2.3` (inside row 2) and `7.9` (inside
    /// row 7) snap to `2.5`/`7.5` respectively, each simply "round down to
    /// this coordinate's own pixel row/column, then center."
    #[test]
    fn snap_hairline_axis_snaps_each_edge_of_a_real_rectangle_independently() {
        assert_eq!(snap_hairline_axis(2.3, 7.9, 1.0), (2.5, 7.5));
    }

    /// This bug's own explicit non-goal: a non-hairline width (here,
    /// `2.0`, twice a real hairline) leaves the axis completely untouched
    /// — a 2px+ stroke already legitimately covers more than one row/
    /// column, so there is no single row to snap onto, and disabling this
    /// case's AA would be a real regression, not a fix.
    #[test]
    fn snap_hairline_axis_leaves_a_non_hairline_width_unchanged() {
        assert_eq!(snap_hairline_axis(100.0, 100.0, 2.0), (100.0, 100.0));
        assert_eq!(snap_hairline_axis(2.0, 8.0, 0.0), (2.0, 8.0));
    }

    /// [`snap_hairline_quad`]'s own axis-alignment gate: a genuinely
    /// diagonal (non-axis-aligned) quad at a hairline width must come back
    /// completely unchanged — this bug's own stated scope boundary
    /// ("diagonal strokes... should remain anti-aliased normally"), not
    /// merely "less snapped."
    #[test]
    fn snap_hairline_quad_leaves_a_diagonal_quad_unchanged() {
        let diamond = QuadPath {
            corners: [(10.0, 1.0), (19.0, 10.0), (10.0, 19.0), (1.0, 10.0)],
        };
        assert_eq!(snap_hairline_quad(&diamond, 1.0), diamond);
    }

    /// [`snap_hairline_quad`]'s target case: an axis-aligned box (a real
    /// rectangle's outline here; the degenerate zero-height/zero-width
    /// `p:cxnSp` "line" connector case is [`stroke_quad_snaps_a_hairline_
    /// horizontal_connector_line_to_a_crisp_single_row`]'s own end-to-end
    /// pixel proof below) at a hairline width snaps every corner's own
    /// `x`/`y` to its own axis' pixel-center, preserving which corner sat
    /// at which extreme.
    #[test]
    fn snap_hairline_quad_snaps_an_axis_aligned_box_at_hairline_width() {
        let quad = QuadPath {
            corners: [(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)],
        };
        let snapped = snap_hairline_quad(&quad, 1.0);
        assert_eq!(
            snapped,
            QuadPath {
                // Every corner's own coordinate is already an exact
                // integer here (pipeline-realistic — `emu_to_px_scaled`
                // rounds EMU -> px before this crate ever sees an f32), so
                // both edges on each axis snap the same "round direction"
                // (`floor(v) + 0.5`) as `v` itself: `2.0` -> `2.5`, `8.0`
                // -> `8.5`.
                corners: [(2.5, 2.5), (8.5, 2.5), (8.5, 8.5), (2.5, 8.5)],
            }
        );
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

    /// The largest departure of a path's curves from the ellipse centred at `(cx, cy)` with semi-axes `(a, b)`, as a fraction of the
    /// radius: every curve is sampled 64 times and the point's normalised radius `sqrt(((x - cx) / a)^2 + ((y - cy) / b)^2)` compared with 1.
    fn max_ellipse_departure(path: &tiny_skia::Path, cx: f32, cy: f32, a: f32, b: f32) -> f32 {
        use tiny_skia::PathSegment;
        let mut cur = (0.0f32, 0.0f32);
        let mut worst = 0.0f32;
        let mut check = |x: f32, y: f32| {
            let r = (((x - cx) / a).powi(2) + ((y - cy) / b).powi(2)).sqrt();
            worst = worst.max((r - 1.0).abs());
        };
        for seg in path.segments() {
            match seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => {
                    check(p.x, p.y);
                    cur = (p.x, p.y);
                }
                PathSegment::QuadTo(c, p) => {
                    for i in 1..=64 {
                        let t = i as f32 / 64.0;
                        let u = 1.0 - t;
                        check(
                            u * u * cur.0 + 2.0 * u * t * c.x + t * t * p.x,
                            u * u * cur.1 + 2.0 * u * t * c.y + t * t * p.y,
                        );
                    }
                    cur = (p.x, p.y);
                }
                PathSegment::CubicTo(c1, c2, p) => {
                    for i in 1..=64 {
                        let t = i as f32 / 64.0;
                        let u = 1.0 - t;
                        let (w0, w1, w2, w3) =
                            (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        check(
                            w0 * cur.0 + w1 * c1.x + w2 * c2.x + w3 * p.x,
                            w0 * cur.1 + w1 * c1.y + w2 * c2.y + w3 * p.y,
                        );
                    }
                    cur = (p.x, p.y);
                }
                PathSegment::Close => {}
            }
        }
        worst
    }

    /// **An ellipse is round at any size.** The path used to be tiny-skia's `push_oval` on a UNIT circle scaled up afterwards, and `push_oval` is
    /// conics split into quads at a tolerance of 0.25 *units*: on a radius-1 circle that is eight quads, each bulging `+0.31%` of the radius
    /// at its middle (1.6 px on the 528 px semi-axis of `lo_sd_crop-to-shape`'s ellipse-cropped picture, where PowerPoint and LibreOffice
    /// are round to 0.02%). Eight cubic Beziers are round to a millionth, so the departure is held to 0.002% here: a circle of radius 300
    /// px and a 1000 x 400 ellipse.
    #[test]
    fn an_ellipse_path_is_round_to_a_few_millionths_at_any_size() {
        let circle = QuadPath {
            corners: [(0.0, 0.0), (600.0, 0.0), (600.0, 600.0), (0.0, 600.0)],
        };
        let path = quad_ellipse_path(&circle).expect("a circle path");
        let worst = max_ellipse_departure(&path, 300.0, 300.0, 300.0, 300.0);
        assert!(worst < 2.0e-5, "the circle departs from round by {worst}");
        let wide = QuadPath {
            corners: [(10.0, 20.0), (1010.0, 20.0), (1010.0, 420.0), (10.0, 420.0)],
        };
        let path = quad_ellipse_path(&wide).expect("an ellipse path");
        let worst = max_ellipse_departure(&path, 510.0, 220.0, 500.0, 200.0);
        assert!(worst < 2.0e-5, "the ellipse departs from round by {worst}");
    }

    /// The path still starts at the ellipse's rightmost point and runs toward the bottom (clockwise on screen): the start and direction
    /// `push_oval` drew, which a dashed outline's phase depends on.
    #[test]
    fn an_ellipse_path_starts_at_the_right_and_runs_clockwise() {
        use tiny_skia::PathSegment;
        let quad = QuadPath {
            corners: [(100.0, 50.0), (500.0, 50.0), (500.0, 250.0), (100.0, 250.0)],
        };
        let path = quad_ellipse_path(&quad).expect("an ellipse path");
        let mut segments = path.segments();
        let Some(PathSegment::MoveTo(start)) = segments.next() else {
            panic!("the path opens with a move");
        };
        assert!(
            (start.x - 500.0).abs() < 1e-3 && (start.y - 150.0).abs() < 1e-3,
            "starts at the right-hand extreme, got {start:?}"
        );
        let first_end = match segments.next() {
            Some(PathSegment::CubicTo(_, _, p) | PathSegment::QuadTo(_, p)) => p,
            other => panic!("the first curve ends at a point, got {other:?}"),
        };
        assert!(
            first_end.x < 500.0 && first_end.y > 150.0,
            "heads toward the bottom first, ends at {first_end:?}"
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
    fn fill_glyph_path_paints_the_true_contour_not_its_bounding_box() {
        // A hand-built triangle, not a real font outline -- this test's
        // job is to prove `GlyphPath` -> `tiny_skia::Path` conversion
        // and the nonzero-winding fill itself, the same isolation
        // `fill_quad`'s own diamond test uses; `xenon_raster::glyph`'s
        // own tests already cover real font outline extraction.
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 20.0),
                GlyphPathCommand::LineTo(20.0, 20.0),
                GlyphPathCommand::LineTo(10.0, 0.0),
                GlyphPathCommand::Close,
            ],
        };
        backend.fill_glyph_path(&triangle, Rgba8::BLACK, None);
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
            "the bounding box's top-left corner is outside the triangle"
        );
        assert_eq!(
            px(10, 15),
            [0, 0, 0, 255],
            "a point well inside the triangle's own contour is filled"
        );
    }

    /// [`transform_glyph_path_into_quad`]'s regression guard for the
    /// overwhelmingly common case (no rotation anywhere in a shape's own
    /// ancestor chain): an axis-aligned `quad` that exactly matches the
    /// local frame's own box must reproduce byte-identical painted output
    /// to painting the untransformed path directly — the "identity plus
    /// zero translation" degenerate case of the general affine map.
    #[test]
    fn transform_glyph_path_into_quad_is_the_identity_on_an_axis_aligned_matching_quad() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 20.0),
                GlyphPathCommand::LineTo(20.0, 20.0),
                GlyphPathCommand::LineTo(10.0, 0.0),
                GlyphPathCommand::Close,
            ],
        };
        let axis_aligned_quad = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        let mapped = transform_glyph_path_into_quad(&axis_aligned_quad, &triangle)
            .expect("an axis-aligned quad is never degenerate");

        let mut direct = TinySkiaBackend::default();
        direct.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        direct.fill_glyph_path(&triangle, Rgba8::BLACK, None);
        let direct_buf = direct.end().expect("end ok");

        let mut via_quad = TinySkiaBackend::default();
        via_quad.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        via_quad.fill_glyph_path(&mapped, Rgba8::BLACK, None);
        let via_quad_buf = via_quad.end().expect("end ok");

        assert_eq!(
            direct_buf.pixels, via_quad_buf.pixels,
            "an axis-aligned quad must paint byte-identically to the untransformed path"
        );
    }

    /// The discriminating property for [`transform_glyph_path_into_quad`]:
    /// a genuinely rotated `quad` (a 20x20 box rotated 90 degrees
    /// clockwise about its own center — hand-derived via the exact
    /// [`shape_local_transform`]-shape rotation formula this crate's own
    /// `render.rs` doc comment cites, then independently re-derived here
    /// by direct corner-by-corner substitution, not merely asserted) must
    /// paint the same triangle *rotated with it*, not left in its own
    /// un-rotated device position — RN-REQ-16 extended to glyph outlines,
    /// the exact gap this run closes.
    #[test]
    fn transform_glyph_path_into_quad_rotates_the_outline_with_a_rotated_quad() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 20.0),  // local bottom-left
                GlyphPathCommand::LineTo(20.0, 20.0), // local bottom-right
                GlyphPathCommand::LineTo(10.0, 0.0),  // local top-middle
                GlyphPathCommand::Close,
            ],
        };
        // A 20x20 box rotated 90 degrees clockwise about its own center
        // (10, 10): local (0,0)/(20,0)/(0,20)/(20,20) map to device
        // (20,0)/(20,20)/(0,0)/(0,20) respectively (hand-derived: local
        // top-left's own vector from center, (-10,-10), rotates to
        // (10,-10), landing at device (20,0); the other three corners
        // follow the same 90-degree turn) — reordered to this crate's own
        // perimeter convention [TL, TR, BR, BL], matching exactly how
        // `xenon-raster::scene` reorders `ResolvedShape::device_corners`'
        // raw `[TL, TR, BL, BR]` output.
        let rotated_quad = QuadPath {
            corners: [(20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (0.0, 0.0)],
        };
        let mapped = transform_glyph_path_into_quad(&rotated_quad, &triangle)
            .expect("a genuinely rotated, non-degenerate quad");
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_glyph_path(&mapped, Rgba8::BLACK, None);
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
        // The rotated triangle's own three vertices are device (0,0),
        // (0,20), (20,10) -- see this test's own doc comment for the
        // corner-by-corner derivation. (15, 2) sits well outside that
        // rotated triangle (the same point the *un-rotated* triangle's
        // own sibling test would have found *inside* — the exact
        // discriminating property), while (5, 10) sits well inside it.
        assert_eq!(
            px(15, 2),
            [255, 255, 255, 255],
            "a point outside the *rotated* triangle's own true contour must stay unpainted"
        );
        assert_eq!(
            px(5, 10),
            [0, 0, 0, 255],
            "a point well inside the rotated triangle's own true contour must be filled"
        );
    }

    /// [`transform_glyph_path_into_quad`]/[`quad_from_local_rect`] share
    /// [`glyph_frame_transform`]'s own degenerate-axis handling.
    ///
    /// **This assertion is the reverse of what it used to be, and the
    /// reversal is the fix.** It previously required both functions to
    /// return `None` on a collapsed quad, reasoning that such a quad "has
    /// no real local frame to map from". For an *image* that is right --
    /// there is no area to sample into. For **text** it is not: a shape
    /// may author `a:ext cy="0"` and still hold a full text body, and
    /// real PowerPoint lays that text out at its natural size and lets it
    /// overflow the box. Returning `None` here made
    /// `poi_with_japanese.pptx`'s own `Rectangle 3`
    /// (`<a:ext cx="9144000" cy="0"/>`), which carries most of that
    /// slide's body text, render completely blank -- the glyphs were
    /// dropped silently, one `?` at a time.
    ///
    /// A zero-length edge carries no direction, so there is no rotation
    /// to recover along it; the collapsed axis takes the un-rotated unit
    /// basis, which is what an unrotated shape's map already is. That is
    /// not a fabricated answer -- it is the only defined one, and it
    /// keeps a run's decorations ([`quad_from_local_rect`]) with its
    /// glyphs instead of splitting them.
    #[test]
    fn transform_glyph_path_into_quad_and_quad_from_local_rect_still_map_on_a_zero_width_quad() {
        let degenerate = QuadPath {
            corners: [(5.0, 0.0), (5.0, 0.0), (5.0, 20.0), (5.0, 20.0)],
        };
        let dot = GlyphPath {
            commands: vec![GlyphPathCommand::MoveTo(3.0, 7.0), GlyphPathCommand::Close],
        };
        let mapped = transform_glyph_path_into_quad(&degenerate, &dot)
            .expect("a zero-width box still lays its text out");
        // Local +y runs down the quad's own (real, 20px) vertical edge;
        // local +x, on the collapsed axis, is the un-rotated unit right.
        assert_eq!(
            mapped.commands,
            vec![GlyphPathCommand::MoveTo(8.0, 7.0), GlyphPathCommand::Close]
        );

        let rect = RectPath {
            x: 0.0,
            y: 0.0,
            w: 5.0,
            h: 5.0,
        };
        let bar = quad_from_local_rect(&degenerate, &rect)
            .expect("a decoration bar maps wherever its own glyphs do");
        assert_eq!(
            bar.corners,
            [(5.0, 0.0), (10.0, 0.0), (10.0, 5.0), (5.0, 5.0)]
        );
    }

    /// [`quad_from_local_rect`]'s own rotated-mapping proof, the rect
    /// sibling of [`transform_glyph_path_into_quad_rotates_the_outline_with_a_rotated_quad`]:
    /// a local axis-aligned rect (a decoration's own underline/strike
    /// bar) maps onto the same 90-degree-rotated quad as a genuinely
    /// rotated quadrilateral, not an axis-aligned rect in its own
    /// un-rotated device position.
    #[test]
    fn quad_from_local_rect_rotates_the_rect_with_a_rotated_quad() {
        let rotated_quad = QuadPath {
            corners: [(20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (0.0, 0.0)],
        };
        // A thin horizontal bar along the local frame's own bottom edge
        // (y in [18, 20], the whole local width) -- an underline's own
        // typical local-space shape.
        let local_bar = RectPath {
            x: 0.0,
            y: 18.0,
            w: 20.0,
            h: 2.0,
        };
        let mapped = quad_from_local_rect(&rotated_quad, &local_bar)
            .expect("a genuinely rotated, non-degenerate quad");
        // Using this test's own sibling's already-verified per-corner
        // rotation formula: local (0,18)->device (2,0), (20,18)->device
        // (2,20), (20,20)->device (0,20), (0,20)->device (0,0) -- a
        // thin *vertical* bar along the device frame's own left edge,
        // not a horizontal one in its own old un-rotated position.
        assert_eq!(
            mapped.corners,
            [(2.0, 0.0), (2.0, 20.0), (0.0, 20.0), (0.0, 0.0)]
        );
    }

    /// The ring presets' geometry as PowerPoint draws it (`gen_warp_decks.py` with `warp_cases_ring.json`): two copies of one ellipse, half-height `adj h / 200000`, against the
    /// frame's top and bottom, so the line's band is `h - 2r` high -- 120 / 60 / 150 / 3 px of 300 at `adj` 60000 / 80000 / 50000 / 99000 (measured 121 / 61 / 151 / 3), 80 of
    /// 200 (measured 81) -- on the far arc (rows `0..band`) a quarter of the way round and on the near arc (rows `2r..h`) three quarters round. `RingOutside` goes the other
    /// way: near arc first.
    #[test]
    fn a_ring_warp_stands_the_line_on_the_far_arc_then_on_the_near_one() {
        let ring = |preset, adj, w: f32, h: f32| {
            RingWarp::new(
                TextWarpBand {
                    preset,
                    adj,
                    band: 0,
                    align: TextWarpAlign::Centre,
                    frame_emu: (0, 0),
                },
                w,
                h,
            )
        };
        let at = |r: &RingWarp, round: f32, v: f32| r.point(round / RingWarp::SPAN, v);
        let near = |got: (f32, f32), want: (f32, f32)| {
            assert!(
                (got.0 - want.0).abs() < 0.3 && (got.1 - want.1).abs() < 0.3,
                "{got:?} is not {want:?}"
            );
        };
        for (adj, w, h, band) in [
            (60_000, 700.0, 300.0, 120.0),
            (80_000, 700.0, 300.0, 60.0),
            (50_000, 700.0, 300.0, 150.0),
            (99_000, 700.0, 300.0, 3.0),
            (60_000, 500.0, 200.0, 80.0),
        ] {
            let inside = ring(TextWarpPreset::RingInside, adj, w, h);
            near(at(&inside, 0.25, 0.0), (w / 2.0, 0.0));
            near(at(&inside, 0.25, 1.0), (w / 2.0, band));
            near(at(&inside, 0.75, 0.0), (w / 2.0, h - band));
            near(at(&inside, 0.75, 1.0), (w / 2.0, h));
            let outside = ring(TextWarpPreset::RingOutside, adj, w, h);
            near(at(&outside, 0.25, 0.0), (w / 2.0, h - band));
            near(at(&outside, 0.75, 1.0), (w / 2.0, band));
        }
        // an `adj` outside ECMA's 50000..99000 is pinned, never a ring turned inside out
        let pinned = ring(TextWarpPreset::RingInside, 10_000, 700.0, 300.0);
        near(at(&pinned, 0.25, 1.0), (350.0, 150.0));
    }

    /// The line is spread round the ring BY ARC LENGTH: a twenty-fourth of the way round a 700 x 300 ring (the first of the lab's twenty-four bars) is 62.7 px along the arc from
    /// the left vertex, at x = 41.9 and 42.7 px above the ellipse's centre line; uniform in ANGLE it would sit at x = 11.9, uniform in x at 58.3. Both ends of the line meet at the
    /// left vertex, and the line itself covers 48/49 of the perimeter ([`RingWarp::SPAN`]).
    #[test]
    fn a_ring_warp_spreads_the_line_evenly_along_the_arc() {
        let ring = RingWarp::new(
            TextWarpBand {
                preset: TextWarpPreset::RingInside,
                adj: 60_000,
                band: 0,
                align: TextWarpAlign::Centre,
                frame_emu: (0, 0),
            },
            700.0,
            300.0,
        );
        let (x, y) = ring.point(1.0 / 24.0 / RingWarp::SPAN, 0.0);
        assert!(
            (x - 41.89).abs() < 0.3 && (y - (90.0 - 42.69)).abs() < 0.3,
            "({x}, {y})"
        );
        let (x, y) = ring.point(3.0 / 24.0 / RingWarp::SPAN, 0.0);
        assert!(
            (x - 162.49).abs() < 0.3 && (y - (90.0 - 75.99)).abs() < 0.3,
            "({x}, {y})"
        );
        // the start of the line is the left vertex; its end stops a forty-ninth of the perimeter short of it
        let (x0, y0) = ring.point(0.0, 0.0);
        assert!(x0.abs() < 0.01 && (y0 - 90.0).abs() < 0.01, "({x0}, {y0})");
        let (x1, y1) = ring.point(1.0, 0.0);
        // 30.7 px of arc short, on the near arc: 14.8 px in from the vertex and 25.9 px under the ellipse's centre line
        assert!(
            (x1 - 14.76).abs() < 0.3 && (y1 - 115.86).abs() < 0.3,
            "({x1}, {y1})"
        );
        // the second half of the line runs right to left: it reads mirrored
        let (xa, _) = ring.point(0.6, 0.5);
        let (xb, _) = ring.point(0.7, 0.5);
        assert!(xb < xa, "{xb} is left of {xa}");
    }

    /// [`warp_glyph_path`] spreads a ring's line over the line box it is handed, not over the frame: a point at the line's own quarter lands at the top centre whatever the
    /// line's place in the shape, and the frame's own corner is added last ([`WarpLineBox::frame_origin`]).
    #[test]
    fn warp_glyph_path_spreads_a_ring_over_the_lines_own_extent() {
        let band = TextWarpBand {
            preset: TextWarpPreset::RingInside,
            adj: 60_000,
            band: 0,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let guides = WarpGuides::new(band, 700.0, 300.0);
        let quarter = 0.25 / RingWarp::SPAN;
        let mark = |x: f32| GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(x, 50.0),
                GlyphPathCommand::LineTo(x, 60.0),
            ],
        };
        let first = |path: &GlyphPath| match path.commands[0] {
            GlyphPathCommand::MoveTo(x, y) => (x, y),
            _ => unreachable!("a mark starts with a move"),
        };
        // a line 400 px wide starting 100 px in: its quarter is at x = 100 + 400 * quarter
        let line = WarpLineBox {
            left: 100.0,
            width: 400.0,
            top: 50.0,
            height: 10.0,
            frame_origin: (0.0, 0.0),
        };
        let own = warp_glyph_path(&mark(100.0 + 400.0 * quarter), &guides, line);
        let (x, y) = first(&own);
        assert!((x - 350.0).abs() < 0.3 && y.abs() < 0.3, "({x}, {y})");
        let moved = warp_glyph_path(
            &mark(100.0 + 400.0 * quarter),
            &guides,
            WarpLineBox {
                frame_origin: (0.25, -0.5),
                ..line
            },
        );
        let (x, y) = first(&moved);
        assert!(
            (x - 350.25).abs() < 0.3 && (y + 0.5).abs() < 0.3,
            "({x}, {y})"
        );
    }

    /// PowerPoint's own short widths ([`GuidePath::cut_short`]): a straight guide path as long as the frame is wide is cut to 48/49 at exactly these whole pixel widths
    /// between 780 and 905 (`textPlain` and `textTriangleInverted` swept in PowerPoint, 151 widths), never under 784 px, and at the corpus's own 8467318 EMU frame -- whose
    /// width is 888.957275390625 in single precision, which is the number that has to go into the test, not the double it was rounded from.
    #[test]
    fn a_straight_guide_path_is_cut_short_at_powerpoints_own_widths() {
        let straight = |w: f32| GuidePath::cut_short(&[(0.0, 0.0), (w, 0.0)]);
        let short: Vec<u16> = (780..=905).filter(|&w| straight(f32::from(w))).collect();
        assert_eq!(
            short,
            [
                786, 789, 799, 802, 809, 812, 822, 825, 835, 838, 848, 851, 858, 861, 871, 874,
                884, 887, 897, 900
            ]
        );
        // `L / 49` has to fall in the upper half of `L`'s own binade for the product to round up: no length from 512 to 784 px can be cut short
        assert!(
            (512..784).all(|w: u16| !straight(f32::from(w))),
            "nothing from 512 to 784 px"
        );
        for w in [
            888.25, 888.5, 888.75, 889.25, 889.5, 811.5, 812.5, 899.5, 900.5,
        ] {
            assert!(!straight(w), "{w} px is whole in PowerPoint");
        }
        let band = |preset, frame_emu| TextWarpBand {
            preset,
            adj: 50_000,
            band: 0,
            align: TextWarpAlign::Centre,
            frame_emu,
        };
        // `lo_sd_tdf114848` slide 1's own triangle: its straight top path is cut short, its two-segment bottom path is whole (sixteen bars measured in that frame)
        let (top, bottom) = straight_guide_corners(
            band(TextWarpPreset::TriangleInverted, (8_467_318, 923_330)),
            888.96,
            96.94,
        );
        assert!(GuidePath::cut_short(&top.expect("a straight top")));
        assert!(!GuidePath::cut_short(
            &bottom.expect("a two-segment bottom")
        ));
        // the two-segment path has a length of its own: at 812 x 96.94 px both paths are short, at 852 only the bottom one, at 848 only the top one
        for (w, top_short, bottom_short) in [
            (812, true, true),
            (852, false, true),
            (848, true, false),
            (816, false, false),
        ] {
            let (top, bottom) = straight_guide_corners(
                band(TextWarpPreset::TriangleInverted, (w * 9525, 923_330)),
                0.0,
                0.0,
            );
            assert_eq!(
                GuidePath::cut_short(&top.expect("top")),
                top_short,
                "top at {w}"
            );
            assert_eq!(
                GuidePath::cut_short(&bottom.expect("bottom")),
                bottom_short,
                "bottom at {w}"
            );
        }
        // a curved path has no corners to measure: it is taken whole
        let (top, bottom) =
            straight_guide_corners(band(TextWarpPreset::Wave1, (812 * 9525, 923_330)), 0.0, 0.0);
        assert!(top.is_none() && bottom.is_none());
        assert!((GuidePath::span_of(None) - 1.0).abs() < f32::EPSILON);
    }

    /// A point of a warped line sits on the straight segment between its two guide paths' points at the same ARC-LENGTH fraction ([`WarpGuides`]): the sides of sixteen
    /// upright bars PowerPoint warped, read off its export (`report_warp_bars.py`). Under `textDeflateInflate` (`adj` 24108, 700 x 300 px) the second line's bar side a
    /// quarter of the way along runs from (177.00, 106.48) on the curve down to (181.06, 300) on the frame's bottom: it LEANS, 4 px, where `x = u w` puts both ends at 181.
    #[test]
    fn a_warped_point_hangs_between_its_guide_paths_at_their_arc_length_fraction() {
        let guides = |preset, adj, band| {
            WarpGuides::new(
                TextWarpBand {
                    preset,
                    adj,
                    band,
                    align: TextWarpAlign::Centre,
                    frame_emu: (0, 0),
                },
                700.0,
                300.0,
            )
        };
        let near = |got: (f32, f32), want: (f32, f32), what: &str| {
            assert!(
                (got.0 - want.0).abs() < 0.5 && (got.1 - want.1).abs() < 0.5,
                "{what}: {got:?}, PowerPoint's {want:?}"
            );
        };
        // (u, top point, bottom point) of PowerPoint's own bars
        let deflate_1 = guides(TextWarpPreset::DeflateInflate, 24_108, 1);
        for (u, top, bottom) in [
            (0.0335, (22.37, 155.56), (23.56, 300.0)),
            (0.2585, (177.00, 106.48), (181.06, 300.0)),
            (0.4854, (339.41, 87.49), (339.84, 300.0)),
            (0.7732, (545.31, 111.63), (541.31, 300.0)),
        ] {
            near(deflate_1.point(u, 0.0), top, "deflate-inflate band 1 top");
            near(
                deflate_1.point(u, 1.0),
                bottom,
                "deflate-inflate band 1 bottom",
            );
            let mid = deflate_1.point(u, 0.5);
            near(
                mid,
                ((top.0 + bottom.0) / 2.0, (top.1 + bottom.1) / 2.0),
                "halfway down the side",
            );
        }
        let deflate_0 = guides(TextWarpPreset::DeflateInflate, 24_108, 0);
        near(deflate_0.point(0.2268, 0.0), (158.88, 0.0), "band 0 top");
        near(
            deflate_0.point(0.2268, 1.0),
            (154.69, 81.70),
            "band 0 bottom",
        );
        // the wave is ECMA's one cubic: up to 1.75 px from the top a fifth of the way along, down to 73.5 px four fifths along (PowerPoint's own line ends 0.6 px short
        // of the wave's end, so its last bars are that much left of the path's own fraction: read here up to the middle)
        let wave = guides(TextWarpPreset::Wave1, 12_500, 0);
        near(wave.point(0.1616, 0.0), (110.38, 3.35), "wave top, rising");
        near(wave.point(0.2268, 0.0), (157.13, 1.75), "wave top, crest");
        near(wave.point(0.4854, 0.0), (339.50, 34.79), "wave top, middle");
        near(
            wave.point(0.4854, 1.0),
            (339.50, 259.79),
            "wave bottom, middle",
        );
        // the cans are half-ellipses, vertical at the frame's edges: a point 6.5% along is only 40.75 px in, where `x = u w` puts it at 45.6 (PowerPoint's own bars sit
        // 0.5 to 0.85 px further along the arc than its length says over the first half of the path and on it over the second, hence the wider margin)
        let near_can = |got: (f32, f32), want: (f32, f32), what: &str| {
            assert!(
                (got.0 - want.0).abs() < 1.0 && (got.1 - want.1).abs() < 1.0,
                "{what}: {got:?}, PowerPoint's {want:?}"
            );
        };
        let can_up = guides(TextWarpPreset::CanUp, 85_714, 0);
        near_can(can_up.point(0.0652, 0.0), (40.75, 22.81), "can up top");
        near_can(can_up.point(0.1616, 1.0), (109.13, 269.04), "can up bottom");
        near_can(
            can_up.point(0.4854, 0.0),
            (340.00, 0.25),
            "can up top, centre",
        );
        let can_down = guides(TextWarpPreset::CanDown, 14_286, 0);
        near_can(can_down.point(0.1281, 0.0), (85.25, 28.20), "can down top");
        near_can(
            can_down.point(0.4854, 1.0),
            (340.00, 300.0),
            "can down bottom, centre",
        );
        // an authored `adj` under a can's 66667 minimum is pinned: the band is two thirds of the frame, the arc a third
        let pinned = guides(TextWarpPreset::CanUp, 30_000, 0);
        let (top, bottom) = (pinned.point(0.5, 0.0), pinned.point(0.5, 1.0));
        assert!(
            (bottom.1 - top.1 - 200.0).abs() < 0.2,
            "{top:?} .. {bottom:?}"
        );
        // a triangle's two straight paths: evenly along both (their lengths differ, the fractions do not)
        let triangle = guides(TextWarpPreset::TriangleInverted, 50_000, 0);
        near(triangle.point(0.1616, 0.0), (113.12, 0.0), "triangle top");
        near(
            triangle.point(0.1616, 1.0),
            (113.12, 198.5),
            "triangle bottom",
        );
    }

    /// A long straight edge is cut into pieces before it is warped ([`warp_glyph_path`]): a bar as wide as the frame under `textWave1` comes out with its top edge ON the
    /// wave all the way along -- PowerPoint's single bold "I" is a wave-shaped band -- where four mapped corners gave a parallelogram. Its closing edge is cut like the rest.
    #[test]
    fn warp_glyph_path_cuts_a_long_edge_into_pieces_that_follow_the_guides() {
        let band = TextWarpBand {
            preset: TextWarpPreset::Wave1,
            adj: 12_500,
            band: 0,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let guides = WarpGuides::new(band, 700.0, 300.0);
        let bar = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 0.0),
                GlyphPathCommand::LineTo(10.0, 0.0),
                GlyphPathCommand::LineTo(10.0, 5.0),
                GlyphPathCommand::LineTo(0.0, 5.0),
                GlyphPathCommand::Close,
            ],
        };
        let line = WarpLineBox {
            left: 0.0,
            width: 10.0,
            top: 0.0,
            height: 5.0,
            frame_origin: (0.0, 0.0),
        };
        let warped = warp_glyph_path(&bar, &guides, line);
        let points: Vec<(f32, f32)> = warped
            .commands
            .iter()
            .filter_map(|cmd| match *cmd {
                GlyphPathCommand::MoveTo(x, y) | GlyphPathCommand::LineTo(x, y) => Some((x, y)),
                _ => None,
            })
            .collect();
        assert!(
            points.len() > 400,
            "four edges of 700, 225, 700 and 225 px in 4 px pieces: {}",
            points.len()
        );
        assert_eq!(warped.commands.last(), Some(&GlyphPathCommand::Close));
        // no piece is longer than the piece length (give or take the wave's own stretch of a piece, whose count is taken off the chord between the edge's two ends)
        for pair in points.windows(2) {
            let length = (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
            assert!(length <= WARP_PIECE_PX * 1.1, "{length}");
        }
        // every point of the top edge is on the wave's top path (37.5 px in at the ends, 1.4 px at the crest, 73.6 at the trough), never on a chord across it
        let top: Vec<(f32, f32)> = points.iter().copied().take_while(|p| p.0 < 699.9).collect();
        let highest = top.iter().fold(f32::INFINITY, |acc, p| acc.min(p.1));
        let lowest = top.iter().fold(f32::NEG_INFINITY, |acc, p| acc.max(p.1));
        assert!(
            (highest - 1.42).abs() < 0.3 && (lowest - 73.58).abs() < 0.3,
            "{highest} .. {lowest}"
        );
        // the closing edge (the bar's left side) was cut too: the last point before `Close` is the contour's start
        let last = points[points.len() - 1];
        assert!((last.0 - points[0].0).abs() < 1e-3 && (last.1 - points[0].1).abs() < 1e-3);
        // a curve is cut into sub-curves that end where the curve does
        let arc = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 5.0),
                GlyphPathCommand::QuadTo(5.0, -5.0, 10.0, 5.0),
                GlyphPathCommand::CurveTo(8.0, 5.0, 2.0, 5.0, 0.0, 5.0),
                GlyphPathCommand::Close,
            ],
        };
        let warped = warp_glyph_path(&arc, &guides, line);
        let quads = warped
            .commands
            .iter()
            .filter(|c| matches!(c, GlyphPathCommand::QuadTo(..)))
            .count();
        let cubics = warped
            .commands
            .iter()
            .filter(|c| matches!(c, GlyphPathCommand::CurveTo(..)))
            .count();
        assert!(
            quads > 100 && cubics > 100,
            "{quads} quadratic and {cubics} cubic pieces"
        );
        let end_of_quads = warped
            .commands
            .iter()
            .filter_map(|c| match *c {
                GlyphPathCommand::QuadTo(_, _, x, y) => Some((x, y)),
                _ => None,
            })
            .next_back()
            .expect("quads");
        let want = guides.point(1.0, 1.0);
        assert!(
            (end_of_quads.0 - want.0).abs() < 1e-2 && (end_of_quads.1 - want.1).abs() < 1e-2,
            "{end_of_quads:?} vs {want:?}"
        );
    }

    /// [`glyph_path_horizontal_ink`] is the outline's true left and right edges: a curve's extremum, not its control point.
    #[test]
    fn glyph_path_horizontal_ink_solves_the_curves_own_extremes() {
        let bulge = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(10.0, 0.0),
                GlyphPathCommand::QuadTo(30.0, 10.0, 10.0, 20.0),
                GlyphPathCommand::Close,
            ],
        };
        let (left, right) = glyph_path_horizontal_ink(&bulge).expect("ink");
        assert!(
            (left - 10.0).abs() < 1e-4 && (right - 20.0).abs() < 1e-4,
            "({left}, {right})"
        );
        assert_eq!(glyph_path_horizontal_ink(&GlyphPath::default()), None);
    }

    /// [`TinySkiaBackend::fill_glyph_path_gradient`] lays the gradient over the BOX it is handed, not over the glyph: a 10 px square a quarter of the way along a 40 px box
    /// takes the box's second quarter of a black | grey staircase, so it is grey on its right half only when the box says so.
    #[test]
    fn fill_glyph_path_gradient_shades_a_glyph_by_its_place_in_the_box() {
        let grey = Rgba8 {
            r: 144,
            g: 144,
            b: 144,
            a: 255,
        };
        let staircase = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 50_000,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 50_000,
                    color: grey,
                },
                GradientStop {
                    pos: 100_000,
                    color: grey,
                },
            ],
            angle_60000ths: 0,
            scaled: false,
        };
        let square = |x: f32| GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(x, 4.0),
                GlyphPathCommand::LineTo(x + 10.0, 4.0),
                GlyphPathCommand::LineTo(x + 10.0, 14.0),
                GlyphPathCommand::LineTo(x, 14.0),
                GlyphPathCommand::Close,
            ],
        };
        let whole_line = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_glyph_path_gradient(&square(5.0), &whole_line, &staircase, None);
        backend.fill_glyph_path_gradient(&square(15.0), &whole_line, &staircase, None);
        backend.fill_glyph_path_gradient(&square(25.0), &whole_line, &staircase, None);
        let buf = backend.end().expect("end ok");
        let at = |x: usize| buf.pixels[(9 * 40 + x) * 4];
        assert_eq!(at(8), 0, "the first square lies in the black half");
        assert_eq!(
            (at(17), at(23)),
            (0, 144),
            "the second straddles the box's middle: black, then grey"
        );
        assert_eq!(at(30), 144, "the third lies in the grey half");
        assert_eq!(at(2), 255, "nothing is painted outside a glyph");
    }

    /// A text reflection's alpha ramp, on the Treck title's own setting (`stA` 48%, `endA` 0.3%, `endPos` 55%) and on a two-sided one (80% -> 20% over 20..80%): the alpha is held
    /// outside the span, falls linearly inside it, and the end alpha is HELD past `endPos` (measured: a 50% `endA` stays at 50% to the end of the mirror image).
    #[test]
    fn a_reflection_ramp_holds_its_start_alpha_falls_linearly_and_holds_its_end_alpha() {
        let treck = ReflectionRamp {
            y_start: 100.0,
            y_end: 200.0,
            st_alpha: 0.48,
            st_pos: 0.0,
            end_alpha: 0.003,
            end_pos: 0.55,
        };
        assert!(
            (treck.alpha_at(90.0) - 0.48).abs() < 1e-6,
            "before the start the start alpha holds"
        );
        assert!((treck.alpha_at(100.0) - 0.48).abs() < 1e-6);
        assert!(
            (treck.alpha_at(127.5) - 0.2415).abs() < 1e-4,
            "halfway down the span the alpha is halfway"
        );
        assert!((treck.alpha_at(155.0) - 0.003).abs() < 1e-6);
        assert!(
            (treck.alpha_at(190.0) - 0.003).abs() < 1e-6,
            "past endPos the end alpha holds"
        );
        let two_sided = ReflectionRamp {
            y_start: 0.0,
            y_end: 100.0,
            st_alpha: 0.8,
            st_pos: 0.2,
            end_alpha: 0.2,
            end_pos: 0.8,
        };
        for (y, want) in [(10.0, 0.8), (50.0, 0.5), (90.0, 0.2)] {
            assert!((two_sided.alpha_at(y) - want).abs() < 1e-6, "y {y}: {want}");
        }
    }

    /// [`fill_glyph_path_reflected`] multiplies a glyph's coverage by the ramp's alpha at each row centre: a solid black 10 x 10 square on white, ramp 1 -> 0 down its own height, reads
    /// `255 (1 - alpha)` row by row; a blur spreads it past its edge where an unblurred one stops dead.
    #[test]
    fn fill_glyph_path_reflected_scales_a_solid_square_by_each_rows_ramp_alpha() {
        let square = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(2.0, 10.0),
                GlyphPathCommand::LineTo(12.0, 10.0),
                GlyphPathCommand::LineTo(12.0, 20.0),
                GlyphPathCommand::LineTo(2.0, 20.0),
                GlyphPathCommand::Close,
            ],
        };
        let ramp = ReflectionRamp {
            y_start: 10.0,
            y_end: 20.0,
            st_alpha: 1.0,
            st_pos: 0.0,
            end_alpha: 0.0,
            end_pos: 1.0,
        };
        let render = |sigma: f32| {
            let mut backend = TinySkiaBackend::default();
            backend.begin(16, 24, Rgba8::WHITE).expect("alloc ok");
            backend.fill_glyph_path_reflected(&square, Rgba8::BLACK, sigma, &ramp);
            backend.end().expect("end ok")
        };
        let sharp = render(0.0);
        let gray = |buf: &RgbaBuf, x: usize, y: usize| buf.pixels[(y * 16 + x) * 4];
        // row centres 10.5, 15.5, 19.5: alpha 0.95, 0.45, 0.05
        for (y, want) in [(10usize, 12.75f32), (15, 140.25), (19, 242.25)] {
            let got = f32::from(gray(&sharp, 6, y));
            assert!(
                (got - want).abs() <= 2.0,
                "row {y}: the ramp's alpha gives {want}, painted {got}"
            );
        }
        assert_eq!(
            gray(&sharp, 6, 9),
            255,
            "above the square nothing is painted"
        );
        assert_eq!(gray(&sharp, 6, 20), 255, "below it nothing is painted");
        assert_eq!(
            gray(&sharp, 13, 12),
            255,
            "an unblurred copy stops at the square's edge"
        );
        let blurred = render(2.0);
        assert!(
            gray(&blurred, 13, 12) < 255,
            "a blurred copy spreads past it"
        );
    }

    #[test]
    fn fill_glyph_path_with_no_commands_paints_nothing() {
        // The `glyph::glyph_path_at` "no outline" case (e.g. a space
        // character) produces an empty `GlyphPath` -- must be a real
        // no-op, not a panic or an accidental full-canvas fill.
        let mut backend = TinySkiaBackend::default();
        backend.begin(4, 4, Rgba8::WHITE).expect("alloc ok");
        backend.fill_glyph_path(&GlyphPath::default(), Rgba8::BLACK, None);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "an empty glyph path must leave the canvas untouched"
        );
    }

    /// [`RasterBackend::fill_glyph_path`]'s own `bold_stroke_width_px`
    /// parameter -- the faux-bold half of gap #2's painting slice
    /// (`docs/PROGRESS.md`'s "sixty-second run" detection-only entry):
    /// stroking the same outline on top of its own fill must paint
    /// strictly more ink than the fill alone, on the identical path.
    #[test]
    fn fill_glyph_path_with_a_bold_stroke_width_paints_strictly_more_ink_than_fill_alone() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(2.0, 18.0),
                GlyphPathCommand::LineTo(18.0, 18.0),
                GlyphPathCommand::LineTo(10.0, 2.0),
                GlyphPathCommand::Close,
            ],
        };
        let count_ink = |bold_width: Option<f32>| -> usize {
            let mut backend = TinySkiaBackend::default();
            backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
            backend.fill_glyph_path(&triangle, Rgba8::BLACK, bold_width);
            let buf = backend.end().expect("end ok");
            buf.pixels
                .chunks_exact(4)
                .filter(|p| *p != [255, 255, 255, 255])
                .count()
        };
        let plain = count_ink(None);
        let bold = count_ink(Some(3.0));
        assert!(
            plain > 0,
            "sanity: the fill-only triangle must paint some real ink"
        );
        assert!(
            bold > plain,
            "a bold stroke width must paint strictly more ink than fill alone: \
             plain={plain} bold={bold}"
        );
    }

    /// `bold_stroke_width_px <= 0.0` (the same defensive posture every
    /// other `width_px`-taking method in this module already documents)
    /// must be a no-op stroke, not a `tiny_skia::Stroke` panic on a
    /// degenerate width -- proven by exact pixel equality against the
    /// `None` case, not just "didn't panic".
    #[test]
    fn fill_glyph_path_with_a_non_positive_bold_width_paints_identically_to_none() {
        let triangle = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(2.0, 18.0),
                GlyphPathCommand::LineTo(18.0, 18.0),
                GlyphPathCommand::LineTo(10.0, 2.0),
                GlyphPathCommand::Close,
            ],
        };
        let render = |bold_width: Option<f32>| -> Vec<u8> {
            let mut backend = TinySkiaBackend::default();
            backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
            backend.fill_glyph_path(&triangle, Rgba8::BLACK, bold_width);
            backend.end().expect("end ok").pixels
        };
        assert_eq!(render(None), render(Some(0.0)));
        assert_eq!(render(None), render(Some(-1.0)));
    }

    #[test]
    fn fill_quad_image_maps_the_images_own_corners_onto_the_quads_corners() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // 2x2, one opaque color per corner: TL red, TR green, BL blue,
        // BR yellow -- the smallest image that can distinguish all four
        // corner mappings at once.
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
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
        // Sampled well inside each quadrant (not at the exact texel
        // center a bilinear filter would need for a byte-exact match) --
        // a qualitative "which channel dominates" check, the same
        // posture this file's own stroke-color test already takes for
        // anti-aliased/filtered paint.
        let tl = px(2, 2);
        let tr = px(37, 2);
        let bl = px(2, 37);
        let br = px(37, 37);
        assert!(
            tl[0] > tl[1] && tl[0] > tl[2],
            "top-left quadrant must be red-dominant (image's own top-left texel): {tl:?}"
        );
        assert!(
            tr[1] > tr[0] && tr[1] > tr[2],
            "top-right quadrant must be green-dominant: {tr:?}"
        );
        assert!(
            bl[2] > bl[0] && bl[2] > bl[1],
            "bottom-left quadrant must be blue-dominant: {bl:?}"
        );
        assert!(
            br[0] > br[2] && br[1] > br[2],
            "bottom-right quadrant must be yellow (red+green high, blue low): {br:?}"
        );
    }

    /// ECMA-376 `a:blipFill/a:tile` on a *shape* (not the slide
    /// background): the image must repeat at its own resolved period
    /// across the shape, not stretch once across it.
    ///
    /// Same 2x2 four-corner image and same 40x40 quad as
    /// [`fill_quad_image_maps_the_images_own_corners_onto_the_quads_corners`]
    /// directly above, with one difference: a `tile_px` of 10 device px
    /// (`10 * SUBPX_UNITS_PER_PX`). That makes the quad exactly four
    /// tiles across and four down, so the image's own red top-left texel
    /// must reappear at `(2, 2)`, `(12, 2)`, `(22, 2)`, `(32, 2)` and the
    /// corresponding rows — where the *stretched* render this test's
    /// sibling asserts has green, blue and yellow instead.
    ///
    /// `(22, 22)` is the single discriminating sample: stretched, it is
    /// deep in the image's own yellow bottom-right quadrant
    /// (blue-deficient, red+green high); tiled at a 10px period, it is
    /// tile `(2, 2)`'s own red top-left texel. No filtering choice can
    /// turn one into the other.
    #[test]
    fn fill_quad_image_repeats_the_image_when_the_paint_carries_a_tile_period() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: Some(ImageTilePx {
                w_subpx: 10 * SUBPX_UNITS_PER_PX,
                h_subpx: 10 * SUBPX_UNITS_PER_PX,
                tx_subpx: 0,
                ty_subpx: 0,
            }),
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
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
        for (tx, ty) in [(0u32, 0u32), (10, 0), (20, 20), (30, 30), (0, 30)] {
            let p = px(tx + 2, ty + 2);
            assert!(
                p[0] > p[1] && p[0] > p[2],
                "tile at ({tx},{ty}): its own red top-left texel must repeat here,                  not the single stretched image's other quadrants: {p:?}"
            );
        }
        // The negative control, spelled out: under a stretch this exact
        // pixel is yellow (see the sibling test's `br` assertion).
        let discriminating = px(22, 22);
        assert!(
            discriminating[2] < 128,
            "at a 10px tile period (22, 22) is a tile's own RED texel, so blue must              stay low; a stretched render puts the image's yellow bottom-right              quadrant here instead: {discriminating:?}"
        );
    }

    /// A `tile_px` whose period is degenerate must never reach the
    /// shader: [`tiled_image_transform`] returns `None` and the caller
    /// falls back to the ordinary stretch map, byte-for-byte identical to
    /// passing no tile at all. REL-REQ-5 -- a nonsense authored `sx`/`sy`
    /// is a real input, not a crash.
    #[test]
    fn a_degenerate_tile_period_falls_back_to_the_stretch_map() {
        let render = |tile: Option<ImageTilePx>| -> Vec<u8> {
            let mut backend = TinySkiaBackend::default();
            backend.begin(8, 8, Rgba8::WHITE).expect("alloc ok");
            let image = ImagePaint {
                width: 2,
                height: 2,
                premultiplied_rgba: vec![
                    255, 0, 0, 255, //
                    255, 255, 255, 255, //
                    255, 255, 255, 255, //
                    255, 255, 255, 255, //
                ],
                crop: ImageCrop::NONE,
                tile_px: tile,
            };
            let quad = QuadPath {
                corners: [(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)],
            };
            backend.fill_quad_image(&quad, &image);
            backend.end().expect("end ok").pixels
        };
        let zero = ImageTilePx {
            w_subpx: 0,
            h_subpx: 0,
            tx_subpx: 0,
            ty_subpx: 0,
        };
        assert_eq!(
            render(Some(zero)),
            render(None),
            "a zero device period must render byte-identically to no tile at all"
        );
    }

    /// [`image_filter_quality`]'s own contract, asserted directly on the
    /// returned `FilterQuality` rather than inferred from pixels: a
    /// magnifying image→device map gets `Bicubic`, a minifying one gets
    /// `Bilinear`, and `Nearest` is never returned (it lost to both on
    /// every measured fixture — see that function's own doc comment).
    ///
    /// The axis-length test is deliberately *squared* and per-axis, so
    /// this pins the three properties that are easy to regress: a
    /// mirrored (negative-determinant) map must classify by its true
    /// magnitude and not its sign; a rotation must not be mistaken for a
    /// minification; and an anisotropic map that magnifies on one axis
    /// while minifying on the other must take the safe `Bilinear` branch.
    #[test]
    fn image_filter_quality_picks_bicubic_only_when_the_map_magnifies_both_axes() {
        // Pure 2x magnification (lo_sd_n821567's own upscale case).
        assert_eq!(
            image_filter_quality(Transform::from_row(2.0, 0.0, 0.0, 2.0, 0.0, 0.0)),
            FilterQuality::Bicubic,
        );
        // Exactly 1:1 counts as magnifying (>= 1.0); tiny_skia itself then
        // downgrades a translate-only map to Nearest anyway.
        assert_eq!(
            image_filter_quality(Transform::from_row(1.0, 0.0, 0.0, 1.0, 7.0, 9.0)),
            FilterQuality::Bicubic,
        );
        // Pure minification (oxpt_PB001-Input2 / lo_sd_tdf134174 case).
        assert_eq!(
            image_filter_quality(Transform::from_row(0.44, 0.0, 0.0, 0.44, 0.0, 0.0)),
            FilterQuality::Bilinear,
        );
        // Mirrored 0.5x: negative sx, but the axis is still half-length,
        // so it must minify-classify (lo_sd_mirrored-graphic).
        assert_eq!(
            image_filter_quality(Transform::from_row(-0.5, 0.0, 0.0, 0.5, 0.0, 0.0)),
            FilterQuality::Bilinear,
        );
        // Mirrored 2x: negative sx, full-length axes -> still magnifying.
        assert_eq!(
            image_filter_quality(Transform::from_row(-2.0, 0.0, 0.0, 2.0, 0.0, 0.0)),
            FilterQuality::Bicubic,
        );
        // 90-degree rotation at 1:1 — both axes are still unit length, so
        // the squared-length test must not read the zeroed sx/sy as a
        // collapse to nothing.
        assert_eq!(
            image_filter_quality(Transform::from_row(0.0, 1.0, -1.0, 0.0, 0.0, 0.0)),
            FilterQuality::Bicubic,
        );
        // Anisotropic: magnifies in x, minifies in y -> Bilinear.
        assert_eq!(
            image_filter_quality(Transform::from_row(4.0, 0.0, 0.0, 0.25, 0.0, 0.0)),
            FilterQuality::Bilinear,
        );
    }

    /// The end-to-end proof that `Bicubic` genuinely reaches `tiny_skia`
    /// on a magnifying paint, not just that [`image_filter_quality`]
    /// returns the enum: **ringing**. A Mitchell kernel has negative
    /// lobes, so magnifying a step edge overshoots past both plateau
    /// values; a 2-tap tent is a convex combination of its two taps and
    /// therefore can *never* leave the `[64, 192]` interval this image's
    /// own texels span, and `Nearest` only ever reproduces one of them.
    /// So a single pixel outside that interval is reachable under
    /// `Bicubic` alone.
    ///
    /// Proven load-bearing by sabotage-then-revert: forcing
    /// `image_filter_quality` to return `FilterQuality::Bilinear`
    /// unconditionally makes this exact assertion fail (the scan finds no
    /// out-of-range pixel at all) while leaving the minifying companion
    /// test below green.
    #[test]
    fn a_magnifying_image_paint_rings_past_its_own_texel_range_proving_bicubic_is_live() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(64, 8, Rgba8::WHITE).expect("alloc ok");
        // 4x1 gray step: 64, 64, 192, 192. Gray keeps every channel
        // identical so the scan below is channel-agnostic, and staying
        // well inside [0, 255] means tiny_skia's own Clamp0/ClampA stages
        // cannot hide the overshoot the way a 0-or-255 plateau would.
        let image = ImagePaint {
            width: 4,
            height: 1,
            premultiplied_rgba: vec![
                64, 64, 64, 255, //
                64, 64, 64, 255, //
                192, 192, 192, 255, //
                192, 192, 192, 255, //
            ],
            crop: ImageCrop {
                l_pct1000: 0,
                t_pct1000: 0,
                r_pct1000: 0,
                b_pct1000: 0,
                grayscale: false,
                tile: None,
                alpha_pct1000: 100_000,
            },
            tile_px: None,
        };
        // 4 -> 64 px wide: a 16x magnification, unambiguously Bicubic.
        let quad = QuadPath {
            corners: [(0.0, 0.0), (64.0, 0.0), (64.0, 8.0), (0.0, 8.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        let row = 4u32;
        let mut undershoot = None;
        let mut overshoot = None;
        for x in 0..64u32 {
            let i = ((row * buf.width + x) * 4) as usize;
            let v = buf.pixels[i];
            if v < 64 {
                undershoot = Some((x, v));
            }
            if v > 192 {
                overshoot = Some((x, v));
            }
        }
        assert!(
            undershoot.is_some() && overshoot.is_some(),
            "a magnified step edge must ring past [64, 192] under the Mitchell \
             kernel -- got undershoot {undershoot:?}, overshoot {overshoot:?}; \
             neither is reachable under Bilinear or Nearest, so their absence \
             means Bicubic never reached tiny_skia",
        );
    }

    /// The companion negative control: the *same* step image **minified**
    /// must not ring, because [`image_filter_quality`] hands tiny_skia
    /// `Bilinear` there. This is what pins the split as a split rather
    /// than letting a future "just always use Bicubic" edit pass — that
    /// edit was measured to be slightly *worse* than Bilinear on every
    /// minifying fixture in this workspace's PowerPoint-diff corpus.
    #[test]
    fn a_minifying_image_paint_stays_inside_its_own_texel_range_proving_bilinear_is_live() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(16, 8, Rgba8::WHITE).expect("alloc ok");
        // 64x1 gray step (32 texels of 64, then 32 of 192), painted into
        // a 16px-wide quad: a 0.25x minification.
        let mut premultiplied_rgba = Vec::with_capacity(64 * 4);
        for x in 0..64u32 {
            let v = if x < 32 { 64u8 } else { 192u8 };
            premultiplied_rgba.extend_from_slice(&[v, v, v, 255]);
        }
        let image = ImagePaint {
            width: 64,
            height: 1,
            premultiplied_rgba,
            crop: ImageCrop {
                l_pct1000: 0,
                t_pct1000: 0,
                r_pct1000: 0,
                b_pct1000: 0,
                grayscale: false,
                tile: None,
                alpha_pct1000: 100_000,
            },
            tile_px: None,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (16.0, 0.0), (16.0, 8.0), (0.0, 8.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        let row = 4u32;
        for x in 0..16u32 {
            let i = ((row * buf.width + x) * 4) as usize;
            let v = buf.pixels[i];
            assert!(
                (64..=192).contains(&v),
                "minified paint must not ring outside [64, 192] (Bilinear is a \
                 convex blend of its two taps); pixel x={x} was {v}",
            );
        }
    }

    /// The discriminating property for `a:srcRect` cropping
    /// ([`ImagePaint::crop`]/[`cropped_image_transform`]): a crop that
    /// keeps only the top-left quadrant (`r`/`b` each 50%) must paint the
    /// *entire* target quad red-dominant -- if the crop math silently did
    /// nothing (the pre-this-feature behavior), the same quad would show
    /// all four colors in their own quadrant, exactly like
    /// [`fill_quad_image_maps_the_images_own_corners_onto_the_quads_corners`]'s
    /// own uncropped case one test up. Proven load-bearing by sabotage-
    /// then-revert: temporarily forcing `image_pattern_paint` back to the
    /// uncropped `quad_image_transform` call makes this exact test fail
    /// (green/blue/yellow reappear in their own quadrants) while leaving
    /// every other image test green.
    #[test]
    fn fill_quad_image_respects_an_a_src_rect_crop_to_one_quadrant() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // Same 2x2 corner-per-color image as the uncropped test (TL red,
        // TR green, BL blue, BR yellow), cropped to keep only its own
        // top-left texel: r/b each 50% (ST_Percentage Pct1000).
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],
            crop: ImageCrop {
                l_pct1000: 0,
                t_pct1000: 0,
                r_pct1000: 50_000,
                b_pct1000: 50_000,
                grayscale: false,
                tile: None,
                alpha_pct1000: 100_000,
            },
            tile_px: None,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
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
        for &(x, y, label) in &[
            (2u32, 2u32, "top-left"),
            (37, 2, "top-right"),
            (2, 37, "bottom-left"),
            (37, 37, "bottom-right"),
        ] {
            let p = px(x, y);
            assert!(
                p[0] > p[1] && p[0] > p[2],
                "{label} quadrant must be red-dominant under a top-left-only crop, got {p:?}"
            );
        }
    }

    /// Decal semantics for an *out-of-bounds* `a:srcRect` window
    /// (RN-REQ-16 fidelity, diagnosed against a real PowerPoint export):
    /// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx` slide1
    /// "Picture 7" authors `<a:srcRect t="52941" b="-17647"/>` -- the
    /// negative `b` stretches the crop window 17.647% *past* the source
    /// image's own bottom edge, and PowerPoint leaves that overhang
    /// region **unpainted** (the blue rectangle shape behind the picture
    /// shows through), while Xenon's `SpreadMode::Pad` pattern clamp
    /// repeated the source's bottom row across it (white, covering the
    /// shape behind -- ~9,600 diff px measured on that fixture from this
    /// alone; the in-bounds rows matched essentially pixel-perfectly).
    ///
    /// This test is that fixture reduced to its smallest discriminating
    /// shape: a 2x2 image with *distinct rows* (top red, bottom green),
    /// `b = -100%` (window = 2x the image's own height, entire bottom
    /// half overhang), filled onto a 40x40 quad over a white canvas. The
    /// image's real content must map onto the quad's top half (red then
    /// green -- same in-bounds mapping as ever), and the overhang bottom
    /// half must stay *white* (unpainted -- decal). Pre-fix, Pad clamping
    /// painted the whole bottom half with the repeated green bottom row,
    /// which is exactly what the white assertions catch.
    #[test]
    fn fill_quad_image_leaves_a_negative_crops_out_of_bounds_overhang_unpainted() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // 2x2, one opaque color per ROW: top row red, bottom row green --
        // the smallest image whose rows are distinguishable, so the
        // in-bounds mapping and the overhang are independently checkable.
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 255, 0, 255, //
            ],
            crop: ImageCrop {
                l_pct1000: 0,
                t_pct1000: 0,
                r_pct1000: 0,
                b_pct1000: -100_000, // window extends 100% past the bottom edge
                grayscale: false,
                tile: None,
                alpha_pct1000: 100_000,
            },
            tile_px: None,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        backend.fill_quad_image(&quad, &image);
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
        // In-bounds content: the real 2 image rows land on canvas rows
        // 0..20 (the window's top half), red over green.
        let top = px(20, 4);
        assert!(
            top[0] > top[1] && top[0] > top[2],
            "in-bounds top of the window must still paint the image's own red \
             top row: {top:?}"
        );
        let mid = px(20, 15);
        assert!(
            mid[1] > mid[0] && mid[1] > mid[2],
            "in-bounds bottom of the image must still paint its own green \
             bottom row: {mid:?}"
        );
        // The overhang (canvas rows 20..40 sample past the source's own
        // bottom edge): decal semantics, nothing painted, canvas stays
        // white -- NOT the Pad-clamped repeat of the green bottom row.
        let over = px(20, 30);
        assert!(
            over[0] > 200 && over[1] > 200 && over[2] > 200,
            "the out-of-bounds overhang must stay white/unpainted (decal), \
             not the Pad-repeated bottom row: {over:?}"
        );
        for y in 21..40u32 {
            for x in 0..40u32 {
                assert_eq!(
                    px(x, y),
                    [255, 255, 255, 255],
                    "overhang pixel ({x}, {y}) must stay exactly white -- the \
                     out-of-bounds region of a negative crop is never painted"
                );
            }
        }
    }

    /// The other side of the same feature: a crop rectangle that collapses
    /// to zero width or height (adversarial or authored `l`/`r`, or `t`/
    /// `b`, summing to `>=100%`) must paint nothing at all, never panic
    /// (REL-REQ-5) -- the same "degenerate input, `None`, no fabricated
    /// fallback rect" posture [`cropped_image_transform`]'s own doc
    /// comment states.
    #[test]
    fn fill_quad_image_paints_nothing_for_a_fully_degenerate_crop() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
            ],
            crop: ImageCrop {
                l_pct1000: 60_000,
                t_pct1000: 0,
                r_pct1000: 60_000, // l + r > 100% => negative/zero width
                b_pct1000: 0,
                grayscale: false,
                tile: None,
                alpha_pct1000: 100_000,
            },
            tile_px: None,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        };
        backend.fill_quad_image(&quad, &image);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "a degenerate (>=100% combined) crop must paint nothing, canvas must stay white"
        );
    }

    /// The discriminating property for `fill_quad_image` under rotation
    /// -- mirroring [`fill_quad_ellipse_uses_the_quads_own_basis_not_its_aabb`]'s
    /// own posture for the ellipse case: `quad_image_transform` claims to
    /// map onto a quad's *true* (possibly rotated) parallelogram, not
    /// just its axis-aligned bounding box, but every other
    /// `fill_quad_image` test up to this point only ever used
    /// axis-aligned corners, which cannot distinguish a correct
    /// general-parallelogram transform from a buggy one that silently
    /// only handles the axis-aligned case (e.g. a sign error in the
    /// shear terms that happens to cancel out at 0 degrees). This test
    /// uses a diamond (a square rotated 45 degrees) and checks two
    /// independent properties: (1) each of the image's own four corners
    /// lands at the *correct* rotated vertex, not swapped/mirrored; (2)
    /// the bounding box's own corner (well outside the diamond) stays
    /// unpainted, proving the image is clipped to the true rotated
    /// parallelogram, not painted across its AABB.
    #[test]
    fn fill_quad_image_maps_correctly_onto_a_rotated_quad_not_just_its_aabb() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        // Same 2x2 corner-per-color image as the axis-aligned test.
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                0, 255, 0, 255, //
                0, 0, 255, 255, //
                255, 255, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        // A diamond: corners in [top-vertex, right-vertex, bottom-vertex,
        // left-vertex] order -- the same [TL, TR, BR, BL] perimeter-order
        // convention `QuadPath` always uses (confirmed against
        // `quad_ellipse_transform`'s own destructuring), just applied to
        // a rotated shape instead of an axis-aligned rectangle. So the
        // image's own TL(red)/TR(green)/BR(yellow)/BL(blue) corners must
        // land at the top/right/bottom/left vertices respectively.
        let diamond = QuadPath {
            corners: [(10.0, 0.0), (20.0, 10.0), (10.0, 20.0), (0.0, 10.0)],
        };
        backend.fill_quad_image(&diamond, &image);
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
            "the bounding box's own corner, well outside the diamond, must stay \
             unpainted -- the image is clipped to the true rotated quad, not \
             painted across its AABB"
        );
        let top = px(10, 2);
        let right = px(17, 10);
        let bottom = px(10, 17);
        let left = px(3, 10);
        assert!(
            top[0] > top[1] && top[0] > top[2],
            "near the top vertex (image's own top-left corner) must be \
             red-dominant: {top:?}"
        );
        assert!(
            right[1] > right[0] && right[1] > right[2],
            "near the right vertex (image's own top-right corner) must be \
             green-dominant: {right:?}"
        );
        assert!(
            bottom[0] > bottom[2] && bottom[1] > bottom[2],
            "near the bottom vertex (image's own bottom-right corner) must be \
             yellow: {bottom:?}"
        );
        assert!(
            left[2] > left[0] && left[2] > left[1],
            "near the left vertex (image's own bottom-left corner) must be \
             blue-dominant: {left:?}"
        );
    }

    #[test]
    fn fill_quad_image_with_a_zero_sized_image_paints_nothing() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(4, 4, Rgba8::WHITE).expect("alloc ok");
        let degenerate = ImagePaint {
            width: 0,
            height: 0,
            premultiplied_rgba: vec![],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        let quad = QuadPath {
            corners: [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)],
        };
        backend.fill_quad_image(&quad, &degenerate);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "a degenerate zero-sized image must be a real no-op, not a panic \
             or a division-by-zero-driven garbage fill"
        );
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

    /// End-to-end pixel proof of the confirmed hairline-dilution bug's
    /// fix, real-PowerPoint-COM-automation root-caused against
    /// `Test_Examples/pptx/poi_shapes.pptx`'s "Straight Connector 5" (a
    /// `p:cxnSp` `prstGeom prst="line"` with `cy="0"` — a horizontal
    /// line, which `xenon_layout::scene::ResolvedShape::device_corners`
    /// represents as a fully collapsed zero-height box, exactly mirrored
    /// here by a `QuadPath` whose all-four corners share one `y`):
    /// PowerPoint itself paints this as one crisp, fully-opaque device-
    /// pixel row; before this fix, tiny-skia's unconditional
    /// analytic-coverage AA split a centerline sitting exactly on an
    /// integer pixel-row boundary across the two neighboring rows at
    /// ~50% coverage each (diluted gray, neither row fully painted) —
    /// this test failed for exactly that reason before [`snap_hairline_
    /// quad`] existed (`assert_eq!` on row 5: left `[128, 128, 128,
    /// 255]`ish, right `[0, 0, 0, 255]`), confirmed red-then-green by
    /// temporarily reverting `stroke_quad`'s call site back to painting
    /// `quad` directly instead of `&snap_hairline_quad(quad, width_px)`.
    #[test]
    fn stroke_quad_snaps_a_hairline_horizontal_connector_line_to_a_crisp_single_row() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        // The degenerate "line" shape's own quad shape (all 4 corners
        // share `y = 5.0`, exactly on the row-4/row-5 pixel boundary) —
        // [`xenon_raster::scene::build_scene_with_kinds_and_scale`]'s own
        // reordered-perimeter-order output for a real `cy="0"` connector.
        let line = QuadPath {
            corners: [(2.0, 5.0), (8.0, 5.0), (8.0, 5.0), (2.0, 5.0)],
        };
        backend.stroke_quad(&line, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for x in 4..7 {
            assert_eq!(
                px(&buf, x, 5),
                [0, 0, 0, 255],
                "row 5 (the pixel row the snapped centerline now falls \
                 fully inside) must be crisp, fully-opaque black at x={x}"
            );
            assert_eq!(
                px(&buf, x, 4),
                [255, 255, 255, 255],
                "row 4 must stay completely untouched, not diluted gray, \
                 at x={x}"
            );
            assert_eq!(
                px(&buf, x, 6),
                [255, 255, 255, 255],
                "row 6 must stay completely untouched at x={x}"
            );
        }
    }

    /// [`stroke_quad_snaps_a_hairline_horizontal_connector_line_to_a_
    /// crisp_single_row`]'s vertical sibling — root-caused against the
    /// same fixture's "Straight Arrow Connector 7" (`prstGeom
    /// prst="straightConnector1"`, `cx="0"`, `flipV="1"`): a vertical
    /// line whose centerline sits exactly on an integer pixel-*column*
    /// boundary must snap to one crisp, fully-opaque column instead of
    /// diluting across two.
    #[test]
    fn stroke_quad_snaps_a_hairline_vertical_connector_line_to_a_crisp_single_column() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let line = QuadPath {
            corners: [(5.0, 2.0), (5.0, 2.0), (5.0, 8.0), (5.0, 8.0)],
        };
        backend.stroke_quad(&line, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for y in 4..7 {
            assert_eq!(
                px(&buf, 5, y),
                [0, 0, 0, 255],
                "column 5 must be crisp, fully-opaque black at y={y}"
            );
            assert_eq!(
                px(&buf, 4, y),
                [255, 255, 255, 255],
                "column 4 must stay completely untouched at y={y}"
            );
            assert_eq!(
                px(&buf, 6, y),
                [255, 255, 255, 255],
                "column 6 must stay completely untouched at y={y}"
            );
        }
    }

    /// [`StrokeStyle::subpixel_position`]'s own core case, and the exact
    /// behaviour real PowerPoint shows for a **table grid line** (as
    /// opposed to the shape outline the two tests above pin): the same
    /// boundary-hugging vertical hairline, painted with the flag set,
    /// must *not* snap — it must split its coverage evenly across the
    /// two columns it straddles.
    ///
    /// Transcribed from the real measurement this run was built on: in a
    /// PowerPoint 16.0 export of `Test_Examples/pptx/
    /// lo_oox_table-shadow.pptx` slide 1 the table's centre divider sits
    /// at exactly 640.000 device px and paints `(127,127,127)` in *both*
    /// x=639 and x=640. `~127` is also the value that proves the
    /// collapsed quad is stroked exactly **once** ([`quad_stroke_path`]):
    /// two passes at 50% coverage would composite to 75% (`~64`), which
    /// is what this same fixture rendered before that fix.
    #[test]
    fn stroke_quad_with_subpixel_position_splits_a_boundary_hairline_evenly_across_both_columns() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let line = QuadPath {
            corners: [(5.0, 2.0), (5.0, 2.0), (5.0, 8.0), (5.0, 8.0)],
        };
        let style = StrokeStyle {
            subpixel_position: true,
            ..StrokeStyle::default()
        };
        backend.stroke_quad(&line, Rgba8::BLACK, 1.0, style);
        let buf = backend.end().expect("end ok");
        for y in 4..7 {
            for x in [4u32, 5] {
                let v = i32::from(px(&buf, x, y)[0]);
                assert!(
                    (v - 127).abs() <= 2,
                    "column {x} at y={y} must carry half the stroke's own \
                     coverage (~127, PowerPoint's own value), got {v}; \
                     ~64 would mean the collapsed quad was stroked twice, \
                     0 or 255 that it was snapped onto the pixel grid"
                );
            }
        }
    }

    /// The same flag on a genuinely *fractional* centreline — the case
    /// integer device coordinates cannot express at all, and the reason
    /// `xenon_layout::math::emu_to_subpx_scaled` exists. The same real
    /// fixture's left table edge sits at 213.333 px and PowerPoint paints
    /// x=212 `(223,223,223)` / x=213 `(32,32,32)`. A 1px stroke centred
    /// on `5.333` covers `[4.833, 5.833]` exactly, 16.7% of column 4 and
    /// 83.3% of column 5 (~212 and ~43, the engine's first model); a
    /// vertical table line's edges go UP to the next eighth of a pixel
    /// (`table_line_snap`), `[4.875, 5.875]`, 12.5% and 87.5%: 223 and
    /// 32, PowerPoint's own pixels, and nowhere near the crisp single
    /// column snapping would give.
    #[test]
    fn stroke_quad_with_subpixel_position_keeps_a_fractional_centreline() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let x = 5.0 + 1.0 / 3.0;
        let line = QuadPath {
            corners: [(x, 2.0), (x, 2.0), (x, 8.0), (x, 8.0)],
        };
        let style = StrokeStyle {
            subpixel_position: true,
            ..StrokeStyle::default()
        };
        backend.stroke_quad(&line, Rgba8::BLACK, 1.0, style);
        let buf = backend.end().expect("end ok");
        for y in 4..7 {
            let light = i32::from(px(&buf, 4, y)[0]);
            let dark = i32::from(px(&buf, 5, y)[0]);
            assert!(
                (light - 223).abs() <= 2,
                "column 4 takes the smaller (12.5%) share at y={y}: \
                 expected ~223, got {light}"
            );
            assert!(
                (dark - 32).abs() <= 2,
                "column 5 takes the larger (87.5%) share at y={y}: \
                 expected ~32, got {dark}"
            );
        }
    }

    /// [`quad_stroke_path`]'s own reason to exist, isolated from the
    /// subpixel flag: a collapsed (zero-height) quad still has four
    /// corners, so the closed path [`quad_path`] builds walks its single
    /// segment out and back. With a **semi-transparent** stroke that
    /// double pass is visible even when snapped — `alpha = 128` over
    /// white composites to ~127 once, but to ~64 twice.
    #[test]
    fn stroke_quad_paints_a_collapsed_line_once_not_twice() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(10, 10, Rgba8::WHITE).expect("alloc ok");
        let line = QuadPath {
            corners: [(2.0, 5.0), (8.0, 5.0), (8.0, 5.0), (2.0, 5.0)],
        };
        let half_black = Rgba8 {
            r: 0,
            g: 0,
            b: 0,
            a: 128,
        };
        backend.stroke_quad(&line, half_black, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for x in 4..7 {
            let v = i32::from(px(&buf, x, 5)[0]);
            assert!(
                (v - 127).abs() <= 2,
                "row 5 at x={x} must show one 50%-alpha pass (~127), not \
                 two (~64); got {v}"
            );
        }
    }

    /// The discriminating property that proves dashing is genuinely
    /// applied to the painted pixels, not just carried as unused
    /// metadata: `stroke_quad`'s top edge (`quad.corners[0]` ->
    /// `corners[1]`, a straight horizontal run — the same edge
    /// [`quad_path`] draws first, so the dash phase starts exactly at
    /// `corners[0]`) with `DashPattern::Dash` (4-on/3-on multiples,
    /// `width_px = 2.0` -> 8px-on/6px-off device pattern) must leave a
    /// real gap partway along that edge where a solid stroke of the same
    /// width would paint continuously — checked by comparing the same
    /// sample point under `DashPattern::Solid` (painted) against
    /// `DashPattern::Dash` (unpainted at that same point, which the
    /// solid case proves *would* have been painted if dashing weren't
    /// real).
    #[test]
    fn stroke_quad_dash_leaves_a_real_gap_a_solid_stroke_would_have_painted() {
        let quad = QuadPath {
            corners: [(2.0, 10.0), (38.0, 10.0), (38.0, 38.0), (2.0, 38.0)],
        };
        // Offset 12 along the top edge from corners[0] (x = 2.0 + 12.0 =
        // 14.0) sits inside the dash pattern's first "off" run (8px on,
        // then off for x in [10.0, 16.0) relative to the path start at
        // x=2.0) but well inside the shape's own solid-stroke footprint.
        let sample_x = 14u32;
        let sample_y = 10u32;
        let px = |buf: &RgbaBuf, x: u32, y: u32| -> [u8; 4] {
            let i = ((y * buf.width + x) * 4) as usize;
            [
                buf.pixels[i],
                buf.pixels[i + 1],
                buf.pixels[i + 2],
                buf.pixels[i + 3],
            ]
        };

        let mut solid_backend = TinySkiaBackend::default();
        solid_backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        solid_backend.stroke_quad(
            &quad,
            Rgba8::BLACK,
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Solid,
                subpixel_position: false,
            },
        );
        let solid_buf = solid_backend.end().expect("end ok");
        assert_ne!(
            px(&solid_buf, sample_x, sample_y),
            [255, 255, 255, 255],
            "sanity check: a solid stroke paints this sample point"
        );

        let mut dash_backend = TinySkiaBackend::default();
        dash_backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        dash_backend.stroke_quad(
            &quad,
            Rgba8::BLACK,
            2.0,
            StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Dash,
                subpixel_position: false,
            },
        );
        let dash_buf = dash_backend.end().expect("end ok");
        assert_eq!(
            px(&dash_buf, sample_x, sample_y),
            [255, 255, 255, 255],
            "the same sample point must be a real gap under Dash, not painted"
        );
    }

    fn px(buf: &RgbaBuf, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * buf.width + x) * 4) as usize;
        [
            buf.pixels[i],
            buf.pixels[i + 1],
            buf.pixels[i + 2],
            buf.pixels[i + 3],
        ]
    }

    /// A one-colour fade, `a0` to `a1`, white, at `angle_60000ths`.
    fn white_fade(a0: u8, a1: u8, angle_60000ths: i64) -> LinearGradient {
        let white = |a| Rgba8 {
            r: 255,
            g: 255,
            b: 255,
            a,
        };
        LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: white(a0),
                },
                GradientStop {
                    pos: 100_000,
                    color: white(a1),
                },
            ],
            angle_60000ths,
            scaled: false,
        }
    }

    /// PowerPoint's fade, from `gen_alpha_ramp_decks.py`'s export: a 256 px white ramp from clear to opaque over black, left to right, gives the pixel
    /// at `left` alpha 1 (not 0), counts up one level a pixel, repeats level 127 once (at `left + 126` and `+ 127`) and reaches 255 on the last pixel.
    #[test]
    fn a_white_fade_to_the_right_over_black_truncates_its_alpha_like_powerpoint() {
        let quad = QuadPath {
            corners: [(100.0, 0.0), (356.0, 0.0), (356.0, 10.0), (100.0, 10.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(400, 10, Rgba8::BLACK).expect("alloc ok");
        backend.fill_quad_gradient(&quad, &white_fade(0, 255, 0));
        let buf = backend.end().expect("end ok");
        assert_eq!(px(&buf, 99, 5)[0], 0, "outside the shape");
        for (x, want) in [
            (100, 1),
            (101, 2),
            (150, 51),
            (226, 127),
            (227, 127),
            (228, 128),
            (354, 254),
            (355, 255),
        ] {
            assert_eq!(px(&buf, x, 5)[0], want, "column {x}");
        }
    }

    /// The same ramp to the left: the first pixel is 254, the last 0, and the sample sits at the pixel's centre (no one-pixel lead as to the right).
    #[test]
    fn a_white_fade_to_the_left_over_black_samples_at_the_pixel_centre() {
        let quad = QuadPath {
            corners: [(300.0, 0.0), (556.0, 0.0), (556.0, 10.0), (300.0, 10.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(600, 10, Rgba8::BLACK).expect("alloc ok");
        backend.fill_quad_gradient(&quad, &white_fade(0, 255, 10_800_000));
        let buf = backend.end().expect("end ok");
        for (x, want) in [(300, 254), (400, 154), (554, 1), (555, 0)] {
            assert_eq!(px(&buf, x, 5)[0], want, "column {x}");
        }
    }

    /// Down leads by a pixel like right, up samples the centre like left (`gen_alpha_ramp_decks.py` slide 4).
    #[test]
    fn a_white_fade_downwards_leads_by_a_pixel_and_upwards_does_not() {
        let quad = QuadPath {
            corners: [(0.0, 50.0), (20.0, 50.0), (20.0, 306.0), (0.0, 306.0)],
        };
        let mut down = TinySkiaBackend::default();
        down.begin(20, 320, Rgba8::BLACK).expect("alloc ok");
        down.fill_quad_gradient(&quad, &white_fade(0, 255, 5_400_000));
        let down = down.end().expect("end ok");
        assert_eq!((px(&down, 10, 50)[0], px(&down, 10, 305)[0]), (1, 255));
        let mut up = TinySkiaBackend::default();
        up.begin(20, 320, Rgba8::BLACK).expect("alloc ok");
        up.fill_quad_gradient(&quad, &white_fade(0, 255, 16_200_000));
        let up = up.end().expect("end ok");
        assert_eq!((px(&up, 10, 50)[0], px(&up, 10, 305)[0]), (254, 0));
    }

    /// A shallow ramp is rounded at the pixel's centre, not truncated: PowerPoint's 1,024 px ramps from 79% to 100% and from 100% to 79% sit on the exact
    /// line (its mean minus the centre-rounded mean -0.004 of a level, where truncating with the lead would be 0.44 to 0.55 low). The exact mean of 201 to
    /// 255 across 1,024 pixels is 228.0.
    #[test]
    fn a_shallow_white_fade_is_rounded_at_the_centre_not_truncated() {
        let quad = QuadPath {
            corners: [(100.0, 0.0), (1124.0, 0.0), (1124.0, 4.0), (100.0, 4.0)],
        };
        for angle in [0, 10_800_000] {
            let mut backend = TinySkiaBackend::default();
            backend.begin(1200, 4, Rgba8::BLACK).expect("alloc ok");
            backend.fill_quad_gradient(&quad, &white_fade(201, 255, angle));
            let buf = backend.end().expect("end ok");
            let sum: u32 = (100..1124).map(|x| u32::from(px(&buf, x, 2)[0])).sum();
            let mean = f64::from(sum) / 1024.0;
            assert!(
                (mean - 228.0).abs() < 0.1,
                "angle {angle}: the shallow ramp's mean is {mean:.3}, the exact line's 228.0 (truncating would give about 227.5)"
            );
        }
    }

    /// Only the fade PowerPoint was measured on takes the strip: a gradient whose colour changes, a diagonal one, one on a rotated shape and one whose
    /// alpha does not change all stay on `tiny_skia`'s shader.
    #[test]
    fn only_an_axis_aligned_one_colour_fade_takes_the_strip() {
        let rect = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)],
        };
        let is_ramp = |quad: &QuadPath, g: &LinearGradient| {
            matches!(
                linear_gradient_shading(quad, g),
                Some(LinearShading::Ramp(_))
            )
        };
        assert!(is_ramp(&rect, &white_fade(0, 255, 0)));
        let mut colour_change = white_fade(0, 255, 0);
        colour_change.stops[1].color.r = 0;
        assert!(!is_ramp(&rect, &colour_change));
        assert!(!is_ramp(&rect, &white_fade(0, 255, 2_700_000)));
        assert!(!is_ramp(&rect, &white_fade(255, 255, 0)));
        let rotated = QuadPath {
            corners: [(0.0, 0.0), (40.0, 10.0), (35.0, 30.0), (-5.0, 20.0)],
        };
        assert!(!is_ramp(&rotated, &white_fade(0, 255, 0)));
    }

    /// Strokes `quad` (a collapsed box, i.e. a line) black on white with [`StrokeStyle::subpixel_position`] and returns the page.
    fn table_line_page(quad: &QuadPath, width_px: f32, w: u32, h: u32) -> RgbaBuf {
        let mut backend = TinySkiaBackend::default();
        backend.begin(w, h, Rgba8::WHITE).expect("alloc ok");
        let style = StrokeStyle {
            subpixel_position: true,
            ..StrokeStyle::default()
        };
        backend.stroke_quad(quad, Rgba8::BLACK, width_px, style);
        backend.end().expect("end ok")
    }

    /// `|got - want| <= 1` on a channel value.
    fn near(got: u8, want: u8) -> bool {
        got.abs_diff(want) <= 1
    }

    /// PowerPoint's table lines, from `gen_table_line_decks.py`'s export (`report_table_borders.py`): a horizontal line's two edges each go UP to the next
    /// quarter pixel, and a line under 1.5 px is drawn exactly 1 px. `poi_present1`'s top border (1 pt, centre 146.667) covers 0.25 of row 147 (the
    /// engine's was 0.33); a 2 pt line (2.667 px) centred at 20.0 spans 18.75 to 21.5.
    #[test]
    fn a_horizontal_table_line_has_both_edges_ceiled_to_a_quarter_pixel() {
        // 1 pt = 1.333 px at y = 146.667: drawn 1 px wide on [146.25, 147.25]
        let thin = QuadPath {
            corners: [
                (10.0, 146.666_67),
                (50.0, 146.666_67),
                (50.0, 146.666_67),
                (10.0, 146.666_67),
            ],
        };
        let page = table_line_page(&thin, 1.333_33, 60, 200);
        assert!(near(px(&page, 30, 145)[0], 255), "row 145 untouched");
        assert!(
            near(px(&page, 30, 146)[0], 64),
            "row 146 is 0.75 covered, got {:?}",
            px(&page, 30, 146)
        );
        assert!(
            near(px(&page, 30, 147)[0], 191),
            "row 147 is 0.25 covered, got {:?}",
            px(&page, 30, 147)
        );
        assert!(near(px(&page, 30, 148)[0], 255), "row 148 untouched");
        // 2 pt = 2.667 px centred on 20.0: [18.667, 21.333] -> [18.75, 21.5]
        let thick = QuadPath {
            corners: [(10.0, 20.0), (50.0, 20.0), (50.0, 20.0), (10.0, 20.0)],
        };
        let page = table_line_page(&thick, 2.666_67, 60, 40);
        let rows: Vec<u8> = (17..23).map(|y| px(&page, 30, y)[0]).collect();
        let want = [255, 191, 0, 0, 128, 255];
        assert!(
            rows.iter().zip(want).all(|(g, w)| near(*g, w)),
            "rows 17..23 of a 2 pt line at 20.0 should be {want:?}, got {rows:?}"
        );
    }

    /// A vertical line's edges go up to the next EIGHTH of a pixel: the left edge of `lo_oox_table-shadow`'s table at 213.333 paints columns 212 / 213 at
    /// 0.125 / 0.875 coverage (`(223,223,223)` / `(32,32,32)` in PowerPoint's export), the line being 1 px.
    #[test]
    fn a_vertical_table_line_has_both_edges_ceiled_to_an_eighth_of_a_pixel() {
        let line = QuadPath {
            corners: [
                (213.333_33, 10.0),
                (213.333_33, 10.0),
                (213.333_33, 50.0),
                (213.333_33, 50.0),
            ],
        };
        let page = table_line_page(&line, 1.0, 230, 60);
        assert!(near(px(&page, 211, 30)[0], 255));
        assert!(
            near(px(&page, 212, 30)[0], 223),
            "column 212, got {:?}",
            px(&page, 212, 30)
        );
        assert!(
            near(px(&page, 213, 30)[0], 32),
            "column 213, got {:?}",
            px(&page, 213, 30)
        );
        assert!(near(px(&page, 214, 30)[0], 255));
    }

    /// PowerPoint's filled disc, from `gen_ellipse_edge_decks.py`'s export (48 discs of 40 and 40.5 px at every eighth of a pixel): the right and bottom extremes are the snapped box's,
    /// the left extreme is 0.125 px in and the top extreme about 0.22, because the disc is a 32-gon on an 8 x 4 grid of origin samples ([`crate::gdip`]). A 40 px disc at
    /// (10, 10): the top row at the centre is 3 of 4 sample rows deep (0.75), the left column 29 of 32 samples (0.906), the bottom and right fully covered.
    #[test]
    fn a_filled_ellipse_is_drawn_inside_its_snapped_box_with_the_top_left_pulled_in() {
        let quad = QuadPath {
            corners: [(10.0, 10.0), (50.0, 10.0), (50.0, 50.0), (10.0, 50.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(60, 60, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse(&quad, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        let top = px(&buf, 30, 10)[0];
        let bottom = px(&buf, 30, 49)[0];
        let left = px(&buf, 10, 30)[0];
        let right = px(&buf, 49, 30)[0];
        assert!(
            near(top, 64),
            "the top row at the centre is 3 of 4 sample rows deep (gray 64), got {top}"
        );
        assert!(
            bottom <= 12,
            "the bottom row is fully covered, got {bottom}"
        );
        assert!(
            near(left, 24),
            "the left column at the centre is 29 of 32 samples (gray 24), got {left}"
        );
        assert!(
            right <= 12,
            "the right column is fully covered, got {right}"
        );
    }

    /// A polygon preset takes PowerPoint's 8 x 4 sample grid ([`crate::gdip`]): an upright triangle 40 px across at (50, 55), from `gen_rot_offset_decks.py`'s export (slide 3,
    /// cell 0). Its apex row and the two slanted edges at row 70 are 22 or 24 of 32 samples deep (gray 80), the interior fully covered, the outside empty; centred 4 x 4
    /// coverage gives about 127 at the slanted edges.
    #[test]
    fn an_upright_triangle_is_counted_on_the_8_by_4_sample_grid() {
        let quad = QuadPath {
            corners: [(50.0, 55.0), (90.0, 55.0), (90.0, 95.0), (50.0, 95.0)],
        };
        let triangle = [(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let mut backend = TinySkiaBackend::default();
        backend.begin(120, 120, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((0.0, 0.0));
        backend.fill_quad_polygon(&quad, &triangle, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        for (x, y, want) in [
            (62, 70, 80),
            (77, 70, 80),
            (70, 56, 80),
            (63, 70, 0),
            (78, 70, 255),
        ] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 4,
                "pixel ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    /// A diamond turned 45 degrees is an axis-aligned square whose edges fall off the pixel grid; PowerPoint's export of `gslides_003_shape_gallery_5sl`'s has its left and
    /// right columns 28 of 32 samples covered, its top row 8 of 32 and its bottom row 16 of 32 (`(79, 77, 211)` is 0.87 of the way from the white page to the fill).
    #[test]
    fn a_diamond_turned_45_degrees_has_its_edges_on_eighths_across_and_quarters_down() {
        // the box (640.4199, 272.9659), 167.979 px, turned 45 degrees about its centre, placed where the paint loop puts it: (3/32, 5/32) from its exact corners
        let (cx, cy, h) = (724.409_4_f32, 356.955_4_f32, 83.989_5_f32);
        let r = h * std::f32::consts::SQRT_2;
        let (dx, dy) = (0.093_75, 0.156_25);
        let quad = QuadPath {
            corners: [
                (cx + dx, cy - r + dy),
                (cx + r + dx, cy + dy),
                (cx + dx, cy + r + dy),
                (cx - r + dx, cy + dy),
            ],
        };
        let diamond = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
        let mut backend = TinySkiaBackend::default();
        backend.begin(900, 500, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((dx, dy));
        backend.fill_quad_polygon(&quad, &diamond, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        for (x, y, want, what) in [
            (665, 350, 32, "left column 28/32"),
            (783, 350, 32, "right column 28/32"),
            (700, 297, 191, "top row 8/32"),
            (700, 416, 128, "bottom row 16/32"),
            (700, 350, 0, "inside"),
        ] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 4,
                "{what} at ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    /// An upright 60 px triangle's outline in PowerPoint's own export (`gen_stroke0_decks.py`, the triangle slide, column 0): a one-pixel pen (0.75 pt) is a THIN LINE whose thickness runs along
    /// the minor axis, centred on pixel centres. The box is (40, 45) to (100, 105); `tiny_skia`'s hairline had `(69, 45)` at 48 where PowerPoint has 247, `(52, 81)` at 191 where it has 32.
    #[test]
    fn a_one_pixel_pen_on_a_triangle_is_a_thin_line_on_pixel_centres() {
        let quad = QuadPath {
            corners: [(40.0, 45.0), (100.0, 45.0), (100.0, 105.0), (40.0, 105.0)],
        };
        let triangle = [(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let mut backend = TinySkiaBackend::default();
        backend.begin(120, 120, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((0.0, 0.0));
        backend.stroke_quad_polygon(&quad, &triangle, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for (x, y, want) in [
            (69, 45, 247),
            (62, 58, 255),
            (81, 69, 231),
            (52, 81, 32),
            (94, 92, 143),
            (42, 104, 255),
            (100, 104, 143),
        ] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 2,
                "thin line at ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    /// The same triangle with a 3 px pen (2 pt, the pen of an unturned shape is a whole number of pixels): an odd pen is centred on pixel centres, so the path moves `(+0.5, +0.5)` before it is
    /// widened (the export at (46, 90) is 112 where the centred-on-the-edge outline had 0, at (51, 79) 231 where it had 32).
    #[test]
    fn a_three_pixel_pen_is_centred_on_pixel_centres() {
        let quad = QuadPath {
            corners: [(40.0, 45.0), (100.0, 45.0), (100.0, 105.0), (40.0, 105.0)],
        };
        let triangle = [(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let mut backend = TinySkiaBackend::default();
        backend.begin(120, 120, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((0.0, 0.0));
        backend.stroke_quad_polygon(&quad, &triangle, Rgba8::BLACK, 3.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for (x, y, want) in [
            (69, 42, 255),
            (74, 56, 80),
            (83, 67, 207),
            (51, 79, 231),
            (46, 90, 112),
            (44, 101, 175),
            (100, 103, 0),
        ] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 2,
                "3 px pen at ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    /// A 60 px square turned 15 degrees about (175, 185) with a 1 pt (1.333 px) pen, `gen_stroke_decks.py`'s first slide: a shape turned off the grid keeps the pen's exact width and its outline is the
    /// polygon of the stroker, from the EXACT corners (the quad arrives moved by `(3/32, 5/32)`, which the sampler takes back out). The engine had rounded the pen to 1 px.
    #[test]
    fn a_turned_squares_outline_keeps_the_exact_pen_width() {
        let (cx, cy, h) = (175.0_f64, 185.0_f64, 30.0_f64);
        let (sin, cos) = 15.0_f64.to_radians().sin_cos();
        let (dx, dy) = (0.093_75_f32, 0.156_25_f32);
        let corner = |x: f64, y: f64| {
            (
                (cx + x * cos - y * sin) as f32 + dx,
                (cy + x * sin + y * cos) as f32 + dy,
            )
        };
        let quad = QuadPath {
            corners: [corner(-h, -h), corner(h, -h), corner(h, h), corner(-h, h)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(260, 260, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((dx, dy));
        backend.stroke_quad(&quad, Rgba8::BLACK, 1.333_333, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for (x, y, want) in [
            (153, 147, 215),
            (151, 158, 40),
            (210, 166, 112),
            (207, 181, 48),
            (203, 196, 64),
            (200, 208, 112),
            (171, 215, 24),
        ] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 3,
                "turned square outline at ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    /// A 60 x 40 ellipse with a 4 px pen (3 pt) in PowerPoint's own export (`gen_stroke0_decks.py`, the ellipse slide, row 3, column 0, box (40, 385) to (100, 425), here moved up to (40, 55)): the outline
    /// is the flattened centre path offset by half the pen with miters, not `tiny_skia`'s offset curves (which had `(62, 53)` at 191 where PowerPoint has 223, `(40, 67)` at 24 where it has 48).
    #[test]
    fn a_four_pixel_ellipse_outline_is_the_offset_of_its_flattened_path() {
        let quad = QuadPath {
            corners: [(40.0, 55.0), (100.0, 55.0), (100.0, 95.0), (40.0, 95.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(130, 130, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((0.0, 0.0));
        backend.stroke_quad_ellipse(&quad, Rgba8::BLACK, 4.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for (x, y, want) in [
            (62, 53, 223),
            (59, 54, 127),
            (42, 63, 239),
            (40, 67, 48),
            (43, 69, 80),
            (38, 79, 199),
            (43, 87, 159),
        ] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 2,
                "4 px ellipse outline at ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    /// The same ellipse with a 1 px pen: a thin line on the path of FOUR quarter cubics (the engine's own eight 45 degree cubics flatten to other vertices): export pixels (74, 55), (66, 56), (74, 56).
    #[test]
    fn a_one_pixel_ellipse_outline_is_a_thin_line_on_the_quarter_cubic_path() {
        let quad = QuadPath {
            corners: [(40.0, 55.0), (100.0, 55.0), (100.0, 95.0), (40.0, 95.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(130, 130, Rgba8::WHITE).expect("alloc ok");
        backend.begin_shape_fills((0.0, 0.0));
        backend.stroke_quad_ellipse(&quad, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        for (x, y, want) in [(74, 55, 127), (66, 56, 127), (74, 56, 127)] {
            let got = px(&buf, x, y)[0];
            assert!(
                got.abs_diff(want) <= 2,
                "1 px ellipse outline at ({x}, {y}): PowerPoint has {want}, got {got}"
            );
        }
    }

    #[test]
    fn linear_gradient_shader_none_for_fewer_than_two_stops() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        };
        let one_stop = LinearGradient {
            stops: vec![GradientStop {
                pos: 0,
                color: Rgba8::BLACK,
            }],
            angle_60000ths: 0,
            scaled: false,
        };
        assert!(linear_gradient_shader(&quad, &one_stop).is_none());
        let no_stops = LinearGradient {
            stops: vec![],
            angle_60000ths: 0,
            scaled: false,
        };
        assert!(linear_gradient_shader(&quad, &no_stops).is_none());
    }

    /// `a:lin@scaled` ([`LinearGradient::scaled`]): the gradient a square would have, stretched to the box. At 45 degrees in a 280 x 210 px box its bands
    /// run along the box's own diagonal -- the ramp's middle colour all the way from the bottom-left corner to the top-right one -- and its axis points
    /// 53.13 degrees, which is what PowerPoint's export of that very box measures (53.14; `report_gradient_angle.py`). Unscaled, the axis is the authored
    /// 45 degrees and the same diagonal crosses a quarter of the ramp.
    #[test]
    fn a_scaled_linear_gradient_runs_along_the_stretched_squares_axis() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (280.0, 0.0), (280.0, 210.0), (0.0, 210.0)],
        };
        let grey = |v: u8| Rgba8 {
            r: v,
            g: v,
            b: v,
            a: 255,
        };
        let ramp = |scaled: bool| LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: grey(0),
                },
                GradientStop {
                    pos: 100_000,
                    color: grey(255),
                },
            ],
            angle_60000ths: 2_700_000,
            scaled,
        };
        let render = |gradient: &LinearGradient| {
            let mut backend = TinySkiaBackend::default();
            backend.begin(280, 210, Rgba8::WHITE).expect("alloc ok");
            backend.fill_quad_gradient(&quad, gradient);
            backend.end().expect("end ok")
        };
        // five points of the box's bottom-left to top-right diagonal
        let diagonal = [(28u32, 189u32), (70, 157), (140, 105), (210, 52), (252, 21)];
        let scaled = render(&ramp(true));
        for (x, y) in diagonal {
            let v = px(&scaled, x, y)[0];
            assert!(
                (i32::from(v) - 128).abs() <= 3,
                "scaled: ({x}, {y}) is {v}, the ramp's middle is 128"
            );
        }
        let plain = render(&ramp(false));
        let (low, high) = (px(&plain, 28, 189)[0], px(&plain, 252, 21)[0]);
        assert!(
            high > low + 20,
            "unscaled, the diagonal crosses the ramp: {low} .. {high}"
        );
        // either way the ramp runs corner to corner
        for buf in [&scaled, &plain] {
            assert!(px(buf, 1, 1)[0] < 6 && px(buf, 278, 208)[0] > 249);
        }
        // the axis itself: one step along (cos 53.13, sin 53.13) = (0.6, 0.8) climbs the ramp fastest; a step square to it, (0.8, -0.6), not at all
        let (along, across) = (
            px(&scaled, 140 + 30, 105 + 40)[0],
            px(&scaled, 140 + 40, 105 - 30)[0],
        );
        assert!(
            along > 128 + 30,
            "50 px along the axis from the centre: {along}"
        );
        assert!(
            (i32::from(across) - 128).abs() <= 3,
            "50 px square to it: {across}"
        );
        // an axis-aligned gradient is the same scaled or not
        let level = |scaled: bool| LinearGradient {
            angle_60000ths: 5_400_000,
            ..ramp(scaled)
        };
        assert_eq!(render(&level(true)).pixels, render(&level(false)).pixels);
    }

    #[test]
    fn fill_quad_gradient_paints_a_real_left_to_right_transition_at_angle_zero() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8 {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 255,
                        g: 255,
                        b: 255,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0, // 3 o'clock = left to right,
            scaled: false,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_gradient(&quad, &gradient);
        let buf = backend.end().expect("end ok");

        let left = px(&buf, 1, 10);
        let mid = px(&buf, 20, 10);
        let right = px(&buf, 38, 10);
        assert!(
            left[0] < mid[0] && mid[0] < right[0],
            "left({left:?}) < mid({mid:?}) < right({right:?}): a real left-to-right \
             gradient, not a flat fill or a single averaged color"
        );
        assert!(left[0] < 40, "left edge is near-black: {left:?}");
        assert!(right[0] > 215, "right edge is near-white: {right:?}");
    }

    #[test]
    fn fill_quad_gradient_at_90_degrees_transitions_top_to_bottom_not_left_to_right() {
        // spec05.tex's own worked example: ang=5400000 (90 degrees) =>
        // vertical top-to-bottom, not horizontal.
        let quad = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8 {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 255,
                        g: 255,
                        b: 255,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 5_400_000,
            scaled: false,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_gradient(&quad, &gradient);
        let buf = backend.end().expect("end ok");

        let top = px(&buf, 10, 1);
        let bottom = px(&buf, 10, 38);
        assert!(
            top[0] < bottom[0],
            "top({top:?}) must be darker than bottom({bottom:?}) at ang=90deg"
        );
        // Same y, different x -- must be (near-)identical, since the
        // gradient is purely vertical, not horizontal.
        let left_mid = px(&buf, 1, 20);
        let right_mid = px(&buf, 18, 20);
        assert!(
            left_mid[0].abs_diff(right_mid[0]) <= 2,
            "no meaningful horizontal variation at ang=90deg: \
             left({left_mid:?}) vs right({right_mid:?})"
        );
    }

    #[test]
    fn fill_quad_ellipse_gradient_paints_only_inside_the_inscribed_ellipse() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 128,
                        g: 128,
                        b: 128,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0,
            scaled: false,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse_gradient(&quad, &gradient);
        let buf = backend.end().expect("end ok");

        assert_ne!(
            px(&buf, 20, 20),
            [255, 255, 255, 255],
            "the ellipse's own center must be painted"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, outside the inscribed ellipse, stays unpainted"
        );
    }

    /// [`fill_quad_ellipse_gradient_paints_only_inside_the_inscribed_
    /// ellipse`]'s own image-fill sibling: closes the "picture shape
    /// marked `prstGeom=\"ellipse\"` paints as a full rectangle" gap
    /// [`RasterBackend::fill_quad_image`]'s own doc comment names —
    /// [`RasterBackend::fill_quad_ellipse_image`] must sample the
    /// identical image content (same corner-mapped `Pattern`) but clip it
    /// to the inscribed ellipse, not the raw quad.
    #[test]
    fn fill_quad_ellipse_image_paints_only_inside_the_inscribed_ellipse() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_ellipse_image(&quad, &image);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 20, 20),
            [255, 0, 0, 255],
            "the ellipse's own center must be painted with the image's own color"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, outside the inscribed ellipse, stays unpainted \
             -- proves this is genuinely clipped, not the full rectangular quad \
             fill_quad_image itself paints"
        );
    }

    const DIAMOND_POINTS: [(f32, f32); 4] = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
    const RIGHT_TRIANGLE_POINTS: [(f32, f32); 3] = [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
    const TRIANGLE_POINTS: [(f32, f32); 3] = [(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

    /// The discriminating property that `fill_quad_polygon` paints an
    /// actual diamond, not the full quad under a different name: the
    /// bounding box's own corner, *and* a point well inside the corner
    /// region diagonally (`(2,2)`, Manhattan distance 16 from the
    /// diamond's own center at radius 10 — comfortably outside the
    /// diamond's edge, unlike a naive "just check the exact pixel
    /// corner" test a slightly-too-generous wrong shape could still
    /// pass), stay unpainted, while the true center is painted.
    #[test]
    fn fill_quad_polygon_diamond_paints_the_rhombus_not_the_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_polygon(&axis_aligned, &DIAMOND_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the bounding box's corner is outside the diamond"
        );
        assert_eq!(
            px(&buf, 2, 2),
            [255, 255, 255, 255],
            "well inside the top-left corner region, still outside the \
             diamond's own edge"
        );
        assert_eq!(
            px(&buf, 10, 10),
            [0, 0, 0, 255],
            "the diamond's center must be filled"
        );
    }

    /// A clockwise outer square with a counter-clockwise inner square,
    /// the minimal shape of every holed preset (`donut`, `frame`, and
    /// the `noSmoking`/`blockArc` family behind them).
    fn ring_contours_fixture() -> Vec<Vec<(f32, f32)>> {
        vec![
            vec![(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)],
            vec![(-0.5, -0.5), (-0.5, 0.5), (0.5, 0.5), (0.5, -0.5)],
        ]
    }

    const FULL_40: QuadPath = QuadPath {
        corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
    };

    /// The discriminating property of [`RasterBackend::
    /// fill_quad_polygon_multi`], and the reason it had to be a new
    /// primitive rather than a loop over the existing one.
    ///
    /// Both halves of this test paint the *same two contours* with the
    /// same paint. Filling them as one path leaves the middle hollow;
    /// filling them as two paths fills the middle in solid. So this
    /// pins the mechanism (nonzero winding is a property of a whole
    /// path) rather than a pixel count — if a later refactor quietly
    /// reduced `fill_quad_polygon_multi` to per-contour calls, the
    /// second assertion would still pass and the first would fail.
    #[test]
    fn fill_quad_polygon_multi_punches_a_hole_separate_fills_cannot() {
        let contours = ring_contours_fixture();

        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_multi(&FULL_40, &contours, Rgba8::BLACK);
        let one_path = backend.end().expect("end ok");

        assert_eq!(
            px(&one_path, 20, 20),
            [255, 255, 255, 255],
            "the reversed inner contour must cancel the outer one to \
             winding number zero -- the hole"
        );
        assert_eq!(
            px(&one_path, 20, 4),
            [0, 0, 0, 255],
            "the ring between the two contours must still be filled"
        );

        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        for contour in &contours {
            backend.fill_quad_polygon(&FULL_40, contour, Rgba8::BLACK);
        }
        let two_paths = backend.end().expect("end ok");

        assert_eq!(
            px(&two_paths, 20, 20),
            [0, 0, 0, 255],
            "painted as two independent paths the inner contour is just \
             filled on top -- no hole, which is exactly the gap \
             fill_quad_polygon_multi exists to close"
        );
    }

    /// The path-gradient multi fill must satisfy **both** properties at
    /// once, and the two ways it can fail are opposite mistakes:
    ///
    /// 1. Painted one call per contour, the hole fills in solid (and the
    ///    gradient restarts per piece).
    /// 2. Falling back to a flat paint loses the gradient entirely --
    ///    which is the bug this primitive exists to close, since a holed
    ///    preset with an `a:gradFill`/`a:path` previously dropped to its
    ///    solid colour.
    ///
    /// So this asserts the hole is still a hole *and* that the ring is
    /// genuinely shaded rather than uniform.
    #[test]
    fn fill_quad_polygon_multi_path_gradient_keeps_both_the_hole_and_the_shading() {
        let contours = ring_contours_fixture();
        let gradient = PathGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8::WHITE,
                },
            ],
            path_kind: GradientPathKind::Circle,
            fill_to_rect: FillToRect {
                l: 50_000,
                t: 50_000,
                r: 50_000,
                b: 50_000,
            },
            tile_rect: TileRect::default(),
        };

        let mut backend = TinySkiaBackend::default();
        // A background no gradient stop can produce, so "the hole shows
        // through" is distinguishable from "the gradient happens to be
        // this colour here".
        const RED: Rgba8 = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        backend.begin(40, 40, RED).expect("alloc ok");
        backend.fill_quad_polygon_multi_path_gradient(&FULL_40, &contours, &gradient);
        let got = backend.end().expect("end ok");

        // 1. The hole: the centre must still show the background.
        assert_eq!(
            px(&got, 20, 20),
            [255, 0, 0, 255],
            "the reversed inner contour must still cancel the outer one              to winding number zero -- a gradient paint must not fill              the hole"
        );
        // 2. The shading: two points on the ring at different radii must
        //    differ. A solid fallback would make them identical, which is
        //    exactly the pre-existing bug.
        let near = px(&got, 20, 6);
        let far = px(&got, 20, 1);
        assert_ne!(
            near, far,
            "the ring must be shaded, not flat -- equal samples mean the              gradient was dropped for a solid, the defect this primitive              was added to fix"
        );
        // And neither may be the background: the ring is painted.
        assert_ne!(near, [255, 0, 0, 255], "the ring itself must be filled");
    }

    /// The three-stop ladder `lo_sd_tdf114848.pptx` slide5 authors, with
    /// the stops it resolves to (`bg1` = white, `F0EBD5` at `pos=64999`,
    /// `D1C39F` at the end). Not densified — the two tests below only
    /// need monotone, distinguishable colours, and reading `t` back off
    /// the blue channel is simplest against the authored ladder.
    fn tdf114848_bg_stops() -> Vec<GradientStop> {
        vec![
            GradientStop {
                pos: 0,
                color: Rgba8::WHITE,
            },
            GradientStop {
                pos: 64_999,
                color: Rgba8 {
                    r: 0xF0,
                    g: 0xEB,
                    b: 0xD5,
                    a: 255,
                },
            },
            GradientStop {
                pos: 100_000,
                color: Rgba8 {
                    r: 0xD1,
                    g: 0xC3,
                    b: 0x9F,
                    a: 255,
                },
            },
        ]
    }

    /// `a:path path="shape"` must paint, and must paint **rectangular**
    /// contours: on a centred focus point the four corners all reach the
    /// last stop, the centre sits at the first, and — the part a circle
    /// cannot produce — a point on the horizontal mid-line at the same
    /// *radius* as one on the vertical mid-line is a *different* colour,
    /// because the box is not square.
    #[test]
    fn fill_quad_path_gradient_shape_paints_rectangular_contours_not_circular_ones() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (80.0, 0.0), (80.0, 40.0), (0.0, 40.0)],
        };
        let gradient = PathGradient {
            stops: tdf114848_bg_stops(),
            path_kind: GradientPathKind::Shape,
            fill_to_rect: FillToRect {
                l: 50_000,
                t: 50_000,
                r: 50_000,
                b: 50_000,
            },
            tile_rect: TileRect::default(),
        };
        let mut backend = TinySkiaBackend::default();
        // A background no stop can produce, so "nothing was painted" is
        // distinguishable from "the ramp happens to be this colour".
        const RED: Rgba8 = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        backend.begin(80, 40, RED).expect("alloc ok");
        backend.fill_quad_path_gradient(&quad, &gradient);
        let got = backend.end().expect("end ok");

        assert_ne!(
            px(&got, 40, 20)[1],
            0,
            "a path=\"shape\" gradient must paint at all -- an unpainted \
             canvas is still the red background"
        );
        let centre = px(&got, 40, 20);
        assert!(
            centre[0] >= 253 && centre[1] >= 253 && centre[2] >= 253,
            "the pixel straddling the focus point is the first stop to \
             within its own half-pixel offset from it: {centre:?}"
        );
        for (x, y) in [(0, 0), (79, 0), (0, 39), (79, 39)] {
            let c = px(&got, x, y);
            assert!(
                c[0].abs_diff(0xD1) <= 2 && c[1].abs_diff(0xC3) <= 2 && c[2].abs_diff(0x9F) <= 2,
                "every corner of a rectangular contour family reaches the \
                 last stop (to within its own half-pixel inset), unlike a \
                 circle's family, which reaches it only where the inscribed \
                 circle leaves the box: got {c:?} at ({x}, {y})"
            );
        }
        // The top EDGE, not just its corners, is one iso-colour band --
        // impossible for any circle or ellipse, whose parameter along
        // that edge would fall off towards the middle.
        assert_eq!(
            px(&got, 10, 0),
            px(&got, 40, 0),
            "a rectangular contour family makes the box's own top edge one \
             flat band"
        );
        assert_eq!(px(&got, 70, 0), px(&got, 40, 0));
        // 20px right of centre is t = 0.5 along x; 10px below centre is
        // t = 0.5 along y. Equal gradient parameter at *unequal* device
        // radii (20.5 vs 10.5 px) -- the rectangle's signature, and the
        // one thing no circle can produce: concentric circles here would
        // put those two 14 whole levels apart. They agree to one level
        // rather than exactly only because both pixel centres sit half a
        // pixel off the focus, on different axes.
        let (wide, tall) = (px(&got, 60, 20), px(&got, 40, 30));
        for ch in 0..3 {
            assert!(
                wide[ch].abs_diff(tall[ch]) <= 1,
                "equal gradient parameter must give equal colour at \
                 unequal radius: {wide:?} vs {tall:?}"
            );
        }
    }

    /// The measured plateau from `lo_sd_tdf114848.pptx` slide5's own
    /// PowerPoint export, reproduced on this engine's own canvas: with
    /// the focus rectangle at the title placeholder's box (device
    /// `x 48..912`, `y 28.83..148.83` of 960x720, expressed as the
    /// Pct1000 insets `p:bgPr@shadeToTitle` resolves to), row `y = 360`
    /// must be **constant from `x = 31` through `x = 929`** and must ramp
    /// outside it. The export's own run-lengths are exactly those two
    /// columns; a point focus, or a circle, would ramp across the whole
    /// row.
    #[test]
    fn fill_quad_path_gradient_shape_reproduces_the_measured_tdf114848_plateau() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (960.0, 0.0), (960.0, 720.0), (0.0, 720.0)],
        };
        let gradient = PathGradient {
            stops: tdf114848_bg_stops(),
            path_kind: GradientPathKind::Shape,
            fill_to_rect: FillToRect {
                l: 5_000,
                t: 4_005,
                r: 5_000,
                b: 79_329,
            },
            tile_rect: TileRect::default(),
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(960, 720, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_path_gradient(&quad, &gradient);
        let got = backend.end().expect("end ok");

        let plateau = px(&got, 480, 360);
        for x in 31..=929 {
            assert_eq!(
                px(&got, x, 360),
                plateau,
                "row 360 must be flat across the plateau at x={x}"
            );
        }
        assert!(
            px(&got, 20, 360)[2] < plateau[2] && px(&got, 940, 360)[2] < plateau[2],
            "and must be ramping well outside it on both sides"
        );
        // And the export's own colour there: t = (360 - 148.83) / 571.17
        // = 0.3697 of the ladder, i.e. 0.5688 of the first segment.
        assert_eq!(plateau, [246, 244, 231, 255]);

        // The plateau **narrows with `t`**, which is what distinguishes
        // this focus *rectangle* from any focus point or circle: row 700
        // is deep enough in the vertical ramp that x=5 is still inside
        // it, while on row 360 the same column is already ramping.
        assert_eq!(
            px(&got, 5, 700),
            px(&got, 480, 700),
            "row 700's plateau reaches x=5 (PowerPoint's own export runs \
             it from x=2)"
        );
        assert_ne!(
            px(&got, 5, 360),
            px(&got, 480, 360),
            "row 360's does not -- its own plateau starts at x=31"
        );
    }

    /// A grey [`Rgba8`] for the ladder fixtures below.
    fn grey(v: u8) -> Rgba8 {
        Rgba8 {
            r: v,
            g: v,
            b: v,
            a: 255,
        }
    }

    /// The three-stop ladder `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1`
    /// slides 2 and 3 resolve their background to: the theme's
    /// `bgFillStyleLst` entry 2 (`tint 55%` / `tint 65%` / `shade 65%`, each
    /// with `satMod 300%`) over the black `phClr` the layout's colour map
    /// gives it -- 179, then 160 at `pos=40000`, then 0.
    fn geomlec1_bg_stops() -> Vec<GradientStop> {
        vec![
            GradientStop {
                pos: 0,
                color: grey(179),
            },
            GradientStop {
                pos: 40_000,
                color: grey(160),
            },
            GradientStop {
                pos: 100_000,
                color: grey(0),
            },
        ]
    }

    /// Asserts every `(x, y, grey)` in `pins` is within `tol` of `want` on
    /// all three channels of a neutral ramp.
    fn assert_grey_pins(got: &RgbaBuf, pins: &[(u32, u32, u8)], tol: u8, what: &str) {
        for &(x, y, want) in pins {
            let c = px(got, x, y);
            assert!(
                c[0].abs_diff(want) <= tol && c[1].abs_diff(want) <= tol && c[2].abs_diff(want) <= tol,
                "{what}: ({x}, {y}) is {c:?}, PowerPoint's export has grey {want} (tolerance {tol})"
            );
        }
    }

    /// An `a:path path="circle"` whose `a:fillToRect` is **not** centred on
    /// the tile is a *focal* gradient, not concentric rings around the
    /// rectangle's middle -- measured against PowerPoint's own export of
    /// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slides 2 and 3
    /// (identical backgrounds), whose layout `p:bgRef idx="1002"` resolves
    /// to `<a:fillToRect l="65000" b="98000"/>` over a 960x720 slide with no
    /// `a:tileRect`.
    ///
    /// The export's grey values (below, read straight off
    /// `PPTX_PNG's/.../slide3.png`) fit **one** geometry to 0.29 of a code
    /// value over 447,000 clean pixels, with every parameter left free: the
    /// stop-0 point is the slide's **top-right corner** `(960, 0)` -- the
    /// rectangle's right edge and top edge, not its centre `(792, 7.2)`
    /// (17.1 levels rms, the old model) -- the last ring is the **circle
    /// through the tile's corners** (centre `(480, 360)`, radius 600, the
    /// half-diagonal), and each pixel's parameter is the fraction of the
    /// way from that focus to the circle *along the ray through the pixel*.
    /// Its signature on the top edge, where the ray is the edge itself: the
    /// parameter is `(960 - x) / 960`, so `pos=40000` (grey 160) sits at
    /// exactly `x = 576`.
    #[test]
    fn fill_quad_path_gradient_circle_with_an_off_centre_focus_follows_the_measured_export() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (960.0, 0.0), (960.0, 720.0), (0.0, 720.0)],
        };
        let gradient = PathGradient {
            stops: geomlec1_bg_stops(),
            path_kind: GradientPathKind::Circle,
            fill_to_rect: FillToRect {
                l: 65_000,
                t: 0,
                r: 0,
                b: 98_000,
            },
            tile_rect: TileRect::default(),
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(960, 720, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_path_gradient(&quad, &gradient);
        let got = backend.end().expect("end ok");

        // (x, y, the export's grey): top edge, right edge, left edge, and the
        // bottom-right of the bottom edge -- every sample clear of the slide's
        // own content in the export.
        assert_grey_pins(
            &got,
            &[
                (0, 0, 0),
                (60, 0, 17),
                (120, 0, 34),
                (240, 0, 67),
                (360, 0, 100),
                (480, 0, 134),
                (576, 0, 160),
                (700, 0, 166),
                (800, 0, 171),
                (959, 0, 179),
                (940, 0, 178),
                (940, 120, 172),
                (940, 240, 165),
                (940, 330, 153),
                (940, 450, 109),
                (940, 600, 53),
                (940, 719, 9),
                (10, 0, 3),
                (10, 120, 22),
                (10, 240, 31),
                (10, 330, 32),
                (10, 450, 28),
                (10, 600, 16),
                (720, 719, 62),
                (900, 719, 25),
                (959, 719, 0),
            ],
            2,
            "off-centre circle focus",
        );
    }

    /// A two-colour circle gradient over `fill_to_rect` and `tile_rect`.
    fn two_stop_circle(fill_to_rect: FillToRect, tile_rect: TileRect) -> PathGradient {
        PathGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8::WHITE,
                },
            ],
            path_kind: GradientPathKind::Circle,
            fill_to_rect,
            tile_rect,
        }
    }

    const fn rect(l: i64, t: i64, r: i64, b: i64) -> FillToRect {
        FillToRect { l, t, r, b }
    }

    const fn tile(l: i64, t: i64, r: i64, b: i64) -> TileRect {
        TileRect { l, t, r, b }
    }

    /// The focal arm's geometry for GeomLec1's own numbers: the circle through
    /// the slide's four corners, and a focus at the top-right corner -- pulled
    /// a quarter pixel in along the diagonal so the conical shader never sees a
    /// focus exactly on its circle.
    #[test]
    fn focal_circle_puts_the_focus_at_the_rects_top_right_corner_on_the_tile_circle() {
        let g = two_stop_circle(rect(65_000, 0, 0, 98_000), TileRect::default());
        let f = focal_circle((0.0, 0.0, 960.0, 720.0), &g).expect("an off-centre focus is focal");
        assert_eq!(f.centre, (480.0, 360.0));
        assert_eq!(f.radius, 600.0);
        let off_corner = (960.0 - f.focus.0).hypot(f.focus.1);
        assert!(
            (0.2..0.3).contains(&off_corner),
            "focus {:?} is a quarter pixel in from the corner (960, 0), got {off_corner}",
            f.focus
        );
        assert!(f.focus.0 < 960.0 && f.focus.1 > 0.0, "inside, not past");
        let from_centre = (f.focus.0 - 480.0).hypot(f.focus.1 - 360.0);
        assert!(
            from_centre < 600.0,
            "strictly inside the circle: {from_centre}"
        );
    }

    /// The focal arm must decline every layout the concentric rings already
    /// cover or that nothing has measured, or it would move gradients PowerPoint
    /// is known to draw the old way.
    #[test]
    fn focal_circle_declines_centred_outside_and_inverted_foci() {
        let slide = (0.0, 0.0, 960.0, 720.0);
        let none = TileRect::default();
        // An exact centre point.
        assert_eq!(
            focal_circle(
                slide,
                &two_stop_circle(rect(50_000, 50_000, 50_000, 50_000), none)
            ),
            None
        );
        // `poi_minimal-gradient-fill-issue`: a corner point (the box's
        // bottom-right) plus a tile grown right and down until that corner is
        // the tile's own centre -- concentric about the focus.
        assert_eq!(
            focal_circle(
                (100.0, 100.0, 244.0, 244.0),
                &two_stop_circle(rect(100_000, 100_000, 0, 0), tile(0, 0, -100_000, -100_000))
            ),
            None
        );
        // `lo_sd_tdf114848` slide4: the shape's top-right corner, tile grown up
        // and right (a 435 x 38.8 px shape).
        assert_eq!(
            focal_circle(
                (100.0, 300.0, 535.0, 338.8),
                &two_stop_circle(rect(100_000, 0, 0, 100_000), tile(0, -100_000, -100_000, 0))
            ),
            None
        );
        // The stock Office 2007 style: a point 80% of the slide's height above
        // it, well outside the circle through its corners.
        assert_eq!(
            focal_circle(
                slide,
                &two_stop_circle(rect(50_000, -80_000, 50_000, 180_000), none)
            ),
            None
        );
        // Inverted rectangles: a left edge right of the right one.
        for inverted in [
            rect(100_000, 100_000, 100_000, 100_000),
            rect(45_000, 65_000, 125_000, 100_000),
            rect(50_000, 50_000, 100_000, 100_000),
        ] {
            assert_eq!(
                focal_circle(slide, &two_stop_circle(inverted, none)),
                None,
                "{inverted:?}"
            );
        }
    }

    /// A corner focus with *no* tile growth is focal (the focus is on the
    /// circle through the box's corners), for any corner, any box size: the
    /// four corner presets and a box that does not start at the origin.
    #[test]
    fn focal_circle_takes_every_plain_corner_focus() {
        for (fill, corner) in [
            (rect(0, 0, 100_000, 100_000), (40.0, 30.0)),
            (rect(100_000, 0, 0, 100_000), (240.0, 30.0)),
            (rect(0, 100_000, 100_000, 0), (40.0, 190.0)),
            (rect(100_000, 100_000, 0, 0), (240.0, 190.0)),
        ] {
            let g = two_stop_circle(fill, TileRect::default());
            let f = focal_circle((40.0, 30.0, 240.0, 190.0), &g)
                .unwrap_or_else(|| panic!("{fill:?} is a corner focus"));
            assert_eq!(f.centre, (140.0, 110.0));
            assert!((f.radius - 128.062_48).abs() < 1e-3, "{}", f.radius);
            assert!(
                (f.focus.0 - corner.0).hypot(f.focus.1 - corner.1) < 0.3,
                "{fill:?}: focus {:?} should be the corner {corner:?}",
                f.focus
            );
        }
    }

    /// The concentric arm is untouched: `poi_minimal-gradient-fill-issue`'s
    /// "radial @ .5" square (a hard step at `pos=50000`, focus the box's
    /// bottom-right corner, tile grown right and down) still puts that step on
    /// the circle of radius `144 * sqrt(2) / 2 = 101.8 px` about the corner, as
    /// PowerPoint's own export measures it -- 101.91 px over 102 scanlines.
    #[test]
    fn fill_quad_path_gradient_concentric_corner_with_a_grown_tile_keeps_its_hard_step_radius() {
        let quad = QuadPath {
            corners: [
                (100.0, 100.0),
                (244.0, 100.0),
                (244.0, 244.0),
                (100.0, 244.0),
            ],
        };
        let stop = |pos, color| GradientStop { pos, color };
        let gradient = PathGradient {
            stops: vec![
                stop(0, Rgba8::BLACK),
                stop(50_000, Rgba8::BLACK),
                stop(50_000, Rgba8::WHITE),
                stop(100_000, Rgba8::WHITE),
            ],
            path_kind: GradientPathKind::Circle,
            fill_to_rect: rect(100_000, 100_000, 0, 0),
            tile_rect: tile(0, 0, -100_000, -100_000),
        };
        let mut backend = TinySkiaBackend::default();
        // A background no stop can produce, so "unpainted" is visible.
        const RED: Rgba8 = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        backend.begin(300, 300, RED).expect("alloc ok");
        backend.fill_quad_path_gradient(&quad, &gradient);
        let got = backend.end().expect("end ok");
        // On the diagonal from the focus (244, 244): the pixel centred at
        // (176.5, 176.5) is 95.5 px out, the one at (168.5, 168.5) 106.8 px.
        assert_eq!(px(&got, 176, 176), [0, 0, 0, 255], "inside the step radius");
        assert_eq!(px(&got, 168, 168), [255, 255, 255, 255], "past it");
        // And along the bottom row, 89.5 px and 109.5 px from the focus.
        assert_eq!(px(&got, 154, 243), [0, 0, 0, 255], "89.5 px out");
        assert_eq!(px(&got, 134, 243), [255, 255, 255, 255], "109.5 px out");
    }

    /// The focal geometry is anchored to the shape's own box, not the canvas:
    /// the same gradient on a box moved by whole pixels paints the same pixels.
    #[test]
    fn fill_quad_path_gradient_focal_circle_follows_the_shape_box_not_the_canvas() {
        let gradient = two_stop_circle(rect(65_000, 0, 0, 98_000), TileRect::default());
        let paint = |x0: f32, y0: f32, w: u32, h: u32| {
            let quad = QuadPath {
                corners: [
                    (x0, y0),
                    (x0 + 96.0, y0),
                    (x0 + 96.0, y0 + 72.0),
                    (x0, y0 + 72.0),
                ],
            };
            let mut backend = TinySkiaBackend::default();
            backend.begin(w, h, Rgba8::WHITE).expect("alloc ok");
            backend.fill_quad_path_gradient(&quad, &gradient);
            backend.end().expect("end ok")
        };
        let home = paint(0.0, 0.0, 96, 72);
        let moved = paint(30.0, 20.0, 150, 110);
        for (x, y) in [(0, 0), (95, 0), (48, 36), (10, 60), (90, 70), (60, 5)] {
            // One level of slack: the focus is computed in f32 from different
            // magnitudes of coordinate.
            let (a, b) = (px(&home, x, y), px(&moved, x + 30, y + 20));
            assert!(
                a.iter().zip(b).all(|(&p, q)| p.abs_diff(q) <= 1),
                "pixel ({x}, {y}) of the box: {a:?} at home, {b:?} moved"
            );
        }
        // And it is a real gradient, bright at the focus corner, dark far from it.
        assert!(
            px(&home, 95, 0)[0] < 30,
            "the focus end is the first stop, black"
        );
        assert!(
            px(&home, 0, 71)[0] > 225,
            "the far corner is the last, white"
        );
    }

    /// Contour *order* must not matter — only direction does. Reversing
    /// the list is a different path with the identical winding numbers,
    /// so it must rasterize identically.
    #[test]
    fn fill_quad_polygon_multi_is_indifferent_to_contour_order() {
        let mut contours = ring_contours_fixture();
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_multi(&FULL_40, &contours, Rgba8::BLACK);
        let outer_first = backend.end().expect("end ok");

        contours.reverse();
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_multi(&FULL_40, &contours, Rgba8::BLACK);
        let inner_first = backend.end().expect("end ok");

        assert_eq!(
            outer_first, inner_first,
            "inner-contour-first must rasterize byte-identically"
        );
    }

    /// Two contours wound the *same* way do not make a hole. The
    /// companion to the test above: it establishes that the hole comes
    /// from the reversal specifically, not from merely being in one
    /// path, so `PathKind::ring_contours`' winding contract is load-
    /// bearing and not incidental.
    #[test]
    fn fill_quad_polygon_multi_leaves_no_hole_when_windings_agree() {
        let contours = vec![
            vec![(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)],
            // Same vertices as the fixture's inner square, reversed back
            // into the outer one's own clockwise direction.
            vec![(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)],
        ];
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_multi(&FULL_40, &contours, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 20, 20),
            [0, 0, 0, 255],
            "co-wound contours add to winding number 2, still non-zero, \
             so the interior fills solid"
        );
    }

    /// Every contour is stroked, not just the first — a `donut`'s hole
    /// gets an outline too, since neither of its source sub-paths
    /// carries `stroke=\"false\"`.
    #[test]
    fn stroke_quad_polygon_multi_outlines_the_hole_as_well_as_the_rim() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.stroke_quad_polygon_multi(
            &FULL_40,
            &ring_contours_fixture(),
            Rgba8::BLACK,
            1.0,
            StrokeStyle::default(),
        );
        let buf = backend.end().expect("end ok");
        assert_ne!(
            px(&buf, 20, 10),
            [255, 255, 255, 255],
            "the inner contour's own top edge (local y = -0.5 -> device \
             y = 10) must be stroked"
        );
        assert_eq!(
            px(&buf, 20, 20),
            [255, 255, 255, 255],
            "the hole's interior is not stroked, only its boundary"
        );
    }

    #[test]
    fn stroke_quad_polygon_darkens_the_outline_but_not_the_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(1.0, 1.0), (19.0, 1.0), (19.0, 19.0), (1.0, 19.0)],
        };
        backend.stroke_quad_polygon(
            &axis_aligned,
            &DIAMOND_POINTS,
            Rgba8::BLACK,
            1.0,
            StrokeStyle::default(),
        );
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the corner sits outside even the stroked diamond's outline"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    /// RN-REQ-16 extended to the new polygon kinds: a diamond-shaped quad
    /// (the quad itself already rotated 45 degrees) must produce a
    /// genuinely different result than the same local points mapped onto
    /// that quad's own unrotated AABB — same posture as `fill_quad_ellipse_
    /// uses_the_quads_own_basis_not_its_aabb`.
    #[test]
    fn fill_quad_polygon_uses_the_quads_own_basis_not_its_aabb() {
        let rotated = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon(&rotated, &RIGHT_TRIANGLE_POINTS, Rgba8::BLACK);
        let buf_rotated = backend.end().expect("end ok");

        let aabb = QuadPath {
            corners: [(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon(&aabb, &RIGHT_TRIANGLE_POINTS, Rgba8::BLACK);
        let buf_aabb = backend.end().expect("end ok");

        assert_ne!(
            buf_rotated.pixels, buf_aabb.pixels,
            "a rotated quad's polygon must differ from the identical local \
             points mapped onto its own unrotated bounding box"
        );
    }

    /// The discriminating property for `PathKind::RightTriangle`: half of
    /// the bounding box (the corner diagonally opposite the right angle)
    /// must stay unpainted, proving a genuine triangle rather than the
    /// full quad.
    #[test]
    fn fill_quad_polygon_right_triangle_leaves_the_far_corner_unpainted() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_polygon(&axis_aligned, &RIGHT_TRIANGLE_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        // RIGHT_TRIANGLE_POINTS = top-left, bottom-left, bottom-right --
        // the top-right corner is the one corner outside the triangle.
        assert_eq!(
            px(&buf, 19, 0),
            [255, 255, 255, 255],
            "the top-right corner, opposite the triangle's hypotenuse, must \
             stay unpainted"
        );
        assert_eq!(
            px(&buf, 1, 18),
            [0, 0, 0, 255],
            "near the bottom-left (inside the triangle) must be painted"
        );
    }

    /// The discriminating property for `PathKind::Triangle` (apex-center):
    /// both top corners (outside the triangle — only the apex touches the
    /// top edge) stay unpainted, while the apex area and the base are.
    #[test]
    fn fill_quad_polygon_triangle_leaves_both_top_corners_unpainted() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let axis_aligned = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        backend.fill_quad_polygon(&axis_aligned, &TRIANGLE_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the top-left corner is outside the apex-centered triangle"
        );
        assert_eq!(
            px(&buf, 19, 0),
            [255, 255, 255, 255],
            "the top-right corner is outside the apex-centered triangle"
        );
        assert_eq!(
            px(&buf, 10, 18),
            [0, 0, 0, 255],
            "the base's own center (near the bottom edge) must be painted"
        );
    }

    /// [`RasterBackend::fill_triangle`]'s own discriminating property,
    /// proven directly against the new primitive (not via a quad-mapped
    /// local-point list the way [`fill_quad_polygon_triangle_leaves_
    /// both_top_corners_unpainted`] one layer up already does) -- an
    /// upward-pointing triangle whose only contact with the bounding
    /// box's own top edge is its single tip, so both top corners must
    /// stay unpainted while the base's own center fills.
    #[test]
    fn fill_triangle_paints_only_inside_the_triangle_not_its_bounding_box() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_triangle([(10.0, 0.0), (0.0, 19.0), (19.0, 19.0)], Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the bounding box's top-left corner is outside the triangle -- \
             only the tip touches the top edge"
        );
        assert_eq!(
            px(&buf, 19, 0),
            [255, 255, 255, 255],
            "the bounding box's top-right corner is outside the triangle"
        );
        assert_eq!(
            px(&buf, 10, 15),
            [0, 0, 0, 255],
            "near the base's own center (well inside the triangle) must be \
             painted"
        );
    }

    /// REL-REQ-5 "never fabricate a plausible-but-wrong answer": three
    /// collinear points enclose zero area, so this must paint nothing
    /// rather than panic or paint some arbitrary fallback shape --
    /// [`triangle_path`]'s own doc comment for why `PathBuilder::finish`
    /// already degrades this correctly with no extra check needed.
    #[test]
    fn fill_triangle_with_collinear_points_paints_nothing() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_triangle([(0.0, 10.0), (10.0, 10.0), (19.0, 10.0)], Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert!(
            buf.pixels
                .chunks_exact(4)
                .all(|p| p == [255, 255, 255, 255]),
            "three collinear points enclose zero area -- nothing should paint"
        );
    }

    #[test]
    fn fill_quad_polygon_gradient_paints_only_inside_the_polygon() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 128,
                        g: 128,
                        b: 128,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0,
            scaled: false,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_gradient(&quad, &DIAMOND_POINTS, &gradient);
        let buf = backend.end().expect("end ok");

        assert_ne!(
            px(&buf, 20, 20),
            [255, 255, 255, 255],
            "the diamond's own center must be painted"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, outside the diamond, stays unpainted"
        );
    }

    /// The "overwriting an already-populated value" test-coverage
    /// discipline this project's own standing rules require, applied here:
    /// paint the *full quad* a distinct color first (simulating some
    /// earlier paint step this shape's own polygon fill must correctly
    /// composite over), then fill the inscribed diamond in a second
    /// color — the region *inside* the diamond must show the new color
    /// (a real overwrite, not merely "paints onto a blank/background
    /// canvas"), while the region *outside* the diamond but still inside
    /// the quad must keep showing the first color untouched.
    #[test]
    fn fill_quad_polygon_overwrites_already_painted_pixels_inside_but_not_outside() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        let quad = QuadPath {
            corners: [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        };
        let red = Rgba8 {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        backend.fill_quad(&quad, red);
        backend.fill_quad_polygon(&quad, &DIAMOND_POINTS, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 10, 10),
            [0, 0, 0, 255],
            "inside the diamond, the second fill must overwrite the first \
             (red) fill with black, not leave the old color showing through"
        );
        assert_eq!(
            px(&buf, 0, 0),
            [255, 0, 0, 255],
            "the corner, outside the diamond but inside the quad, must \
             keep showing the first fill's red — the polygon fill must not \
             touch pixels outside its own true outline"
        );
    }

    /// [`fill_quad_ellipse_image_paints_only_inside_the_inscribed_ellipse`]'s
    /// own straight-edge-polygon sibling: closes the "picture shape marked
    /// with a straight-edge preset paints as a full rectangle" gap
    /// [`RasterBackend::fill_quad_image`]'s own doc comment names for
    /// `PathKind::Triangle` (this round's real fixture, `lo_sd_tdf134174.
    /// pptx`, is exactly this case) and every other straight-edge preset
    /// sharing the same primitive — `RasterBackend::fill_quad_polygon_image`
    /// must sample the identical image content (same corner-mapped
    /// `Pattern`) but clip it to the polygon, not the raw quad.
    #[test]
    fn fill_quad_polygon_image_paints_only_inside_the_triangle_not_the_full_quad() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_image(&quad, &TRIANGLE_POINTS, &image);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 20, 35),
            [255, 0, 0, 255],
            "near the base's own center (well inside the apex-centered \
             triangle) must be painted with the image's own color"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's top-left corner is outside the apex-centered \
             triangle (only the apex touches the top edge) and must stay \
             unpainted -- proves this is genuinely clipped, not the full \
             rectangular quad fill_quad_image itself paints"
        );
        assert_eq!(
            px(&buf, 38, 1),
            [255, 255, 255, 255],
            "the quad's top-right corner is likewise outside the triangle \
             and must stay unpainted"
        );
    }

    /// [`fill_quad_image_maps_correctly_onto_a_rotated_quad_not_just_its_
    /// aabb`]'s own polygon-clipped sibling (RN-REQ-16 extended to
    /// `fill_quad_polygon_image`): proves the clip uses `quad`'s true
    /// rotated parallelogram, not the polygon mapped onto `quad`'s own
    /// unrotated AABB, *and* that within that rotated quad the clip is
    /// still the genuine polygon, not the whole rotated quad. Uses a
    /// diamond-shaped quad (a square rotated 45 degrees, the identical
    /// quad `fill_quad_polygon_uses_the_quads_own_basis_not_its_aabb`
    /// already uses for the non-image case) with `RIGHT_TRIANGLE_POINTS`
    /// (local top-left/bottom-left/bottom-right -- deliberately omitting
    /// the quad's own top-right-mapped local corner) inscribed in it, so
    /// the resulting device-space triangle is the diamond's lower/right
    /// half, spanning only device-y `10..=16`, excluding the diamond's own
    /// top spike near device-y `4`.
    #[test]
    fn fill_quad_polygon_image_uses_the_quads_own_basis_not_its_aabb() {
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        // Same rotated diamond quad as
        // `fill_quad_polygon_uses_the_quads_own_basis_not_its_aabb`: local
        // (-1,-1)/(1,-1)/(1,1)/(-1,1) -> device (4,10)/(10,4)/(16,10)/
        // (10,16).
        let rotated = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_polygon_image(&rotated, &RIGHT_TRIANGLE_POINTS, &image);
        let buf = backend.end().expect("end ok");

        assert_eq!(
            px(&buf, 4, 4),
            [255, 255, 255, 255],
            "the rotated quad's own AABB corner, outside the diamond \
             entirely, must stay unpainted"
        );
        assert_eq!(
            px(&buf, 10, 5),
            [255, 255, 255, 255],
            "device-(10,5) sits inside the diamond quad itself (which \
             spans device-y 4..=16) but outside the inscribed triangle \
             (which spans only device-y 10..=16, excluding the diamond's \
             own top spike) -- must stay unpainted, proving this is \
             clipped to the true rotated *polygon*, not merely the true \
             rotated quad"
        );
        assert_eq!(
            px(&buf, 10, 12),
            [255, 0, 0, 255],
            "the triangle's own centroid, genuinely inside both the \
             rotated quad and the inscribed triangle, must be painted \
             with the image's own color"
        );
    }

    /// The discriminating property that proves `fill_quad_round_rect`
    /// paints a genuinely rounded rectangle, not just `fill_quad` under a
    /// different name — same shape as `fill_quad_ellipse_paints_the_
    /// inscribed_ellipse_not_the_bounding_rect`'s own test, adapted for a
    /// curved *corner* rather than a whole inscribed ellipse: the quad's
    /// own corner pixel must stay unpainted (cut away by the arc), a
    /// point on the flat edge midpoint (unaffected by any corner) must be
    /// painted, and the center must be painted.
    #[test]
    fn fill_quad_round_rect_paints_rounded_corners_not_the_bounding_rect() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        // adj = 0.25 (ECMA `adj/100000` fraction) on a 40x40 square ->
        // radius = 0.25 * 40 = 10px.
        backend.fill_quad_round_rect(&quad, 0.25, Rgba8::BLACK);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the quad's own corner pixel is cut away by the rounded arc"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "still well outside the arc (distance ~12.7 from the 10px-\
             radius corner's own center at (10,10), a ~2.7px margin past \
             the boundary -- not just the single extreme (0,0) pixel)"
        );
        assert_eq!(
            px(&buf, 20, 1),
            [0, 0, 0, 255],
            "the top edge's own midpoint, far from any corner, must be \
             painted -- proves this isn't just an inscribed ellipse/circle \
             under a different name"
        );
        assert_eq!(
            px(&buf, 20, 20),
            [0, 0, 0, 255],
            "the shape's center must be painted"
        );
    }

    #[test]
    fn stroke_quad_round_rect_darkens_the_outline_but_not_the_corner() {
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        let quad = QuadPath {
            corners: [(1.0, 1.0), (39.0, 1.0), (39.0, 39.0), (1.0, 39.0)],
        };
        backend.stroke_quad_round_rect(&quad, 0.25, Rgba8::BLACK, 1.0, StrokeStyle::default());
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the corner sits outside even the stroked outline's own cut arc"
        );
        let has_non_white = buf
            .pixels
            .chunks_exact(4)
            .any(|p| p != [255, 255, 255, 255]);
        assert!(has_non_white, "stroking should darken at least one pixel");
    }

    #[test]
    fn fill_quad_round_rect_gradient_paints_only_inside_the_rounded_corner() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let gradient = LinearGradient {
            stops: vec![
                GradientStop {
                    pos: 0,
                    color: Rgba8::BLACK,
                },
                GradientStop {
                    pos: 100_000,
                    color: Rgba8 {
                        r: 128,
                        g: 128,
                        b: 128,
                        a: 255,
                    },
                },
            ],
            angle_60000ths: 0,
            scaled: false,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect_gradient(&quad, 0.25, &gradient);
        let buf = backend.end().expect("end ok");
        assert_ne!(
            px(&buf, 20, 20),
            [255, 255, 255, 255],
            "the shape's own center must be painted"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "the quad's corner, cut away by the rounded arc, stays unpainted"
        );
    }

    /// RN-REQ-16 for `RoundRect`: a rotated quad's rounded corners must be
    /// driven by the quad's own true (slanted) basis vectors, not by its
    /// axis-aligned bounding box — same discriminating technique
    /// `fill_quad_ellipse_uses_the_quads_own_basis_not_its_aabb` already
    /// established (a concrete pixel-buffer divergence between a rotated
    /// quad and its own unrotated AABB, not a hand-derived trig oracle).
    #[test]
    fn fill_quad_round_rect_uses_the_quads_own_basis_not_its_aabb() {
        let diamond = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect(&diamond, 0.25, Rgba8::BLACK);
        let buf_diamond = backend.end().expect("end ok");

        let aabb = QuadPath {
            corners: [(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect(&aabb, 0.25, Rgba8::BLACK);
        let buf_aabb = backend.end().expect("end ok");

        assert_ne!(
            buf_diamond.pixels, buf_aabb.pixels,
            "a rotated quad's own rounded rectangle must differ from the \
             rounded rectangle painted in its own unrotated bounding box"
        );
    }

    /// The central correctness claim `quad_round_rect_path`'s own doc
    /// comment argues for (the reason this preset needs an *anisotropic*
    /// per-axis local radius, not a single fixed one): the painted corner
    /// radius, in device px, is driven by `min(w, h)` — ECMA-376's own
    /// formula — the *same* physical radius regardless of which side
    /// happens to be shorter. A wide (80x40) and a tall (40x80) rectangle
    /// at the identical `adj` both get a 20px radius (`0.5 * min(w,h)`),
    /// so the identical small offsets from each one's own top-left corner
    /// must paint identically in both — a bug that swapped, or otherwise
    /// mishandled, which quad axis divides which radius term would very
    /// plausibly pass one orientation and fail the other, unlike this
    /// test, which requires both to agree.
    #[test]
    fn fill_quad_round_rect_radius_follows_min_dimension_regardless_of_orientation() {
        let wide = QuadPath {
            corners: [(0.0, 0.0), (80.0, 0.0), (80.0, 40.0), (0.0, 40.0)],
        };
        let tall = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 80.0), (0.0, 80.0)],
        };
        for (name, quad) in [("wide", wide), ("tall", tall)] {
            let mut backend = TinySkiaBackend::default();
            backend.begin(80, 80, Rgba8::WHITE).expect("alloc ok");
            // adj = 0.5, ECMA's own documented maximum -> radius =
            // 0.5 * min(80, 40) = 20px in both orientations.
            backend.fill_quad_round_rect(&quad, 0.5, Rgba8::BLACK);
            let buf = backend.end().expect("end ok");
            assert_eq!(
                px(&buf, 20, 3),
                [0, 0, 0, 255],
                "{name}: 3px below the top edge, directly under the 20px-radius \
                 corner's own center column -- well inside a true 20px circle"
            );
            assert_eq!(
                px(&buf, 1, 1),
                [255, 255, 255, 255],
                "{name}: the quad's own extreme corner pixel, well outside a \
                 true 20px circle centered at (20,20)"
            );
        }
    }

    /// [`fill_quad_round_rect_paints_rounded_corners_not_the_bounding_
    /// rect`]'s own image-fill sibling, same relationship as
    /// [`fill_quad_polygon_image_paints_only_inside_the_triangle_not_the_
    /// full_quad`] has to `fill_quad_polygon`'s own discriminating test:
    /// closes the "picture shape marked `prstGeom=\"roundRect\"` paints as
    /// a full rectangle" gap `RasterBackend::fill_quad_image`'s own doc
    /// comment used to name (this round's real fixture,
    /// `lo_oox_preset-adjust-value.pptx`, is exactly this case) —
    /// `RasterBackend::fill_quad_round_rect_image` must sample the
    /// identical image content (same corner-mapped `Pattern`) but clip it
    /// to the rounded rectangle, not the raw quad.
    #[test]
    fn fill_quad_round_rect_image_paints_only_inside_the_rounded_corner_not_the_full_quad() {
        let quad = QuadPath {
            corners: [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)],
        };
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(40, 40, Rgba8::WHITE).expect("alloc ok");
        // adj = 0.25 (ECMA `adj/100000` fraction) on a 40x40 square ->
        // radius = 0.25 * 40 = 10px, the identical geometry
        // `fill_quad_round_rect_paints_rounded_corners_not_the_bounding_
        // rect` uses for its own non-image case.
        backend.fill_quad_round_rect_image(&quad, 0.25, &image);
        let buf = backend.end().expect("end ok");
        assert_eq!(
            px(&buf, 0, 0),
            [255, 255, 255, 255],
            "the quad's own corner pixel is cut away by the rounded arc \
             and must stay unpainted -- proves this is genuinely clipped, \
             not the full rectangular quad fill_quad_image itself paints"
        );
        assert_eq!(
            px(&buf, 1, 1),
            [255, 255, 255, 255],
            "still well outside the arc (distance ~12.7 from the 10px-\
             radius corner's own center at (10,10), a ~2.7px margin past \
             the boundary -- not just the single extreme (0,0) pixel)"
        );
        assert_eq!(
            px(&buf, 20, 1),
            [255, 0, 0, 255],
            "the top edge's own midpoint, far from any corner, must be \
             painted with the image's own color -- proves this isn't just \
             an inscribed ellipse under a different name"
        );
        assert_eq!(
            px(&buf, 20, 20),
            [255, 0, 0, 255],
            "the shape's center must be painted with the image's own color"
        );
    }

    /// RN-REQ-16 for `RoundRect`'s image-fill variant, same discriminating
    /// technique [`fill_quad_round_rect_uses_the_quads_own_basis_not_its_
    /// aabb`] already established for the non-image case: a rotated quad's
    /// own rounded-corner image clip must be driven by the quad's true
    /// (slanted) basis vectors, not by its axis-aligned bounding box.
    #[test]
    fn fill_quad_round_rect_image_uses_the_quads_own_basis_not_its_aabb() {
        let image = ImagePaint {
            width: 2,
            height: 2,
            premultiplied_rgba: vec![
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
                255, 0, 0, 255, //
            ],
            crop: ImageCrop::NONE,
            tile_px: None,
        };
        let diamond = QuadPath {
            corners: [(4.0, 10.0), (10.0, 4.0), (16.0, 10.0), (10.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect_image(&diamond, 0.25, &image);
        let buf_diamond = backend.end().expect("end ok");

        let aabb = QuadPath {
            corners: [(4.0, 4.0), (16.0, 4.0), (16.0, 16.0), (4.0, 16.0)],
        };
        let mut backend = TinySkiaBackend::default();
        backend.begin(20, 20, Rgba8::WHITE).expect("alloc ok");
        backend.fill_quad_round_rect_image(&aabb, 0.25, &image);
        let buf_aabb = backend.end().expect("end ok");

        assert_ne!(
            buf_diamond.pixels, buf_aabb.pixels,
            "a rotated quad's own rounded-corner image clip must differ \
             from the rounded-corner image clip painted in its own \
             unrotated bounding box"
        );
    }

    /// The four `textDeflateInflate` envelope curves, checked against the
    /// ink extents PowerPoint itself produced for `Test_Examples/pptx/
    /// lo_oox_tdf139618_WordArtBitmapFill.pptx` slide 1.
    ///
    /// The shape's rect there is 7200000 x 4320000 EMU = 755.9 x 453.5 px
    /// at 96 DPI, with its top edge at y = 75.6, and the warp authors
    /// `adj = 24108`. Measured ink in `ppt_png/
    /// lo_oox_tdf139618_WordArtBitmapFill.png`: band 0's own lower edge
    /// sits at row 161 mid-rect, band 1's upper edge at 208 mid-rect and
    /// 316 at x = 90, and its lower edge at 529 -- so the curves are
    /// checked to within a pixel of PowerPoint, not merely against
    /// themselves.
    #[test]
    fn text_warp_deflate_inflate_envelope_matches_powerpoints_own_ink_extents() {
        const RECT_TOP: f32 = 75.6;
        const W: f32 = 755.9;
        const H: f32 = 453.5;
        let band = |band| TextWarpBand {
            preset: TextWarpPreset::DeflateInflate,
            adj: 24_108,
            band,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let centre = W / 2.0;
        let (upper0, lower0) = band(0).envelope_at(centre, W, H);
        assert!(
            (RECT_TOP + upper0 - 75.6).abs() < 1.0,
            "band 0's upper edge is the rect's own top edge: {upper0}"
        );
        assert!(
            (RECT_TOP + lower0 - 161.0).abs() < 2.0,
            "band 0's lower edge mid-rect must land on PowerPoint's own              row 161, got {}",
            RECT_TOP + lower0
        );
        let (upper1, lower1) = band(1).envelope_at(centre, W, H);
        assert!(
            (RECT_TOP + upper1 - 208.0).abs() < 2.0,
            "band 1's upper edge mid-rect must land on PowerPoint's own              row 208, got {}",
            RECT_TOP + upper1
        );
        assert!(
            (RECT_TOP + lower1 - 529.0).abs() < 2.0,
            "band 1's lower edge is the rect's own bottom edge (row 529),              got {}",
            RECT_TOP + lower1
        );
        // x = 90 device px is 14.4 px into the rect -- the point the
        // measurement pins the curve's own left-hand rise at.
        let (upper1_left, _) = band(1).envelope_at(90.0 - RECT_TOP, W, H);
        assert!(
            (RECT_TOP + upper1_left - 316.0).abs() < 2.0,
            "band 1's upper edge near the rect's left edge must land on              PowerPoint's own row 316, got {}",
            RECT_TOP + upper1_left
        );
    }

    /// Every shape on `lo_sd_tdf114848` slide 2 sits in the same rect
    /// size, which is what lets one constant serve all six presets'
    /// checks below.
    const SLIDE2_W: f32 = 296.70;
    const SLIDE2_H: f32 = 96.94;

    fn slide2_band(preset: TextWarpPreset, adj: i32, t: f32) -> (f32, f32) {
        TextWarpBand {
            preset,
            adj,
            band: 0,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        }
        .envelope_at(t * SLIDE2_W, SLIDE2_W, SLIDE2_H)
    }

    /// `textTriangle` and `textTriangleInverted`, against the stems of a row of capital H's PowerPoint itself laid out in a 700 x 300 px frame
    /// (`tools/ppt-calibration/gen_warp_decks.py` + `report_warp_envelope.py`: the flat tops and bottoms of the stems ARE the envelope). Every pair
    /// is `(x / w, edge / h)` read from the export; the stems quantise `h` to a third of a percent.
    #[test]
    fn triangle_envelopes_match_the_stems_powerpoint_laid_out() {
        const W: f32 = 700.0;
        const H: f32 = 300.0;
        let edge = |preset, adj, t: f32| {
            TextWarpBand {
                preset,
                adj,
                band: 0,
                align: TextWarpAlign::Centre,
                frame_emu: (0, 0),
            }
            .envelope_at(t * W, W, H)
        };
        let near = |got: f32, want: f32, what: &str| {
            assert!(
                (got / H - want).abs() < 0.006,
                "{what}: {} h, PowerPoint's {want} h",
                got / H
            );
        };
        // `textTriangleInverted`: flat top, bottom a point -- `a` of the height at either side edge, the whole height at the centre.
        for (adj, t, bottom) in [
            (50_000, 0.1179, 0.6167),
            (50_000, 0.4279, 0.9267),
            (50_000, 0.6764, 0.8233),
            (50_000, 0.9864, 0.5133),
            (25_000, 0.1079, 0.4133),
            (25_000, 0.2179, 0.5767),
            (25_000, 0.5664, 0.9000),
            (25_000, 0.8779, 0.4333),
            (75_000, 0.0693, 0.7867),
            (75_000, 0.2064, 0.8533),
            (75_000, 0.7793, 0.8600),
            (0, 0.4193, 0.8400),
            (0, 0.7121, 0.5767),
            (100_000, 0.4136, 1.0),
        ] {
            let (top, lower) = edge(TextWarpPreset::TriangleInverted, adj, t);
            assert_eq!(top, 0.0, "inverted top at adj {adj}");
            near(lower, bottom, &format!("inverted bottom, adj {adj}, t {t}"));
        }
        // `textTriangle`: flat bottom, top a tent -- `a` of the height down at either side edge, flush with the rect at the centre.
        for (adj, t, top) in [
            (50_000, 0.0693, 0.4300),
            (50_000, 0.2064, 0.2933),
            (50_000, 0.3236, 0.1767),
            (50_000, 0.6221, 0.1233),
            (50_000, 0.8979, 0.4000),
            (25_000, 0.1707, 0.1667),
            (25_000, 0.4136, 0.0433),
            (25_000, 0.8979, 0.2000),
            (75_000, 0.2050, 0.4433),
        ] {
            let (upper, lower) = edge(TextWarpPreset::Triangle, adj, t);
            near(upper, top, &format!("triangle top, adj {adj}, t {t}"));
            assert_eq!(lower, H, "triangle bottom at adj {adj}");
        }
        // Past the rect's edge the point keeps going (extrapolated, like every envelope here), never clamped into a kink.
        let (_, below) = edge(TextWarpPreset::TriangleInverted, 50_000, -0.1);
        assert!(
            below < 0.5 * H,
            "the bottom edge keeps falling away past the left edge: {below}"
        );
    }

    /// The four wave presets' and the two can presets' envelopes, against the ends of the sixteen upright bars PowerPoint itself warped in the rect `lo_sd_tdf114848`
    /// slide 2 gives each of them (296.70 x 96.94 px, default `adj`; `report_warp_bars.py`). Every row is a bar side: `(x / w, top / h, bottom / h)` read off the export.
    #[test]
    fn wave_and_can_envelopes_match_the_bars_powerpoint_warped() {
        for (preset, adj, sides) in [
            (
                TextWarpPreset::Wave1,
                12_500,
                [
                    (0.0632, 0.0623, 0.8125),
                    (0.1917, 0.0078, 0.7557),
                    (0.3552, 0.0427, 0.7927),
                    (0.5144, 0.1350, 0.8854),
                    (0.6783, 0.2229, 0.9729),
                    (0.8405, 0.2402, 0.9903),
                    (0.9366, 0.1916, 0.9414),
                ],
            ),
            (
                TextWarpPreset::Wave2,
                12_500,
                [
                    (0.0632, 0.1907, 0.9409),
                    (0.1917, 0.2450, 0.9955),
                    (0.3552, 0.2101, 0.9587),
                    (0.5144, 0.1185, 0.8673),
                    (0.6783, 0.0303, 0.7794),
                    (0.8405, 0.0119, 0.7627),
                    (0.9366, 0.0624, 0.8117),
                ],
            ),
            (
                TextWarpPreset::DoubleWave1,
                6_250,
                [
                    (0.0640, 0.0128, 0.8884),
                    (0.1934, 0.0302, 0.9046),
                    (0.3552, 0.1191, 0.9925),
                    (0.5140, 0.0477, 0.9231),
                    (0.6787, 0.0237, 0.8971),
                    (0.8384, 0.1119, 0.9874),
                    (0.9361, 0.1156, 0.9921),
                ],
            ),
            (
                TextWarpPreset::Wave4,
                6_250,
                [
                    (0.0640, 0.1156, 0.9900),
                    (0.1934, 0.0975, 0.9730),
                    (0.3551, 0.0092, 0.8848),
                    (0.5140, 0.0802, 0.9543),
                    (0.6787, 0.1055, 0.9789),
                    (0.8384, 0.0161, 0.8906),
                    (0.9361, 0.0116, 0.8883),
                ],
            ),
            (
                TextWarpPreset::CanUp,
                85_714,
                [
                    (0.0607, 0.0764, 0.9331),
                    (0.1900, 0.0331, 0.8888),
                    (0.3535, 0.0073, 0.8665),
                    (0.5153, 0.0026, 0.8588),
                    (0.6817, 0.0141, 0.8665),
                    (0.8439, 0.0410, 0.8977),
                    (0.9408, 0.0765, 0.9338),
                ],
            ),
            (
                TextWarpPreset::CanDown,
                14_286,
                [
                    (0.0607, 0.0701, 0.9265),
                    (0.1900, 0.1144, 0.9701),
                    (0.3535, 0.1367, 0.9959),
                    (0.5152, 0.1444, 1.0007),
                    (0.6817, 0.1367, 0.9891),
                    (0.8439, 0.1051, 0.9623),
                    (0.9407, 0.0690, 0.9266),
                ],
            ),
        ] {
            for (t, top, bottom) in sides {
                let (upper, lower) = slide2_band(preset, adj, t);
                // a third of a pixel of measurement and a fifth of model: 0.8 px
                assert!(
                    (upper / SLIDE2_H - top).abs() < 0.008,
                    "{preset:?} top at {t}: {} h, PowerPoint's {top} h",
                    upper / SLIDE2_H
                );
                assert!(
                    (lower / SLIDE2_H - bottom).abs() < 0.008,
                    "{preset:?} bottom at {t}: {} h, PowerPoint's {bottom} h",
                    lower / SLIDE2_H
                );
            }
        }
        // the two double waves run two periods: the second repeats the first
        for preset in [TextWarpPreset::DoubleWave1, TextWarpPreset::Wave4] {
            let (_, first) = slide2_band(preset, 6_250, 0.2);
            let (_, second) = slide2_band(preset, 6_250, 0.7);
            assert!((first - second).abs() < 0.01, "{preset:?} second period");
        }
        // an `adj` past ECMA's pin is pinned: a wave's band never crosses itself, a can's band is never under two thirds of the rect
        let (upper, lower) = slide2_band(TextWarpPreset::Wave1, 90_000, 0.0);
        assert!((upper - 0.2 * SLIDE2_H).abs() < 0.01 && (lower - 0.8 * SLIDE2_H).abs() < 0.01);
        let (upper, lower) = slide2_band(TextWarpPreset::CanUp, 30_000, 0.5);
        assert!(
            (lower - upper - SLIDE2_H * 2.0 / 3.0).abs() < 0.01,
            "{upper} .. {lower}"
        );
        // past the rect's own edges a can has no arc: the band stays where it ends
        let (inside, _) = slide2_band(TextWarpPreset::CanUp, 85_714, 0.0);
        let (outside, _) = slide2_band(TextWarpPreset::CanUp, 85_714, -0.1);
        assert!((inside - outside).abs() < 0.01);
    }

    /// Every wave and can preset's band keeps a constant height across the whole rect -- the curves translate the band, they do not squeeze it: three quarters of the
    /// rect for the one-period waves, seven eighths for the two-period ones, six sevenths for the cans.
    #[test]
    fn text_warp_wave_and_can_bands_keep_a_constant_height() {
        for (preset, adj, expect) in [
            (TextWarpPreset::Wave1, 12_500, 0.750 * SLIDE2_H),
            (TextWarpPreset::Wave2, 12_500, 0.750 * SLIDE2_H),
            (TextWarpPreset::DoubleWave1, 6_250, 0.875 * SLIDE2_H),
            (TextWarpPreset::Wave4, 6_250, 0.875 * SLIDE2_H),
            (TextWarpPreset::CanUp, 85_714, 0.857_14 * SLIDE2_H),
            (TextWarpPreset::CanDown, 14_286, 0.857_14 * SLIDE2_H),
        ] {
            for i in 0..=20u8 {
                let t = f32::from(i) / 20.0;
                let (upper, lower) = slide2_band(preset, adj, t);
                assert!(
                    (lower - upper - expect).abs() < 0.01,
                    "{preset:?} at t={t}: height {} want {expect}",
                    lower - upper
                );
            }
        }
    }

    /// The deflate/inflate split is the whole point of the preset: at the
    /// rect's centre the first line is squeezed into far less height than
    /// the second, and towards the edges the two even out.
    #[test]
    fn text_warp_deflate_inflate_squeezes_the_first_band_most_at_the_centre() {
        const W: f32 = 755.9;
        const H: f32 = 453.5;
        let band = |band| TextWarpBand {
            preset: TextWarpPreset::DeflateInflate,
            adj: 24_108,
            band,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let height = |b: TextWarpBand, x: f32| {
            let (u, l) = b.envelope_at(x, W, H);
            l - u
        };
        let centre_top = height(band(0), W / 2.0);
        let centre_bottom = height(band(1), W / 2.0);
        assert!(
            centre_bottom > centre_top * 3.0,
            "mid-rect the inflated band must dwarf the deflated one:              {centre_top} vs {centre_bottom}"
        );
        let edge_top = height(band(0), 0.0);
        assert!(
            edge_top > centre_top * 2.0,
            "the deflated band must open back up towards the rect edge:              {centre_top} at the centre vs {edge_top} at the edge"
        );
    }

    /// [`warp_glyph_path`]'s own contract: a point at the top of the line's box lands on the band's top path, one at the bottom on its bottom path, the frame's width
    /// standing for the line box's (`left`, `width`).
    #[test]
    fn warp_glyph_path_maps_the_line_box_onto_its_band() {
        const W: f32 = 755.9;
        const H: f32 = 453.5;
        let band = TextWarpBand {
            preset: TextWarpPreset::DeflateInflate,
            adj: 24_108,
            band: 1,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let guides = WarpGuides::new(band, W, H);
        // A line box 1000 wide from x = 200 and from y = 300 to y = 400: the frame's centre line is x = 700.
        let line = WarpLineBox {
            left: 200.0,
            width: 1000.0,
            top: 300.0,
            height: 100.0,
            frame_origin: (0.0, 0.0),
        };
        let path = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(700.0, 300.0),
                GlyphPathCommand::MoveTo(700.0, 400.0),
                GlyphPathCommand::MoveTo(700.0, 350.0),
            ],
        };
        let warped = warp_glyph_path(&path, &guides, line);
        let (upper, lower) = band.envelope_at(W / 2.0, W, H);
        match (&warped.commands[0], &warped.commands[1], &warped.commands[2]) {
            (
                GlyphPathCommand::MoveTo(x0, y0),
                GlyphPathCommand::MoveTo(x1, y1),
                GlyphPathCommand::MoveTo(x2, y2),
            ) => {
                // by symmetry the centre of both paths is the centre of the frame
                assert!((x0 - W / 2.0).abs() < 0.05, "{x0}");
                assert!((x1 - W / 2.0).abs() < 0.05, "{x1}");
                assert!((x2 - W / 2.0).abs() < 0.05, "{x2}");
                assert!(
                    (y0 - upper).abs() < 0.05,
                    "box top -> band top: {y0} vs {upper}"
                );
                assert!(
                    (y1 - lower).abs() < 0.05,
                    "box bottom -> band bottom: {y1} vs {lower}"
                );
                let mid = upper + (lower - upper) / 2.0;
                assert!(
                    (y2 - mid).abs() < 0.05,
                    "box middle -> band middle: {y2} vs {mid}"
                );
            }
            other => panic!("unexpected warped commands: {other:?}"),
        }
    }

    /// A degenerate (zero-height or zero-width) line box cannot produce a fraction, so the outline comes back untouched rather than collapsed onto a guide path --
    /// REL-REQ-5: degrade, never fabricate.
    #[test]
    fn warp_glyph_path_leaves_a_degenerate_line_box_untouched() {
        let band = TextWarpBand {
            preset: TextWarpPreset::DeflateInflate,
            adj: 24_108,
            band: 0,
            align: TextWarpAlign::Centre,
            frame_emu: (0, 0),
        };
        let guides = WarpGuides::new(band, 100.0, 100.0);
        let path = GlyphPath {
            commands: vec![GlyphPathCommand::MoveTo(10.0, 20.0)],
        };
        for (width, height) in [(50.0, 0.0), (0.0, 50.0)] {
            let line = WarpLineBox {
                left: 0.0,
                width,
                top: 20.0,
                height,
                frame_origin: (0.0, 0.0),
            };
            assert_eq!(
                warp_glyph_path(&path, &guides, line).commands,
                path.commands
            );
        }
    }

    /// The ink extent a warp band is handed is the curve's own extreme,
    /// not its control polygon's.
    ///
    /// A quadratic whose two endpoints share `y = 0` and whose control
    /// sits at `y = -100` reaches only `-50`: the apex of such a curve is
    /// exactly halfway to the control. Reading the control point instead
    /// would claim twice the ink, and since this number is what the band
    /// map divides by, a line would then paint at half the height its
    /// band leaves it. The cubic arm is checked the same way -- two
    /// controls at `-100` pull the curve to `-75`, three quarters of the
    /// way, not all of it.
    #[test]
    fn glyph_path_vertical_ink_solves_a_curve_rather_than_reading_its_controls() {
        let quad = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 0.0),
                GlyphPathCommand::QuadTo(50.0, -100.0, 100.0, 0.0),
            ],
        };
        let (top, bottom) = glyph_path_vertical_ink(&quad).expect("a drawn curve has ink");
        assert!((top - -50.0).abs() < 1e-3, "quad apex: {top}");
        assert!((bottom - 0.0).abs() < 1e-3, "quad base: {bottom}");

        let cubic = GlyphPath {
            commands: vec![
                GlyphPathCommand::MoveTo(0.0, 0.0),
                GlyphPathCommand::CurveTo(30.0, -100.0, 70.0, -100.0, 100.0, 0.0),
            ],
        };
        let (top, _) = glyph_path_vertical_ink(&cubic).expect("a drawn curve has ink");
        assert!((top - -75.0).abs() < 1e-3, "cubic apex: {top}");
    }

    /// An outline with no drawn segment at all -- what a space, or a
    /// codepoint the face carries no contours for, produces -- reports no
    /// ink rather than a zero-height box at the origin. Its caller treats
    /// that as "leave this run unwarped", which for a run that paints
    /// nothing is also invisible; a `Some((0.0, 0.0))` would instead be a
    /// box to divide by.
    #[test]
    fn glyph_path_vertical_ink_is_none_for_an_outline_that_draws_nothing() {
        assert_eq!(glyph_path_vertical_ink(&GlyphPath::default()), None);
        assert_eq!(
            glyph_path_vertical_ink(&GlyphPath {
                commands: vec![GlyphPathCommand::Close],
            }),
            None
        );
    }

    // -- GlyphZones ---------------------------------------------------------

    /// One delta byte for every covered size: a table that rounds every size
    /// the same way.
    fn flat_deltas(byte: char) -> &'static str {
        Box::leak(
            byte.to_string()
                .repeat(GlyphZones::PPEMS as usize)
                .into_boxed_str(),
        )
    }

    fn zones_of(delta: [char; 4]) -> GlyphZones {
        GlyphZones {
            // 1300/2048 em is a Calibri capital: 15.23 rows at 24 px.
            units: [1300, 956, 1393, 364],
            decoration: [232, 134, 512, 134],
            deltas: [
                flat_deltas(delta[0]),
                flat_deltas(delta[1]),
                flat_deltas(delta[2]),
                flat_deltas(delta[3]),
            ],
            synthetic_bold: false,
        }
    }

    /// The stored byte is `b'3'` plus the hinted height's distance from
    /// `floor(units * size / 2048)`: `'3'` is the floor itself.
    #[test]
    fn glyph_zone_height_is_the_floor_plus_the_stored_delta() {
        let zones = zones_of(['3', '4', '2', '5']);
        // 1300 * 24 / 2048 = 15.23, 956 * 24 / 2048 = 11.2,
        // 1393 * 24 / 2048 = 16.3, 364 * 24 / 2048 = 4.27.
        assert_eq!(zones.height_px(0, 24), 15.0, "'3' is the floor");
        assert_eq!(zones.height_px(1, 24), 12.0, "'4' is one row more: 11 + 1");
        assert_eq!(zones.height_px(2, 24), 15.0, "'2' is one row less: 16 - 1");
        assert_eq!(zones.height_px(3, 24), 6.0, "'5' is two rows more: 4 + 2");
    }

    /// Outside the covered sizes -- below the fonts' own hinting, or past the
    /// table -- the height is the unhinted one, rounded half up, which is also
    /// what a table that is too short for the size falls back to.
    #[test]
    fn glyph_zone_height_outside_the_table_is_the_unhinted_height_rounded() {
        let zones = zones_of(['3'; 4]);
        for ppem in [1u32, 7, 136, 400] {
            for zone in 0..4 {
                let want = (u32::from(zones.units[zone]) * ppem + 1024) / 2048;
                #[allow(clippy::cast_precision_loss)]
                let want = want as f32;
                assert_eq!(
                    zones.height_px(zone, ppem),
                    want,
                    "zone {zone} at {ppem} px"
                );
            }
        }
        // A string shorter than the table reads as "not covered" at the sizes
        // it does not reach, never as a panic.
        let short = GlyphZones {
            units: [1300, 956, 1393, 364],
            decoration: [232, 134, 512, 134],
            deltas: ["3", "3", "3", "3"],
            synthetic_bold: false,
        };
        assert_eq!(short.height_px(0, 20), 13.0, "1300 * 20 / 2048 = 12.7");
    }

    fn strokes_of(decoration: [u16; 4]) -> GlyphZones {
        GlyphZones {
            decoration,
            ..zones_of(['3'; 4])
        }
    }

    /// PowerPoint draws an underline and a strikethrough as WHOLE rows: the face's own table value scaled to the INTEGER em and
    /// rounded half up, never less than one row thick. Read from its export of `tools/ppt-calibration/gen_underline_decks.py`
    /// (every whole em from 8 to 80 px in Arial, Calibri, Times New Roman, Courier New and Cambria, regular and bold), where it
    /// equals Windows' own GDI-compatible metrics (`otmsUnderscorePosition`/`Size`) at all 150 (face, weight, em) points tried.
    /// Arial: underline 217 below the baseline and 150 thick, strike 530 above and 102 thick (units of 1/2048 em).
    #[test]
    fn a_decoration_stroke_is_the_faces_table_scaled_to_the_integer_em_and_rounded_half_up() {
        let arial = strokes_of([217, 150, 530, 102]);
        // 11 pt is an em of 15 px: the underline's top 1.59 -> 2 rows down, 1.10 -> 1 row thick.
        assert_eq!(arial.underline_rows(15), (2, 1));
        // 18 pt, 24 px: 2.54 -> 3 and 1.76 -> 2; the strike 6.21 -> 6 above, 1.19 -> 1 thick.
        assert_eq!(arial.underline_rows(24), (3, 2));
        assert_eq!(arial.strikeout_rows(24), (6, 1));
        // 44 pt, 59 px (58.67 rounded): 6.25 -> 6 and 4.32 -> 4; the strike 15.27 -> 15, 2.94 -> 3.
        assert_eq!(arial.underline_rows(59), (6, 4));
        assert_eq!(arial.strikeout_rows(59), (15, 3));
        // 54 pt, 72 px: 7.63 -> 8 and 5.27 -> 5; strike 18.63 -> 19 and 3.59 -> 4.
        assert_eq!(arial.underline_rows(72), (8, 5));
        assert_eq!(arial.strikeout_rows(72), (19, 4));
        // Arial Bold's thicker stroke (215): 6.16 -> 6 rows at 59 px.
        assert_eq!(strokes_of([217, 215, 530, 102]).underline_rows(59), (6, 6));
        // A stroke that rounds to nothing is still a row (Times New Roman's 100 at 8 px is 0.39).
        assert_eq!(strokes_of([223, 100, 530, 102]).underline_rows(8), (1, 1));
        assert_eq!(strokes_of([223, 100, 530, 102]).strikeout_rows(8), (2, 1));
    }

    #[test]
    fn a_decoration_stroke_does_not_overflow_for_an_absurd_size() {
        let rows = strokes_of([217, 150, 530, 102]).underline_rows(u32::MAX);
        assert!(rows.0 > 400_000_000 && rows.1 > 300_000_000, "{rows:?}");
    }

    #[test]
    fn glyph_zone_height_does_not_overflow_for_an_absurd_size() {
        let zones = zones_of(['3'; 4]);
        let huge = zones.height_px(0, u32::MAX);
        assert!(huge.is_finite() && huge > 2.0e9);
    }

    /// Above the hinting threshold nothing is rounded and nothing is looked up: the
    /// height is `units * ppem / 2048` at the exact, fractional em.
    #[test]
    fn natural_zone_heights_are_the_units_at_the_exact_em_and_not_rounded() {
        let zones = zones_of(['3'; 4]);
        // Calibri's capital, 1300 units: 25.390625 at 40 px, 21.1567 at 33.33.
        assert!((zones.natural_height_px(0, 40.0) - 25.390_625).abs() < 1e-5);
        assert!((zones.natural_height_px(0, 33.33) - 21.156_74).abs() < 1e-4);
        // The four zones are their own units.
        assert!((zones.natural_height_px(1, 64.0) - 956.0 / 32.0).abs() < 1e-4);
        assert!((zones.natural_height_px(2, 64.0) - 1393.0 / 32.0).abs() < 1e-4);
        assert!((zones.natural_height_px(3, 64.0) - 364.0 / 32.0).abs() < 1e-4);
        // The table's hinted bytes play no part in it.
        let other = zones_of(['9'; 4]);
        assert_eq!(
            zones.natural_height_px(0, 41.7),
            other.natural_height_px(0, 41.7)
        );
    }

    /// The measured edge of PowerPoint's hinting: a 22.1 pt em (29.47 px) is still on
    /// whole rows, a 22.2 pt one (29.60 px) is not.
    #[test]
    fn the_hinting_threshold_sits_between_the_last_hinted_and_first_unhinted_measured_sizes() {
        let px = |pt: f32| pt * 96.0 / 72.0;
        assert!(px(22.1) < GlyphZones::HINTED_BELOW_PPEM);
        assert!(px(22.2) >= GlyphZones::HINTED_BELOW_PPEM);
        // Sizes the rounded em decides the same way.
        assert_eq!(GlyphZones::HINTED_BELOW_PPEM.round(), 30.0);
    }
}
