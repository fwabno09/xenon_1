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

/// The polygon PowerPoint draws for the ellipse inscribed in the axis-aligned box `[x0, x1] x [y0, y1]`: four quarter-arc Beziers from the rightmost point, clockwise on screen
/// (towards `+y`), each flattened by [`flatten_cubic`]. The closing vertex equals the first and is left out.
pub(crate) fn flatten_ellipse(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Pt> {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (rx, ry) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let (right, bottom, left, top) = ((cx + rx, cy), (cx, cy + ry), (cx - rx, cy), (cx, cy - ry));
    let (kx, ky) = (KAPPA * rx, KAPPA * ry);
    let mut out = Vec::new();
    flatten_cubic(
        right,
        (cx + rx, cy + ky),
        (cx + kx, cy + ry),
        bottom,
        &mut out,
    );
    flatten_cubic(
        bottom,
        (cx - kx, cy + ry),
        (cx - rx, cy + ky),
        left,
        &mut out,
    );
    flatten_cubic(left, (cx - rx, cy - ky), (cx - kx, cy - ry), top, &mut out);
    flatten_cubic(top, (cx + kx, cy - ry), (cx + rx, cy - ky), right, &mut out);
    out.pop(); // back at `right`
    out.insert(0, right);
    out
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
            assert!(
                (d - 20.0).abs() < 0.02,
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
