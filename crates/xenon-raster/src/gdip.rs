//! PowerPoint's anti-aliasing of a filled shape, as measured on its own exports: a **flattened polygon sampled on an 8 x 4 grid of points**.
//!
//! `tiny_skia` covers a pixel by its own 4 x 4 supersampling at sample centres, and PowerPoint's export (GDI+'s `SmoothingModeAntiAlias`) does something quite different, which shows
//! in every curved or slanted edge of every shape:
//!
//! * **Coverage is a count of 32 point samples.** A pixel holds 8 samples across and 4 down, at the sub-cell ORIGINS, `(x + i / 8, y + j / 4)`, and its coverage is the number inside the
//!   shape, over 32. The 6,000 edge pixels of 48 filled discs in `tools/ppt-calibration/gen_ellipse_edge_decks.py`'s export have coverages that sit on multiples of 1/32 to 0.03 of a step
//!   (a uniform spread would be 0.25); a rotated square's edges (`gslides_003_shape_gallery_5sl`, a diamond turned 45 degrees) cover 0.875 of their column and 0.25 / 0.5 of their rows
//!   exactly as `ceil(8 x) / 8` and `ceil(4 y) / 4` of the exact edge positions say. Sampling at the origins instead of the centres moves every edge by half a sub-cell (1/16 px across,
//!   1/8 px down): the "exact + (3/32, 5/32)" shift measured on rotated shapes, and the whole-quarter-pixel placement of a table's border lines (`table_line_snap`), are this.
//! * **A curve is a polygon first.** An ellipse is four quarter-arc Beziers, each cut into equal parameter steps, twice as many as many times as it takes for its control points to be
//!   within about a quarter pixel of its chord ([`FLATNESS_PX`]), so a circle of radius `r` is 16 segments below `r = 10`, 32 to `r = 40`, 64 to `r = 160`, 128 beyond: 12 discs of 40 px fit this with 21 units of error, where the same
//!   polygon on centred samples has 145 and a smooth circle on the origin grid 87 (`fit_ellipse_polygon.py` finds the count per size, 6 px to 640).
//!
//! * **A vertex is rounded UP to the next 1/16 pixel first.** GDI+ rasterises in 28.4 fixed point, and a shape rotated off the grid, filled by this module's sampler from its EXACT
//!   corners moved up to the next sixteenth in both axes, reproduces PowerPoint's export to the last count: 0.0 units of error over the 54 rects, triangles and diamonds of 40 and 100 px in
//!   `gen_rot_offset_decks.py` (exact corners, no quantising: 48 to 156 units a size class). That is where the old `(+3/32, +5/32)` placement shift of a rotated shape came from: the
//!   sampler's own `(2/32, 4/32)` plus the average `1/32` a round-up adds. A curve's control points are rounded up the same way, the curve is flattened in float, and the vertices
//!   the flattening produces are rounded to the NEAREST sixteenth ([`PolyBuilder`]): that reproduces the export of a 40 px and a 40.5 px disc to the last count (0.00 units; 3.8 for
//!   the plain float polygon), most round rects and discs of the size labs exactly, and takes rotated ellipses from 338 units to 40 and round rects from 60 to 17. (Rounding the control
//!   points but not the flattened vertices leaves 161 and 55; rounding the vertices up as well, 366 and 103.)
//!
//! This module is the polygon-and-samples half: [`flatten_ellipse`] builds the polygon, [`coverage`] counts the samples. The caller paints through the resulting mask
//! ([`crate::backend`]).

/// Samples per pixel across.
const SAMPLES_X: i64 = 8;
/// Samples per pixel down.
const SAMPLES_Y: i64 = 4;
/// How far, in pixels, the control points of a Bezier may be from its chord PER SQUARE OF THE PIECE COUNT before PowerPoint cuts it into twice as many pieces: a Bezier is cut
/// into `m` equal parameter steps, `m` the smallest power of two with `d0 <= FLATNESS_PX * m * m`, `d0` the larger distance of the two control points from the chord of the whole
/// curve (halving a piece divides that distance by about four). **Fitted** on the lab's 23 sizes: a circle of radius `r` has `d0 = 0.3905 r`, so `m = 4` below `r = 9.4`, 8 to 37.7,
/// 16 to 150.8 and 32 beyond, which is what `fit_ellipse_polygon.py` measured (16 segments to a 16 px disc, 32 from 20 to 70 px, 64 from 80 to 240, 128 from 320: the ratio of the
/// thresholds is exactly four, the 1/m^2 law), and an ellipse follows its own `d0` (96 x 40 is 32 segments, 160 x 60 is 64) where halving each piece until it is flat to 0.25 would
/// make it 64 and 64. The value is anywhere in 0.2135 to 0.2423 on that data; GDI+'s own flatness default is 0.25.
const FLATNESS_PX: f64 = 0.23;
/// Cubic Bezier handle length for a quarter circle, in radii: `4 / 3 * tan(pi / 8)`.
const KAPPA: f64 = 0.552_284_749_830_793_4;
/// Most pieces a Bezier is cut into: no slide needs more.
const MAX_PIECES: u32 = 1 << 12;
/// GDI+'s fixed point has 4 fractional bits: a point is a whole number of sixteenths of a pixel.
const FIX4_STEPS: f64 = 16.0;
/// A coordinate within this many sixteenths ABOVE a whole sixteenth is taken to be on it (float noise from an affine map must not push a whole-pixel edge a sixteenth away).
const FIX4_NOISE: f64 = 1e-3;

type Pt = (f64, f64);

/// Distance of `p` from the line through `a` and `b` (from `a` when they coincide).
fn distance_from_chord(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 1e-12 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len
}

/// The point of the cubic `p0..p3` at parameter `t`.
fn cubic_at(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f64) -> Pt {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
        a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
    )
}

/// Flatten the cubic `p0..p3` into `out` (the end point of every piece, not the start): `m` equal parameter steps, `m` as [`FLATNESS_PX`] says.
pub(crate) fn flatten_cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt, out: &mut Vec<Pt>) {
    let d0 = distance_from_chord(p1, p0, p3).max(distance_from_chord(p2, p0, p3));
    let mut m = 1u32;
    while d0 > FLATNESS_PX * f64::from(m) * f64::from(m) && m < MAX_PIECES {
        m *= 2;
    }
    for k in 1..m {
        out.push(cubic_at(p0, p1, p2, p3, f64::from(k) / f64::from(m)));
    }
    out.push(p3);
}

/// `v` rounded to the NEAREST 1/16 pixel: what a flattened curve's vertices go through.
fn fix4_round(v: f64) -> f64 {
    (v * FIX4_STEPS + 0.5).floor() / FIX4_STEPS
}

/// `v` rounded UP to the next 1/16 pixel (the fixed-point conversion every point of a PowerPoint path goes through), a coordinate already on a sixteenth staying where it is.
pub(crate) fn fix4_ceil(v: f64) -> f64 {
    (v * FIX4_STEPS - FIX4_NOISE).ceil() / FIX4_STEPS
}

/// The polygon through `corners` (a quad's, say) with every vertex taken to the fixed-point grid.
pub(crate) fn fixed_polygon(corners: &[Pt]) -> Vec<Pt> {
    corners
        .iter()
        .map(|&(x, y)| (fix4_ceil(x), fix4_ceil(y)))
        .collect()
}

/// A device-space affine `[a, b, c, d, e, f]`: `x' = a x + c y + e`, `y' = b x + d y + f` (the matrix of `Transform::from_row(a, b, c, d, e, f)`).
pub(crate) type Affine = [f64; 6];

/// The affine of the box `[x0, x1] x [y0, y1]` seen as the square `[-1, 1]^2`.
pub(crate) fn box_affine(x0: f64, y0: f64, x1: f64, y1: f64) -> Affine {
    [
        (x1 - x0) / 2.0,
        0.0,
        0.0,
        (y1 - y0) / 2.0,
        (x0 + x1) / 2.0,
        (y0 + y1) / 2.0,
    ]
}

fn map_point(m: &Affine, (x, y): Pt) -> Pt {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// Builds a polygon from a path in local coordinates: straight edges as they are, every cubic flattened in DEVICE space ([`flatten_cubic`]: the piece count depends on the
/// size the curve ends up at). Points go through the affine on the way in and are rounded up to the fixed-point grid ([`fix4_ceil`]); the interior vertices a curve flattens into are
/// rounded to the NEAREST sixteenth ([`fix4_round`]), its end points having been rounded up like any other point.
pub(crate) struct PolyBuilder {
    m: Affine,
    pts: Vec<Pt>,
    cur: Pt,
}

impl PolyBuilder {
    pub(crate) fn new(m: Affine) -> Self {
        Self {
            m,
            pts: Vec::new(),
            cur: (0.0, 0.0),
        }
    }

    /// The device point of the local `(x, y)` on the fixed-point grid.
    fn device(&self, x: f64, y: f64) -> Pt {
        let (dx, dy) = map_point(&self.m, (x, y));
        (fix4_ceil(dx), fix4_ceil(dy))
    }

    /// Start the contour at the local point `(x, y)`.
    pub(crate) fn move_to(&mut self, x: f64, y: f64) {
        let p = self.device(x, y);
        self.pts.push(p);
        self.cur = p;
    }

    pub(crate) fn line_to(&mut self, x: f64, y: f64) {
        let p = self.device(x, y);
        self.pts.push(p);
        self.cur = p;
    }

    pub(crate) fn cubic_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64) {
        let c1 = self.device(x1, y1);
        let c2 = self.device(x2, y2);
        let p3 = self.device(x3, y3);
        let first = self.pts.len();
        flatten_cubic(self.cur, c1, c2, p3, &mut self.pts);
        // every vertex but the last (the end point, already on the grid)
        let interior = self.pts.len() - 1;
        for p in &mut self.pts[first..interior] {
            *p = (fix4_round(p.0), fix4_round(p.1));
        }
        self.cur = p3;
    }

    /// The closed contour, without a final vertex that repeats the first.
    pub(crate) fn finish(mut self) -> Vec<Pt> {
        if self.pts.len() > 1 && self.pts.first() == self.pts.last() {
            self.pts.pop();
        }
        self.pts
    }
}

/// The polygon PowerPoint draws for the unit circle seen through `m`: four quarter-arc Beziers from the rightmost point, clockwise on screen (towards `+y`), each flattened by
/// [`flatten_cubic`] in device space (so a rotated or stretched ellipse gets the count its own size asks for).
pub(crate) fn flatten_ellipse_affine(m: &Affine) -> Vec<Pt> {
    let k = KAPPA;
    let mut b = PolyBuilder::new(*m);
    b.move_to(1.0, 0.0);
    b.cubic_to(1.0, k, k, 1.0, 0.0, 1.0);
    b.cubic_to(-k, 1.0, -1.0, k, -1.0, 0.0);
    b.cubic_to(-1.0, -k, -k, -1.0, 0.0, -1.0);
    b.cubic_to(k, -1.0, 1.0, -k, 1.0, 0.0);
    b.finish()
}

/// [`flatten_ellipse_affine`] for the ellipse inscribed in the axis-aligned box `[x0, x1] x [y0, y1]` (the tests' shorthand; the backend hands over the affine of a quad).
#[cfg(test)]
pub(crate) fn flatten_ellipse(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Pt> {
    flatten_ellipse_affine(&box_affine(x0, y0, x1, y1))
}

/// The straight-edge polygon whose vertices are `local` (the `[-1, 1]^2` frame of `m`), or `None` for fewer than three.
pub(crate) fn flatten_polygon(m: &Affine, local: &[(f32, f32)]) -> Option<Vec<Pt>> {
    if local.len() < 3 {
        return None;
    }
    let mut b = PolyBuilder::new(*m);
    for (i, &(x, y)) in local.iter().enumerate() {
        if i == 0 {
            b.move_to(f64::from(x), f64::from(y));
        } else {
            b.line_to(f64::from(x), f64::from(y));
        }
    }
    Some(b.finish())
}

/// The rounded rectangle seen through `m`: straight sides and one quarter-arc Bezier per corner, each corner a true circle of radius `adj_pct` (0 to 0.5) of the shorter side in
/// DEVICE pixels, flattened by [`flatten_cubic`] like an ellipse's quarter arcs (a corner's control points sit `0.39 r` from its chord, as a circle's do). `None` for a
/// degenerate frame.
pub(crate) fn flatten_round_rect(m: &Affine, adj_pct: f64) -> Option<Vec<Pt>> {
    let len_x = m[0].hypot(m[1]);
    let len_y = m[2].hypot(m[3]);
    if !(len_x > 0.0 && len_y > 0.0) {
        return None;
    }
    let r_device = adj_pct.clamp(0.0, 0.5) * 2.0 * len_x.min(len_y);
    let rx = (r_device / len_x).min(1.0);
    let ry = (r_device / len_y).min(1.0);
    let k = KAPPA;
    let mut b = PolyBuilder::new(*m);
    b.move_to(-1.0 + rx, -1.0);
    b.line_to(1.0 - rx, -1.0);
    b.cubic_to(
        1.0 - rx * (1.0 - k),
        -1.0,
        1.0,
        -1.0 + ry * (1.0 - k),
        1.0,
        -1.0 + ry,
    );
    b.line_to(1.0, 1.0 - ry);
    b.cubic_to(
        1.0,
        1.0 - ry * (1.0 - k),
        1.0 - rx * (1.0 - k),
        1.0,
        1.0 - rx,
        1.0,
    );
    b.line_to(-1.0 + rx, 1.0);
    b.cubic_to(
        -1.0 + rx * (1.0 - k),
        1.0,
        -1.0,
        1.0 - ry * (1.0 - k),
        -1.0,
        1.0 - ry,
    );
    b.line_to(-1.0, -1.0 + ry);
    b.cubic_to(
        -1.0,
        -1.0 + ry * (1.0 - k),
        -1.0 + rx * (1.0 - k),
        -1.0,
        -1.0 + rx,
        -1.0,
    );
    Some(b.finish())
}

/// A pixel-aligned block of per-pixel coverage, 0 to 255 (a count of 32 samples scaled), row-major from `(x0, y0)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Coverage {
    pub x0: u32,
    pub y0: u32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// The coverage of the polygons `contours` (non-zero winding) on a canvas of `canvas_w x canvas_h` pixels: for each pixel the number of its 8 x 4 point samples, at
/// `(x + i / 8, y + j / 4)`, that lie inside, scaled to 0..=255 as `count * 255 / 32` rounded. `None` when nothing falls on the canvas.
///
/// A sample is inside a span `[a, b)` of a scanline when `a <= sample < b`, the same half-open rule across and down (a horizontal edge's top belongs to the shape, its bottom does
/// not), which is what makes both edges of a line go UP to the next sub-cell.
pub(crate) fn coverage(contours: &[Vec<Pt>], canvas_w: u32, canvas_h: u32) -> Option<Coverage> {
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y) in contours.iter().flatten() {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        min = (min.0.min(x), min.1.min(y));
        max = (max.0.max(x), max.1.max(y));
    }
    if !min.0.is_finite() {
        return None;
    }
    let x0 = min.0.floor().max(0.0) as i64;
    let y0 = min.1.floor().max(0.0) as i64;
    let x1 = (max.0.ceil() as i64).min(i64::from(canvas_w));
    let y1 = (max.1.ceil() as i64).min(i64::from(canvas_h));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
    // directed edges, y ascending, with the winding sign of the original direction
    struct Edge {
        top: f64,
        bottom: f64,
        x_at_top: f64,
        dx_dy: f64,
        sign: i32,
    }
    let mut edges = Vec::new();
    for contour in contours {
        let n = contour.len();
        for i in 0..n {
            let (a, b) = (contour[i], contour[(i + 1) % n]);
            if a.1 == b.1 {
                continue;
            }
            let (lo, hi, sign) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
            edges.push(Edge {
                top: lo.1,
                bottom: hi.1,
                x_at_top: lo.0,
                dx_dy: (hi.0 - lo.0) / (hi.1 - lo.1),
                sign,
            });
        }
    }
    let mut counts = vec![0u8; width * height];
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    // difference array over the sample columns of one scanline
    let columns = width * SAMPLES_X as usize + 1;
    let mut diff = vec![0i32; columns];
    for row in 0..height {
        let y_pixel = (y0 as usize + row) as f64;
        for j in 0..SAMPLES_Y {
            let y = y_pixel + j as f64 / SAMPLES_Y as f64;
            crossings.clear();
            for e in &edges {
                // half-open in y: the top edge row is in, the bottom out
                if e.top <= y && y < e.bottom {
                    crossings.push((e.x_at_top + (y - e.top) * e.dx_dy, e.sign));
                }
            }
            if crossings.is_empty() {
                continue;
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            diff.iter_mut().for_each(|v| *v = 0);
            let mut winding = 0;
            for k in 0..crossings.len() {
                let was = winding;
                winding += crossings[k].1;
                if was == 0 && winding != 0 {
                    // a span opens at this crossing and closes at the next one that returns the winding to zero
                    let open = crossings[k].0;
                    let mut w = winding;
                    let mut close = open;
                    for c in crossings.iter().skip(k + 1) {
                        w += c.1;
                        close = c.0;
                        if w == 0 {
                            break;
                        }
                    }
                    add_span(&mut diff, open, close, x0 as f64, columns - 1);
                }
            }
            let mut run = 0;
            for px in 0..width {
                let mut inside = 0u8;
                for i in 0..SAMPLES_X as usize {
                    run += diff[px * SAMPLES_X as usize + i];
                    if run > 0 {
                        inside += 1;
                    }
                }
                counts[row * width + px] += inside;
            }
        }
    }
    let data = counts
        .iter()
        .map(|&c| ((u32::from(c) * 255 + 16) / 32) as u8)
        .collect();
    Some(Coverage {
        x0: x0 as u32,
        y0: y0 as u32,
        width: width as u32,
        height: height as u32,
        data,
    })
}

/// Mark the sample columns whose x lies in `[open, close)` (canvas pixels, `left` the block's left pixel) in the difference array.
fn add_span(diff: &mut [i32], open: f64, close: f64, left: f64, columns: usize) {
    let first = ((open - left) * SAMPLES_X as f64).ceil().max(0.0);
    let last = ((close - left) * SAMPLES_X as f64)
        .ceil()
        .min(columns as f64);
    if last > first {
        diff[first as usize] += 1;
        diff[last as usize] -= 1;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A circle of radius `r` is as many segments as the lab found for that size (`fit_ellipse_polygon.py`: 16 below r = 10, 32 to 40, 64 to 160, 128 beyond), and an ellipse follows
    /// its own control polygon: 96 x 40 is 32 segments, 160 x 60 is 64.
    #[test]
    fn a_circle_flattens_to_the_segment_count_powerpoint_uses() {
        for (r, want) in [
            (3.0, 16),
            (5.0, 16),
            (8.0, 16),
            (9.0, 16),
            (10.0, 32),
            (12.0, 32),
            (20.0, 32),
            (35.0, 32),
            (40.0, 64),
            (50.0, 64),
            (120.0, 64),
            (160.0, 128),
            (320.0, 128),
        ] {
            let n = flatten_ellipse(100.0, 100.0, 100.0 + 2.0 * r, 100.0 + 2.0 * r).len();
            assert_eq!(n, want, "radius {r}");
        }
        assert_eq!(flatten_ellipse(0.0, 0.0, 96.0, 40.0).len(), 32, "96 x 40");
        assert_eq!(flatten_ellipse(0.0, 0.0, 160.0, 60.0).len(), 64, "160 x 60");
    }

    /// The polygon starts at the rightmost point and runs towards +y (clockwise on screen), vertices on the circle.
    #[test]
    fn the_polygon_starts_at_the_right_and_runs_clockwise() {
        let poly = flatten_ellipse(0.0, 0.0, 40.0, 40.0);
        assert_eq!(poly[0], (40.0, 20.0));
        assert!(
            poly[1].1 > poly[0].1,
            "the second vertex is below the first"
        );
        for &(x, y) in &poly {
            let d = (x - 20.0).hypot(y - 20.0);
            // the control points are rounded up to a sixteenth of a pixel, which moves a vertex by up to about 0.05
            assert!(
                (d - 20.0).abs() < 0.1,
                "vertex ({x}, {y}) is {d} from the centre"
            );
        }
    }

    /// Whole-pixel box: every pixel is 0 or 255, no partial coverage.
    #[test]
    fn a_whole_pixel_box_has_only_full_and_empty_pixels() {
        let rect = vec![(10.0, 10.0), (30.0, 10.0), (30.0, 20.0), (10.0, 20.0)];
        let cov = coverage(&[rect], 64, 64).expect("coverage");
        assert_eq!((cov.x0, cov.y0, cov.width, cov.height), (10, 10, 20, 10));
        assert!(cov.data.iter().all(|&v| v == 255));
    }

    /// PowerPoint's rotated square from `gslides_003_shape_gallery_5sl` (a diamond turned 45 degrees: edges at x 665.02 and 783.80, y 297.56 and 416.35): the left column
    /// is 7/8 covered, the right column 7/8, the top row 1/4, the bottom row 1/2, exactly as the export has (`(79, 77, 211)` is 0.87 of the way to the fill, `(205, 204, 242)` 0.25,
    /// `(154, 153, 229)` 0.5).
    #[test]
    fn a_slanted_squares_edges_land_on_eighths_across_and_quarters_down() {
        let sq = vec![
            (665.02, 297.56),
            (783.80, 297.56),
            (783.80, 416.35),
            (665.02, 416.35),
        ];
        let cov = coverage(&[sq], 1280, 720).expect("coverage");
        let at = |x: u32, y: u32| cov.data[((y - cov.y0) * cov.width + (x - cov.x0)) as usize];
        let of32 = |k: u32| ((k * 255 + 16) / 32) as u8;
        assert_eq!(at(665, 350), of32(28), "left column 28/32");
        assert_eq!(at(783, 350), of32(28), "right column 28/32");
        assert_eq!(at(700, 297), of32(8), "top row 8/32");
        assert_eq!(at(700, 416), of32(16), "bottom row 16/32");
        assert_eq!(at(700, 350), 255);
    }

    /// PowerPoint's own upright triangle (`gen_rot_offset_decks.py`, slide 3, cell 0: a 40 px box at (50, 55), black on white; gray = 255 - coverage): the apex row and the two
    /// slanted edges are 22 of 32 samples deep wherever an edge falls exactly on a sample (a tie goes to the shape on the left edge, not on the right one), and every pixel
    /// of the export agrees with the count.
    #[test]
    fn an_upright_triangle_matches_powerpoints_export_pixel_for_pixel() {
        let tri = flatten_polygon(
            &box_affine(50.0, 55.0, 90.0, 95.0),
            &[(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)],
        )
        .expect("polygon");
        let cov = coverage(&[tri], 128, 128).expect("coverage");
        let gray = |x: u32, y: u32| {
            255 - i32::from(cov.data[((y - cov.y0) * cov.width + (x - cov.x0)) as usize])
        };
        for (x, y, want) in [
            (62, 70, 80),
            (63, 70, 0),
            (77, 70, 80),
            (78, 70, 255),
            (70, 56, 80),
            (69, 56, 80),
            (71, 56, 255),
            (61, 75, 0),
            (56, 85, 0),
            (54, 90, 0),
        ] {
            assert!(
                (gray(x, y) - want).abs() <= 1,
                "pixel ({x}, {y}): PowerPoint has {want}, the sampler {}",
                gray(x, y)
            );
        }
    }

    /// A rounded rectangle is straight sides and four circular corners: a square with the largest radius is a circle (the same polygon an ellipse of that box gives), and a
    /// corner's radius is a fraction of the SHORTER side in device pixels whatever the aspect.
    #[test]
    fn a_round_rect_is_straight_sides_and_circular_corners() {
        let m = box_affine(10.0, 10.0, 110.0, 50.0);
        let poly = flatten_round_rect(&m, 0.25).expect("polygon");
        // radius 0.25 * 2 * 20 = 10 px: the top side runs from x = 20 to x = 100 at y = 10
        assert!(poly.contains(&(20.0, 10.0)) && poly.contains(&(100.0, 10.0)));
        assert!(poly.contains(&(110.0, 20.0)) && poly.contains(&(110.0, 40.0)));
        // every vertex is inside the box and the corner arcs bow outwards of the chord
        for &(x, y) in &poly {
            assert!(
                (10.0..=110.0).contains(&x) && (10.0..=50.0).contains(&y),
                "({x}, {y})"
            );
        }
        let corner = poly.iter().filter(|&&(x, y)| x < 20.0 && y < 20.0).count();
        assert!(
            corner >= 4,
            "the top-left corner is flattened into {corner} vertices"
        );
        let full = flatten_round_rect(&box_affine(0.0, 0.0, 40.0, 40.0), 0.5).expect("polygon");
        let ell = flatten_ellipse(0.0, 0.0, 40.0, 40.0);
        assert_eq!(
            coverage(&[full], 64, 64),
            coverage(&[ell], 64, 64),
            "a full-radius square covers like a circle"
        );
        assert!(flatten_round_rect(&[0.0; 6], 0.2).is_none());
        assert!(flatten_polygon(&m, &[(0.0, 0.0), (1.0, 0.0)]).is_none());
    }

    /// A coordinate goes UP to the next sixteenth, and float noise on a sixteenth does not move it.
    #[test]
    fn a_vertex_is_rounded_up_to_the_next_sixteenth_of_a_pixel() {
        assert_eq!(fix4_ceil(40.0), 40.0);
        assert_eq!(fix4_ceil(40.000_000_001), 40.0);
        assert_eq!(fix4_ceil(39.999_999_999), 40.0);
        assert_eq!(fix4_ceil(40.01), 40.062_5);
        assert_eq!(fix4_ceil(40.062_5), 40.062_5);
        assert_eq!(fix4_ceil(40.062_6), 40.125);
        assert_eq!(fix4_ceil(-0.01), 0.0);
    }

    /// PowerPoint's rotated squares (`gen_rot_offset_decks.py` slide 1, a 40 px black rect at the centre (175, 75) turned 5 degrees and at (595, 75) turned 25): from the exact corners
    /// rounded up to the sixteenth, the sampler gives every pixel of the export to the last count (the sampled edge pixels below are 8 to 32 gray levels off from the unrounded corners).
    #[test]
    fn a_rotated_square_from_its_exact_corners_matches_powerpoints_export() {
        let square = |cx: f64, cy: f64, deg: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            let h = 20.0;
            let corners: Vec<Pt> = [(-h, -h), (h, -h), (h, h), (-h, h)]
                .iter()
                .map(|&(x, y)| (cx + x * c - y * s, cy + x * s + y * c))
                .collect();
            let cov = coverage(&[fixed_polygon(&corners)], 960, 720).expect("coverage");
            move |px: u32, py: u32| {
                255 - i32::from(cov.data[((py - cov.y0) * cov.width + (px - cov.x0)) as usize])
            }
        };
        let at5 = square(175.0, 75.0, 5.0);
        for (x, y, want) in [
            (158, 53, 167),
            (181, 55, 183),
            (196, 58, 96),
            (155, 66, 199),
            (155, 73, 48),
            (154, 82, 96),
            (153, 93, 223),
        ] {
            assert!(
                (at5(x, y) - want).abs() <= 1,
                "5 degrees ({x}, {y}): PowerPoint {want}, got {}",
                at5(x, y)
            );
        }
        let at25 = square(595.0, 75.0, 25.0);
        for (x, y, want) in [
            (585, 48, 191),
            (581, 57, 72),
            (617, 63, 143),
            (618, 71, 24),
            (615, 79, 207),
            (576, 88, 112),
            (588, 94, 215),
        ] {
            assert!(
                (at25(x, y) - want).abs() <= 1,
                "25 degrees ({x}, {y}): PowerPoint {want}, got {}",
                at25(x, y)
            );
        }
    }

    /// PowerPoint's own 40 px disc (`gen_ellipse_edge_decks.py` slide 1, the box (20, 20) to (60, 60)): from control points rounded up and flattened vertices rounded to nearest, the whole
    /// 47 x 47 window of the export is reproduced to the last gray level. The pixels below are the seven where the plain float polygon is two samples (16 levels) off.
    #[test]
    fn a_40_px_disc_matches_powerpoints_export_to_the_last_count() {
        let poly = flatten_ellipse(20.0, 20.0, 60.0, 60.0);
        let cov = coverage(&[poly], 128, 128).expect("coverage");
        let gray = |x: u32, y: u32| {
            255 - i32::from(cov.data[((y - cov.y0) * cov.width + (x - cov.x0)) as usize])
        };
        for (x, y, want) in [
            (26, 25, 143),
            (54, 26, 104),
            (59, 44, 104),
            (26, 54, 80),
            (54, 54, 239),
            (37, 59, 24),
            (42, 59, 16),
        ] {
            assert!(
                (gray(x, y) - want).abs() <= 1,
                "({x}, {y}): PowerPoint {want}, got {}",
                gray(x, y)
            );
        }
    }

    /// Every edge pixel of a disc is a multiple of 1/32 (a count of samples), 40 px across at an eighth-pixel offset.
    #[test]
    fn a_discs_coverage_is_a_count_of_32_samples() {
        let poly = flatten_ellipse(30.0, 30.0, 70.0, 70.0);
        let cov = coverage(&[poly], 128, 128).expect("coverage");
        for &v in &cov.data {
            let count = (f64::from(v) * 32.0 / 255.0).round();
            assert_eq!(
                ((count * 255.0 / 32.0) + 0.5).floor() as u8,
                v,
                "{v} is not a count of 32"
            );
        }
        // the centre is covered, a corner of the block is not
        assert_eq!(
            cov.data[(cov.height as usize / 2) * cov.width as usize + cov.width as usize / 2],
            255
        );
        assert_eq!(cov.data[0], 0);
    }
}
