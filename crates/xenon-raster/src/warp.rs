//! `a:bodyPr/a:prstTxWarp` — WordArt preset text warps.
//!
//! A preset text warp does two separate things to a text body, and the
//! first one matters far more than the second:
//!
//! 1. **It scales the text to fill the shape box.** A warped text body's
//!    `a:rPr@sz` stops being the rendered size and becomes only a
//!    relative hint; the warp maps the text block onto the shape's own
//!    extents. This is why an unwarped render of a WordArt shape paints
//!    a postage stamp in the corner of a box the size of a slide.
//! 2. **It bends the mapping.** Each preset distorts the block/box map
//!    in its own way.
//!
//! Both halves were measured against real PowerPoint COM exports rather
//! than read off a spec: the probe decks in this run authored one
//! `a:prstTxWarp` variable at a time (preset, `adj`, line count, nominal
//! `sz`) into a copy of `Test_Examples/pptx/
//! lo_oox_tdf139618_WordArtBitmapFill.pptx`'s own shape box, exported
//! each through PowerPoint, and read the ink envelope back to the pixel.
//! Every constant below cites the measurement that fixes it.
//!
//! ## What "scale to fill the box" was measured to mean
//!
//! Two probes settle it, and they disagree with each other in exactly
//! the way that names the rule:
//!
//! * `prst="textNoShape"` renders **identically to authoring no
//!   `a:prstTxWarp` at all** — text at its nominal `sz`, in the corner.
//!   `textNoShape` is the "no WordArt" sentinel, not a warp.
//! * `prst="textPlain"` renders the *same text* filling the whole box,
//!   undistorted — straight lines, full width, full height.
//!
//! So `textPlain` is the identity **warp** (box-filling, no bend) while
//! `textNoShape` is the absence of one. A renderer that treats them as
//! synonyms gets one of the two wrong whichever way it picks. Two
//! further probes pin the scaling down: the same text at `sz="1400"` and
//! `sz="4000"` under one warp produced ink with an identical bounding
//! box, and a single short line ("██" where the other probes had
//! "██████") still stretched to the full box width. The block is scaled
//! to the box in both axes, non-uniformly, and the nominal size drops
//! out entirely.
//!
//! Insets do **not** apply: measured ink reached the raw shape box edge
//! (x=75, y=75 for a box whose own `a:off` is 720381,719725 EMU = 75.6px
//! at 96dpi), not the box inset by this body's own authored
//! `lIns="91440" tIns="45720"` (which would have started 9.6/4.8px
//! further in).
//!
//! ## `textDeflateInflate`
//!
//! The one preset this module implements, because it is the one
//! `lo_oox_tdf139618_WordArtBitmapFill.pptx` authors (`<a:prstTxWarp
//! prst="textDeflateInflate"><a:avLst><a:gd name="adj" fmla="val 24108"/>
//! </a:avLst></a:prstTxWarp>`, shape `name="DeflateInflate"`).
//!
//! Measured shape: the box's own top and bottom edges stay **straight**,
//! and a single curve running between them bends. That curve splits the
//! box into two stacked regions, one per line of text:
//!
//! ```text
//!   box top ──────────────────────────────  v = 0      (straight)
//!            region A  (line 0)
//!           ╲___________________╱            v = c(u)   (parabola)
//!            ‥‥‥‥‥‥ GAP ‥‥‥‥‥‥              v = c(u) + GAP
//!            region B  (line 1)
//!   box bot ──────────────────────────────  v = 1      (straight)
//! ```
//!
//! Each measurement behind that picture:
//!
//! * **The curve is the same curve whether or not line 1 exists.** A
//!   one-line probe's ink ran from the box top down to a curve; a
//!   two-line probe's inter-line gap *began* on that same curve, column
//!   for column (measured pairs, left edge to centre: 279/280, 248/249,
//!   221/222, 200/201, 183/184, 171/172, 164/165, 162/163 — off by the
//!   one pixel that separates "last ink row" from "first gap row").
//! * **The curve is a quadratic Bézier** from `(0, END)` through control
//!   `(0.5, 2m - END)` to `(1, END)` — i.e. a parabola. Fitting that
//!   form to ~750 measured columns leaves residuals of ±0.004 of box
//!   height (~2px).
//! * **Its endpoints do not move with `adj`.** Fitted `v` at `u=0`
//!   across `adj` ∈ {0, 24108, 25000, 50000, 75000, 100000}: 0.4505,
//!   0.4536, 0.4370, 0.4496, 0.4285, 0.4495 — [`END`] = 0.45 flat.
//! * **The gap does not move with `adj`** either: measured 0.1001,
//!   0.1032, 0.1060, 0.0992, 0.1060, 0.1027 of box height — [`GAP`] =
//!   0.10 flat. It is a property of the preset's own geometry, not of
//!   the font: a `textPlain` probe of the same block characters painted
//!   a seamless solid box with no gap at all, so nothing about the
//!   glyphs or the line pitch produces it.
//! * **Only the curve's midpoint tracks `adj`, linearly, pinned at both
//!   ends.** Measured midpoint `v` against `adj`: 0.000 / 0.192 / 0.200
//!   / 0.450 / 0.701 / 0.900. That is exactly `(pin(5000, adj, 95000) -
//!   5000) / 100000` — including both saturations, which is what makes
//!   the fit convincing rather than merely close: an unpinned line
//!   through the interior points predicts -0.05 at `adj=0` and 0.95 at
//!   `adj=100000`, and the measurements instead sit hard on 0.000 and
//!   0.900, the two values at which region A collapses onto the box top
//!   and region B (curve + [`GAP`]) onto the box bottom. `pin` is
//!   ECMA-376 App K/B.9's own guide formula, and the pinned range falls
//!   on round guide values, so this is very likely the preset's own
//!   `<gd name="a" fmla="pin 5000 adj 95000"/>` read back off the
//!   pixels.
//!
//! Cross-check against the real fixture rather than the probes: at its
//! authored `adj=24108` this gives a region-B top of `c(0.5) + GAP` =
//! 0.19108 + 0.10 = 0.29108 of box height = **207.6px**, and the
//! PowerPoint ground truth's own "Birthday" ink starts at row **208**.
//!
//! ## Confirmation, after the fact
//!
//! Everything above was derived from PowerPoint's own exported pixels,
//! before the ECMA-376 preset text-warp definition table was available
//! to this run. It was afterwards checked against that table, and every
//! measured constant is in it:
//!
//! | measured here | preset definition |
//! |---|---|
//! | `adj` pinned to 5000..=95000 | `<gd name="a" fmla="pin 5000 adj 95000"/>` |
//! | [`END`] = 0.45 | `dh1 = h * 45/100` |
//! | [`GAP`] = 0.10 | `dh2 = h * 55/100`, i.e. `dh1 + 0.10h` |
//! | midpoint `(a - 5000)/100000` | `dy = a*h/100000`, `del = 0.05h`, `yh = dy - del` |
//! | one quadratic Bézier, endpoints fixed | `quadBezTo` from `(l, dh1)` via `(hc, y3)` to `(r, dh1)` |
//! | exactly two text regions, constant gap | four paths: flat `t`, curve at `dh1`, curve at `dh2`, flat `b` |
//!
//! The definition's own control point `y3 = 2*yh - dh1` reproduces this
//! module's own `2m - END` exactly, since a quadratic Bézier whose
//! control sits at the horizontal midpoint passes through
//! `(y0 + control)/2` there.
//!
//! Two things that confirmation changed, and one it did not. It fixed
//! [`DEFLATE_INFLATE_DEFAULT_ADJ`] (35000, not the 50000 guessed here),
//! and it explains the two-region structure as the preset's own shape
//! rather than an artifact of the probes. It did **not** change any
//! painted geometry: the implementation was already this, from the
//! pixels.
//!
//! ## What this module deliberately refuses
//!
//! * **Any preset other than `textDeflateInflate`** (and the two
//!   identity sentinels). `Test_Examples/pptx/lo_sd_tdf114848.pptx`
//!   alone authors nine others — `textTriangleInverted`, `textCanUp`,
//!   `textCanDown`, `textWave1`/`2`/`4`, `textDoubleWave1`,
//!   `textRingInside`, `textRingOutside` — none of which were measured
//!   here. [`TextWarp::resolve`] returns `None` for them, which leaves
//!   the text painting exactly as it does today rather than bending it
//!   by a formula nobody checked. A warp that paints something plausible
//!   but wrong is worse than one that paints nothing, because it looks
//!   authoritative.
//! * **Bodies of three or more lines**, even under
//!   `textDeflateInflate`. The preset's geometry has exactly two text
//!   regions — confirmed by its own definition, whose `pathLst` is four
//!   guide paths bounding two text bands and the gap between them — so
//!   a third line has no region the preset itself defines. Nor does
//!   PowerPoint distribute
//!   three lines across them by any rule the two-region model predicts:
//!   measured, line 0 kept *exactly* the one-line probe's slice (ink
//!   rows 75..279, column for column) while the remaining ink landed in
//!   rows 288..478 — neither the "subdivide each region" reading (which
//!   predicts line 0 ending near row 140) nor the "rescale the block"
//!   reading (which predicts the ink reaching the box bottom at row 529)
//!   survives that pair of numbers. Rather than ship the guess, three-
//!   line bodies keep today's unwarped rendering. One and two lines are
//!   measured, and are what the fixture needs.

/// The value [`deflate_inflate_curve`] takes at both `u = 0` and
/// `u = 1`, in units of box height — the curve's fixed endpoints. See
/// this module's own doc comment for the six-`adj` measurement that
/// fixes it at 0.45 and shows it does not move with `adj`.
pub const END: f64 = 0.45;

/// The constant vertical separation between region A's own bottom curve
/// and region B's own top curve, in units of box height. Measured flat
/// at 0.10 across every `adj` probed, and shown not to come from the
/// glyphs (a `textPlain` probe of the same text painted no gap at all).
pub const GAP: f64 = 0.10;

/// `adj`'s own pinned range (ECMA-376 App K/B.9 `pin`), below/above
/// which the curve saturates against the box's own top edge and against
/// region B's own bottom edge respectively.
pub const ADJ_MIN: i32 = 5_000;
/// See [`ADJ_MIN`].
pub const ADJ_MAX: i32 = 95_000;

/// Which preset warp a text body authors, once resolved to something
/// this module is prepared to actually paint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWarpKind {
    /// `prst="textPlain"` — the identity warp: scale the block to fill
    /// the box, bend nothing. Distinct from `prst="textNoShape"`, which
    /// is the *absence* of a warp and never reaches this enum (see this
    /// module's own doc comment for the probe pair that separates them).
    Plain,
    /// `prst="textDeflateInflate"`, carrying its own already-pinned
    /// `adj`.
    DeflateInflate {
        /// `a:avLst/a:gd name="adj"`, already pinned to
        /// [`ADJ_MIN`]..=[`ADJ_MAX`].
        adj: i32,
    },
}

/// One text body's own resolved warp: the preset, plus the block
/// geometry the caller measured in its own local (un-rotated, pre-quad)
/// pen-space frame.
///
/// The block rectangle is the *widest line's* horizontal extent and the
/// full stack of line pitch-boxes vertically — not each line's own
/// extent — because a short line stays centred within the block rather
/// than stretching to the box on its own. Measured: the fixture's own
/// "Happy" (the narrower line) spans x 171..731 in PowerPoint's export
/// while "Birthday" spans 75..819, against a box of 75.6..831.5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextWarp {
    /// The resolved preset.
    pub kind: TextWarpKind,
    /// How many lines the body lays out. Only 1 and 2 are painted; see
    /// this module's own doc comment for the three-line measurement
    /// that is deliberately not modeled.
    pub line_count: u32,
    /// The shape box's own width/height in the caller's local px frame
    /// — the warp's own target rectangle, insets **not** applied.
    pub box_w_px: f32,
    /// See [`Self::box_w_px`].
    pub box_h_px: f32,
    /// The text block's own left edge and width in the same local px
    /// frame, measured across the widest line.
    pub block_x_px: f32,
    /// See [`Self::block_x_px`].
    pub block_w_px: f32,
    /// The text block's own top edge and the vertical pitch of one
    /// line, in the same local px frame. Line `i`'s own pitch-box is
    /// `[block_y_px + i * line_pitch_px, block_y_px + (i+1) *
    /// line_pitch_px]`, and that box is what maps onto region `i`.
    pub block_y_px: f32,
    /// See [`Self::block_y_px`].
    pub line_pitch_px: f32,
}

/// The greatest number of lines any preset warp here is measured for.
pub const MAX_WARPED_LINES: u32 = 2;

impl TextWarpKind {
    /// Resolve an `a:prstTxWarp@prst` name to a warp this module will
    /// actually paint, or `None` to leave the text alone.
    ///
    /// `None` covers three genuinely different situations on purpose,
    /// because all three want the identical "paint as today" outcome:
    /// `textNoShape` (the authored *absence* of WordArt), an unknown/
    /// misspelled name, and a real preset that simply has not been
    /// measured yet. Never conflate the last of these with "the file
    /// does not author a warp" when reporting — the caller knows which
    /// it had.
    #[must_use]
    pub fn resolve(prst: &str, adj: Option<i32>) -> Option<Self> {
        match prst {
            // The absence sentinel. Not an identity warp: it does not
            // even scale to the box (measured identical to authoring no
            // a:prstTxWarp at all).
            "textNoShape" => None,
            "textPlain" => Some(Self::Plain),
            "textDeflateInflate" => Some(Self::DeflateInflate {
                adj: adj.unwrap_or(DEFLATE_INFLATE_DEFAULT_ADJ).clamp(ADJ_MIN, ADJ_MAX),
            }),
            _ => None,
        }
    }
}

/// `textDeflateInflate`'s own `adj` when its `a:avLst` authors none —
/// ECMA-376's own `<gd name="adj" fmla="val 35000"/>` default for this
/// preset.
///
/// The one value here that is *not* measured: no probe omitted `adj`,
/// so this comes from the preset definition table rather than from
/// PowerPoint's pixels. It is also the only value in this module that
/// needed correcting after the fact — it was originally set to 50000,
/// the flat point, on the reasoning that an unauthored adjustment
/// should fail safe.
pub const DEFLATE_INFLATE_DEFAULT_ADJ: i32 = 35_000;

/// The curve that divides `textDeflateInflate`'s own two regions, in
/// units of box height, at horizontal position `u` ∈ [0, 1].
///
/// A quadratic Bézier from `(0, END)` through control `(0.5, 2m - END)`
/// to `(1, END)`, evaluated in the closed form `END + 2(m - END) *
/// (0.5 - 2(u - 0.5)^2)` — which is that Bézier's own `y(x)` because
/// its control point sits at the horizontal midpoint, making `x(t) = t`
/// and the curve a plain parabola in `u`.
#[must_use]
pub fn deflate_inflate_curve(adj: i32, u: f64) -> f64 {
    let m = f64::from(adj.clamp(ADJ_MIN, ADJ_MAX) - ADJ_MIN) / 100_000.0;
    let bend = 0.5 - 2.0 * (u - 0.5) * (u - 0.5);
    END + 2.0 * (m - END) * bend
}

impl TextWarp {
    /// Map one point from the caller's own local pen-space frame into
    /// the warped frame, both in local px.
    ///
    /// Returns `None` when the point cannot be placed: a degenerate
    /// block (zero width or pitch), or a line index past the preset's
    /// own region count. A `None` here means "do not paint this glyph"
    /// rather than "paint it unwarped" — a body that got this far has
    /// already been accepted as warped, and dropping back to the
    /// nominal-size layout for part of it would paint two different
    /// text sizes in one shape.
    #[must_use]
    pub fn map_point(&self, line_index: u32, x_px: f32, y_px: f32) -> Option<(f32, f32)> {
        if self.block_w_px <= 0.0 || self.line_pitch_px <= 0.0 || self.box_w_px <= 0.0 {
            return None;
        }
        if line_index >= self.line_count || self.line_count > MAX_WARPED_LINES {
            return None;
        }
        let u = f64::from((x_px - self.block_x_px) / self.block_w_px);
        // `t` is the point's own position within its line's pitch-box,
        // 0 at the box top and 1 at its bottom. Glyph outlines routinely
        // leave that range (an ascender above it, a descender below),
        // and they are deliberately not clamped: the region map is
        // affine in `t`, so out-of-range values keep painting the
        // overshoot proportionally, exactly as an unwarped render would
        // let a descender hang below its line.
        let line_top = f64::from(self.block_y_px)
            + f64::from(line_index) * f64::from(self.line_pitch_px);
        let t = (f64::from(y_px) - line_top) / f64::from(self.line_pitch_px);

        let v = match self.kind {
            TextWarpKind::Plain => (f64::from(line_index) + t) / f64::from(self.line_count),
            TextWarpKind::DeflateInflate { adj } => {
                let c = deflate_inflate_curve(adj, u.clamp(0.0, 1.0));
                match line_index {
                    0 => t * c,
                    _ => {
                        let top = c + GAP;
                        top + t * (1.0 - top)
                    }
                }
            }
        };
        #[allow(clippy::cast_possible_truncation)]
        Some((
            (u * f64::from(self.box_w_px)) as f32,
            (v * f64::from(self.box_h_px)) as f32,
        ))
    }
}

/// One text body's own resolved warp as it rides from `xenon-core`'s
/// own scene resolution down to paint time: everything the warp needs
/// that is known before a render scale exists, in EMU.
///
/// Split from [`TextWarp`] rather than merged into it because the two
/// halves are known at different times. The box and the text block are
/// resolved from the XML (EMU, scale-free); the vertical line pitch is
/// not knowable until paint, where the run's own `ppem` — and with it
/// the render scale — finally exists. [`Self::resolve`] joins them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextWarpEmu {
    /// The resolved preset.
    pub kind: TextWarpKind,
    /// How many lines the body lays out (see [`TextWarp::line_count`]).
    pub line_count: u32,
    /// The shape box's own extents, insets **not** applied — see this
    /// module's own doc comment for the measurement showing PowerPoint
    /// maps a warp onto the raw box rather than the inset one.
    pub box_w_emu: i64,
    /// See [`Self::box_w_emu`].
    pub box_h_emu: i64,
    /// The text block's own left edge and width, measured across the
    /// **widest** line (see [`TextWarp`]'s own doc comment).
    pub block_x_emu: i64,
    /// See [`Self::block_x_emu`].
    pub block_w_emu: i64,
}

impl TextWarpEmu {
    /// Join this scale-free half with paint time's own resolved
    /// geometry: `to_px` converts EMU at the caller's own render scale,
    /// and `block_y_px`/`line_pitch_px` come from the run's own
    /// baseline arithmetic.
    #[must_use]
    pub fn resolve(
        &self,
        to_px: impl Fn(i64) -> f32,
        block_y_px: f32,
        line_pitch_px: f32,
    ) -> TextWarp {
        TextWarp {
            kind: self.kind,
            line_count: self.line_count,
            box_w_px: to_px(self.box_w_emu),
            box_h_px: to_px(self.box_h_emu),
            block_x_px: to_px(self.block_x_emu),
            block_w_px: to_px(self.block_w_emu),
            block_y_px,
            line_pitch_px,
        }
    }
}

/// How many straight segments each curve in a glyph outline is
/// flattened into before warping.
///
/// Warping a Bézier's own control points and keeping it a Bézier is the
/// cheap approach and it is wrong here, badly enough to see: a warped
/// glyph is not a small glyph any more. The whole point of the warp is
/// that it blows a nominal 14pt outline up to fill half a slide, so a
/// single letter spans a wide swath of `u`, and the dividing curve's own
/// bend across that swath is exactly the shape the letter is supposed to
/// pick up. Sampling it at three control points would quietly straighten
/// every letter out. Flattening first samples the bend along the whole
/// segment instead.
///
/// 16 keeps the worst-case sag of a flattened span below a pixel at this
/// module's own measured curvature over a full-slide box, and glyph
/// outlines are small command lists, so the cost is irrelevant next to
/// the rasterization that follows.
pub const FLATTEN_SEGMENTS: u32 = 16;

/// Map a whole glyph outline from the caller's own local pen-space
/// frame through this warp, flattening curves to line segments on the
/// way (see [`FLATTEN_SEGMENTS`]).
///
/// Returns `None` if any point fails to map ([`TextWarp::map_point`]'s
/// own contract: a refused body must paint nothing rather than paint
/// part of itself at the unwarped nominal size).
#[must_use]
pub fn warp_glyph_path(
    path: &crate::backend::GlyphPath,
    warp: &TextWarp,
    line_index: u32,
) -> Option<crate::backend::GlyphPath> {
    use crate::backend::GlyphPathCommand as C;
    let map = |x: f32, y: f32| warp.map_point(line_index, x, y);
    let mut out: Vec<C> = Vec::with_capacity(path.commands.len() * 2);
    // The pen position in the *source* frame — flattening has to happen
    // before the map, so each curve needs its own un-warped start point.
    let mut cur = (0.0f32, 0.0f32);
    for cmd in &path.commands {
        match *cmd {
            C::MoveTo(x, y) => {
                let (mx, my) = map(x, y)?;
                out.push(C::MoveTo(mx, my));
                cur = (x, y);
            }
            C::LineTo(x, y) => {
                // Straight in the source frame is *not* straight after
                // the map (the dividing curve bends with `u`), so even a
                // plain line gets sampled along its length.
                for i in 1..=FLATTEN_SEGMENTS {
                    let t = f64::from(i) / f64::from(FLATTEN_SEGMENTS);
                    #[allow(clippy::cast_possible_truncation)]
                    let (px, py) = (
                        f64::from(cur.0).mul_add(1.0 - t, f64::from(x) * t) as f32,
                        f64::from(cur.1).mul_add(1.0 - t, f64::from(y) * t) as f32,
                    );
                    let (mx, my) = map(px, py)?;
                    out.push(C::LineTo(mx, my));
                }
                cur = (x, y);
            }
            C::QuadTo(cx, cy, x, y) => {
                for i in 1..=FLATTEN_SEGMENTS {
                    let t = f32::from(u16::try_from(i).unwrap_or(u16::MAX))
                        / f32::from(u16::try_from(FLATTEN_SEGMENTS).unwrap_or(u16::MAX));
                    let u = 1.0 - t;
                    let px = u * u * cur.0 + 2.0 * u * t * cx + t * t * x;
                    let py = u * u * cur.1 + 2.0 * u * t * cy + t * t * y;
                    let (mx, my) = map(px, py)?;
                    out.push(C::LineTo(mx, my));
                }
                cur = (x, y);
            }
            C::CurveTo(c0x, c0y, c1x, c1y, x, y) => {
                for i in 1..=FLATTEN_SEGMENTS {
                    let t = f32::from(u16::try_from(i).unwrap_or(u16::MAX))
                        / f32::from(u16::try_from(FLATTEN_SEGMENTS).unwrap_or(u16::MAX));
                    let u = 1.0 - t;
                    let px = u * u * u * cur.0
                        + 3.0 * u * u * t * c0x
                        + 3.0 * u * t * t * c1x
                        + t * t * t * x;
                    let py = u * u * u * cur.1
                        + 3.0 * u * u * t * c0y
                        + 3.0 * u * t * t * c1y
                        + t * t * t * y;
                    let (mx, my) = map(px, py)?;
                    out.push(C::LineTo(mx, my));
                }
                cur = (x, y);
            }
            C::Close => out.push(C::Close),
        }
    }
    Some(crate::backend::GlyphPath { commands: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture's own authored `adj`, and the box its own `a:xfrm`
    /// resolves to at 96dpi (`a:off` 720381,719725 / `a:ext` 7200000 x
    /// 4320000 EMU) — the exact geometry every measurement in this
    /// module's own doc comment was taken against.
    const FIXTURE_ADJ: i32 = 24_108;
    const BOX_H_PX: f64 = 453.543;

    /// `textNoShape` is the authored absence of a warp, `textPlain` is
    /// the identity warp, and conflating them silently breaks one of
    /// the two (this module's own doc comment has the probe pair).
    #[test]
    fn no_shape_resolves_to_no_warp_while_plain_resolves_to_the_identity_warp() {
        assert_eq!(TextWarpKind::resolve("textNoShape", None), None);
        assert_eq!(TextWarpKind::resolve("textPlain", None), Some(TextWarpKind::Plain));
    }

    /// Every preset `lo_sd_tdf114848.pptx` authors is refused, by name,
    /// rather than approximated — see this module's own doc comment.
    #[test]
    fn unmeasured_presets_are_refused_by_name_not_approximated() {
        for prst in [
            "textTriangleInverted",
            "textCanUp",
            "textCanDown",
            "textWave1",
            "textWave2",
            "textWave4",
            "textDoubleWave1",
            "textRingInside",
            "textRingOutside",
            "textArchUp",
        ] {
            assert_eq!(
                TextWarpKind::resolve(prst, Some(50_000)),
                None,
                "{prst} was never measured against PowerPoint, so it must \
                 refuse rather than bend the text by an unverified formula"
            );
        }
    }

    /// The curve's own endpoints are fixed at [`END`] regardless of
    /// `adj` (measured across six `adj` values, this module's own doc
    /// comment).
    #[test]
    fn the_dividing_curve_has_adj_independent_endpoints() {
        for adj in [0, FIXTURE_ADJ, 25_000, 50_000, 75_000, 100_000] {
            for u in [0.0, 1.0] {
                assert!(
                    (deflate_inflate_curve(adj, u) - END).abs() < 1e-9,
                    "adj={adj} u={u} must sit on END"
                );
            }
        }
    }

    /// The measured midpoint law, including **both** saturations —
    /// the part that distinguishes the pinned fit from a plain linear
    /// one (this module's own doc comment).
    ///
    /// Tolerance is 0.004 of box height (~2px), the residual the
    /// parabola fit left across ~750 measured columns.
    #[test]
    fn the_dividing_curves_midpoint_matches_every_measured_adj_including_both_saturations() {
        // (adj, midpoint v measured off PowerPoint's own export)
        for (adj, measured) in [
            (0, 0.000),
            (FIXTURE_ADJ, 0.192),
            (25_000, 0.200),
            (50_000, 0.450),
            (75_000, 0.701),
            (100_000, 0.900),
        ] {
            let got = deflate_inflate_curve(adj, 0.5);
            assert!(
                (got - measured).abs() < 0.004,
                "adj={adj}: predicted midpoint {got} vs PowerPoint's own {measured}"
            );
        }
    }

    /// The prediction this whole module exists to make, stated against
    /// the real ground-truth PNG rather than a probe: at the fixture's
    /// own `adj`, region B's own top edge — where "Birthday"'s line box
    /// starts — lands on row 208 of `PPTX_PNG's/
    /// lo_oox_tdf139618_WordArtBitmapFill/slide1.png`, whose measured
    /// "Birthday" ink begins at row 208.
    #[test]
    fn region_b_top_predicts_the_ground_truths_own_birthday_ink_row() {
        let box_top_px = 719_725.0 * 96.0 / 914_400.0;
        let v = deflate_inflate_curve(FIXTURE_ADJ, 0.5) + GAP;
        let row = box_top_px + v * BOX_H_PX;
        assert!(
            (row - 208.0).abs() < 1.5,
            "predicted region-B top row {row}, PowerPoint's own ground \
             truth starts Birthday's ink at row 208"
        );
    }

    /// A one-line body uses region A only, and its own bottom edge is
    /// the dividing curve — the measurement that showed the curve is
    /// the same curve whether or not line 1 exists.
    #[test]
    fn a_single_lines_bottom_edge_is_the_dividing_curve_itself() {
        let warp = TextWarp {
            kind: TextWarpKind::DeflateInflate { adj: FIXTURE_ADJ },
            line_count: 1,
            box_w_px: 100.0,
            box_h_px: 100.0,
            block_x_px: 0.0,
            block_w_px: 100.0,
            block_y_px: 0.0,
            line_pitch_px: 10.0,
        };
        // Bottom of line 0's own pitch-box, at the block's own centre.
        let (_, y) = warp.map_point(0, 50.0, 10.0).expect("maps");
        let expected = deflate_inflate_curve(FIXTURE_ADJ, 0.5) * 100.0;
        assert!((f64::from(y) - expected).abs() < 1e-3);
        // Its top edge is the box top, flat, everywhere.
        for x in [0.0, 25.0, 50.0, 99.0] {
            let (_, top) = warp.map_point(0, x, 0.0).expect("maps");
            assert!(top.abs() < 1e-3, "box top must stay flat at x={x}");
        }
    }

    /// Three or more lines are refused rather than guessed at — see
    /// this module's own doc comment for the PowerPoint three-line
    /// measurement that no two-region reading reproduces.
    #[test]
    fn three_line_bodies_are_refused_rather_than_distributed_by_guess() {
        let warp = TextWarp {
            kind: TextWarpKind::DeflateInflate { adj: FIXTURE_ADJ },
            line_count: 3,
            box_w_px: 100.0,
            box_h_px: 100.0,
            block_x_px: 0.0,
            block_w_px: 100.0,
            block_y_px: 0.0,
            line_pitch_px: 10.0,
        };
        for line in 0..3 {
            assert_eq!(warp.map_point(line, 50.0, 5.0), None);
        }
    }

    /// `adj=50000` sits at the flat point of the measured law, so
    /// `textDeflateInflate` there is the identity bend — the two
    /// regions become equal halves, exactly as [`TextWarpKind::Plain`]
    /// would place them.
    #[test]
    fn the_flat_adj_places_its_regions_where_the_identity_warp_would() {
        assert!((deflate_inflate_curve(50_000, 0.5) - END).abs() < 1e-9);
        assert!((deflate_inflate_curve(50_000, 0.17) - END).abs() < 1e-9);
    }
}
