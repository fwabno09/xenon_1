//! PowerPoint's AUTOMATIC chart layout, as fitted on its own chart object model.
//!
//! Every number here was read, not guessed: `tools/ppt-calibration/chart_oracle.ps1` reads `Shape.Chart`'s `PlotArea.Inside*` / `.Left` ... and
//! the `ChartTitle` and `Legend` rectangles of a chart, and `gen_chart_decks.py` writes synthetic charts (one case per slide) whose layout PowerPoint
//! computes, so a rule is fitted over a sweep (title and legend sizes and texts, axis label sizes, value ranges, chart sizes), not over one export.
//! Kerned Carlito advances, as the engine's shaper gives them, equal PowerPoint's text widths to 0.005 pt, so every width below is the engine's own.
//!
//! **The object model's origin is 4 pt inside the chart frame**: every rectangle it reports must be moved 4 pt right and down. The rules are written
//! in ITS coordinates (where the title is centred on `W / 2 - 4` and the plot's left margin is 7 pt) and [`ORIGIN_SHIFT`] is added once, on the way out.
//!
//! The rules, for a frame `W x H` pt with the text sizes in points:
//!
//! * **Title**: top 2; height `lines x 1.2207 sz + 3`; width the widest wrapped line + 6; centred.
//! * **Legend** (a column on the right or left, a row at the top or bottom): right `left = W - 10 - w`, left `left = 2`, top `top = 2`, bottom
//!   `top = H - 10 - h`; a column is centred on the plot's OUTER rectangle, a row on the chart. A column is `n x (1.209 sz + 6)` tall and as wide as
//!   its widest text plus `1.099 sz + 6` (a swatch key) or 30 (a line key: line and scatter charts); a row is one item tall and its items are the text
//!   plus `0.2036 x` the text again and `1.3147 sz` (swatch) or `28.74` (line key) wide.
//! * **Plot outer**: left 7 (a left legend: `2 + legend.w + 11`), top 7 (a title or a top legend: `2 + h + 11`), right `W - 15` (a right legend:
//!   `legend.left - 11`), bottom `H - 15` (a bottom legend: `legend.top - 11`).
//! * **Plot inside** = outer minus the label bands: LEFT the widest label on the left axis + `0.9275 sz - 4.5` (size of THAT axis' labels: the value
//!   axis' for a column or line chart, the category axis' for a bar chart); TOP `max(0, 0.61035 sz - 6)` for a column or line chart (half a value label
//!   sticks out above the top gridline), 0 for a bar chart; RIGHT 0 for a column or line chart, half the last value label for a bar chart; BOTTOM
//!   `1.856 sz - 4.5 + 1.2207 sz x (lines - 1)` (the bottom labels are the category axis' for a column or line chart, the value axis' for a bar chart;
//!   category labels wrap when one is wider than its slot).
//!
//! **Where the text sits in those rectangles** (read off PowerPoint's own PNG exports of the same synthetic charts, against the object-model
//! rectangles; ink positions are good to a pixel, 0.75 pt): chart text lives in a line box about `1.21 sz` tall whose baseline is `0.89 sz` below
//! its top. A label on a gridline or in a category slot is that box centred there (baseline `0.2855 sz` below the centre); the labels at the left
//! of the plot end `0.9275 sz` before it; the row under the plot has its baseline `0.45 pt + 1.538 sz` below the plot's bottom edge; a title's first
//! baseline is `0.75 pt + 1.0155 sz` below its rectangle's top; a legend entry is `3 pt` of padding, then the box, with its swatch (`0.56 sz` square,
//! bottom on the baseline) and text placed by [`entry_geometry`].
//!
//! What is NOT modelled -- a title together with a top legend, a legend whose entries wrap (it is capped near 27% of the frame's width as a column and
//! at the width less 48 pt as a row), rotated category labels, secondary axes, manual layouts,
//! pies, radars, 3-D charts, line charts whose points sit on the ticks -- stays on the renderer's own heuristics, and [`layout`] says `None` for the
//! first of them.

use xenon_layout::math::round_emu;

/// One point, EMU.
pub(crate) const PT: i64 = 12_700;

/// The object model's origin lies this far inside the chart frame, both ways (4 pt).
pub(crate) const ORIGIN_SHIFT: i64 = 4 * PT;

/// An axis-aligned rectangle, EMU, from the chart frame's own top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl Rect {
    pub(crate) fn right(self) -> i64 {
        self.x + self.w
    }

    pub(crate) fn bottom(self) -> i64 {
        self.y + self.h
    }
}

/// Which axis chart is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AxisChart {
    /// `c:barChart` with `c:barDir val="col"`: categories along the bottom, values up the left.
    Col,
    /// `c:barChart` with `c:barDir val="bar"`: categories up the left, values along the bottom.
    Bar,
    /// `c:lineChart` with its points between the ticks (`c:crossBetween val="between"`).
    Line,
}

/// Where the legend sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LegendSide {
    Right,
    Left,
    Top,
    Bottom,
}

/// One entry of the legend: the width of its text at the legend's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LegendItem {
    pub text_w: i64,
}

/// The legend as the layout needs it.
#[derive(Debug, Clone)]
pub(crate) struct LegendSpec {
    pub side: LegendSide,
    /// The legend's text size, hundredths of a point.
    pub sz_centipt: i32,
    /// A line chart's key is a segment of line, a column chart's a swatch: the key decides how much room an entry needs.
    pub line_key: bool,
    pub items: Vec<LegendItem>,
}

/// One painted line of the title: its width and the size it is set at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TitleLine {
    pub w: i64,
    pub sz_centipt: i32,
}

/// What the layout needs to know about a chart.
#[derive(Debug, Clone)]
pub(crate) struct Inputs {
    pub frame_w: i64,
    pub frame_h: i64,
    pub chart: AxisChart,
    pub title: Vec<TitleLine>,
    pub legend: Option<LegendSpec>,
    /// The category axis' label size and the value axis', hundredths of a point.
    pub cat_sz_centipt: i32,
    pub val_sz_centipt: i32,
    /// The widest label on the LEFT axis: the value axis' for a column or line chart, the category axis' for a bar chart.
    pub left_label_w: i64,
    /// A bar chart: the last (rightmost) value label's width, half of which sticks out past the plot. Unused otherwise.
    pub last_value_label_w: i64,
    /// A column or line chart: how many lines the tallest category label wraps onto in its slot (`>= 1`). Unused for a bar chart.
    pub cat_lines: i64,
}

/// The computed rectangles, EMU, from the frame's top-left corner (the object model's 4 pt origin shift included).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    pub title: Option<Rect>,
    pub legend: Option<Rect>,
    pub outer: Rect,
    pub inside: Rect,
}

/// `coeff / 100_000` of a size in hundredths of a point, in EMU (a centipoint is 127 EMU): the fitted coefficients are written in 1e-5 em.
fn scaled(sz_centipt: i32, coeff: i64) -> i64 {
    round_emu(i128::from(sz_centipt) * 127 * i128::from(coeff), 100_000)
}

/// One line of text's height in a chart: `1.2207 sz` (Calibri's ascent + descent + line gap).
pub(crate) fn line_height(sz_centipt: i32) -> i64 {
    scaled(sz_centipt, 122_070)
}

/// A legend entry's height: `1.209 sz + 6`.
pub(crate) fn legend_item_h(sz_centipt: i32) -> i64 {
    scaled(sz_centipt, 120_900) + 6 * PT
}

/// The width of one entry of a ROW legend: a share of its own text (1.2036 x the text, fitted over 30 rows to within 0.4 pt -- the entries' text is
/// probably measured in whole pixels) plus a fixed key (1.3147 sz for a swatch, 28.74 pt for a line).
pub(crate) fn row_entry_width(sz_centipt: i32, line_key: bool, text_w: i64) -> i64 {
    let key = if line_key {
        round_emu(i128::from(PT) * 2874, 100)
    } else {
        scaled(sz_centipt, 131_470)
    };
    round_emu(i128::from(text_w) * 12_036, 10_000) + key
}

/// The legend's size `(w, h)`, EMU.
pub(crate) fn legend_size(spec: &LegendSpec) -> (i64, i64) {
    let n = i64::try_from(spec.items.len()).unwrap_or(0);
    let sz = spec.sz_centipt;
    match spec.side {
        LegendSide::Right | LegendSide::Left => {
            let widest = spec.items.iter().map(|i| i.text_w).max().unwrap_or(0);
            let key = if spec.line_key {
                30 * PT
            } else {
                scaled(sz, 109_900) + 6 * PT
            };
            (widest + key, n * legend_item_h(sz))
        }
        LegendSide::Top | LegendSide::Bottom => {
            let w: i64 = spec
                .items
                .iter()
                .map(|i| row_entry_width(sz, spec.line_key, i.text_w))
                .sum();
            (w, legend_item_h(sz))
        }
    }
}

/// The title rectangle for `lines`, in the object model's own coordinates (no origin shift), or `None` for a chart with no title.
fn title_rect(frame_w: i64, lines: &[TitleLine]) -> Option<Rect> {
    if lines.is_empty() {
        return None;
    }
    let h: i64 = lines.iter().map(|l| line_height(l.sz_centipt)).sum::<i64>() + 3 * PT;
    let w = lines.iter().map(|l| l.w).max().unwrap_or(0) + 6 * PT;
    Some(Rect {
        x: round_emu(i128::from(frame_w - w), 2) - 4 * PT,
        y: 2 * PT,
        w,
        h,
    })
}

/// The gap between the right edge of the labels at the LEFT of the plot (the advance box of the widest one) and the plot: `0.9275 sz`.
pub(crate) fn left_label_gap(sz_centipt: i32) -> i64 {
    scaled(sz_centipt, 92_750)
}

/// A label centred on a gridline or on a category slot: its baseline lies this far BELOW the centre (`0.2855 sz`).
pub(crate) fn centred_baseline_drop(sz_centipt: i32) -> i64 {
    scaled(sz_centipt, 28_550)
}

/// A label in the row under the plot: its baseline lies `0.45 pt + 1.538 sz` below the plot's bottom edge.
pub(crate) fn baseline_below_plot(sz_centipt: i32) -> i64 {
    scaled(sz_centipt, 153_800) + round_emu(i128::from(PT) * 45, 100)
}

/// The first line of a title: its baseline lies `0.75 pt + 1.0155 sz` below the top of the title's rectangle.
pub(crate) fn title_first_baseline(sz_centipt: i32) -> i64 {
    scaled(sz_centipt, 101_550) + round_emu(i128::from(PT) * 75, 100)
}

/// Where one legend entry's key and text sit, measured from the entry's own top-left corner (EMU).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EntryGeometry {
    /// The left edge of the swatch, or of the line of a line key.
    pub key_left: i64,
    /// A swatch's side; a line key's length.
    pub key_extent: i64,
    /// The text's origin (the left edge of its advance box).
    pub text_left: i64,
    /// The text's baseline below the entry's top.
    pub baseline: i64,
    /// A swatch ends this far below the entry's top (a little above the baseline); a line key is centred at `key_mid`.
    pub swatch_bottom: i64,
    pub key_mid: i64,
}

/// A legend entry's inner geometry: a COLUMN (legend at a side) and a ROW (legend at the top or bottom) place the swatch and the text a little
/// differently, and a line key (a segment of the series' line, with its marker) is the same in both.  For a ROW of swatches the cell's own left
/// edge is [`row_cell_lefts`]' and `key_left` is 0 from there.
pub(crate) fn entry_geometry(sz_centipt: i32, row: bool, line_key: bool) -> EntryGeometry {
    let pt = |hundredths: i64| round_emu(i128::from(PT) * i128::from(hundredths), 100);
    let baseline = 3 * PT + scaled(sz_centipt, 89_000);
    let (key_left, key_extent, text_left) = if line_key {
        (pt(320), pt(2_175), pt(2_525))
    } else if row {
        (
            0,
            scaled(sz_centipt, 56_000),
            scaled(sz_centipt, 82_900) - pt(103),
        )
    } else {
        (
            scaled(sz_centipt, 28_250) + pt(212),
            scaled(sz_centipt, 56_000),
            scaled(sz_centipt, 108_750) + pt(150),
        )
    };
    EntryGeometry {
        key_left,
        key_extent,
        text_left,
        baseline,
        swatch_bottom: baseline - pt(20),
        key_mid: 3 * PT + scaled(sz_centipt, 60_450),
    }
}

/// The left edge of each entry's cell in a ROW legend, from the legend rectangle's left edge, for entries whose text is `text_ws` wide
/// ([`EntryGeometry::key_left`] is then measured from it).  Fitted over 105 swatches of PowerPoint's own exports (rms 0.77 pt): the first swatch sits
/// `1.2 pt + 0.371 sz + 0.0557 x` (all the text) in, and each entry advances the next by `1.1442 x` its own text `+ 1.2858 sz`; a row of line keys
/// starts `2 pt + 0.0557 x` in and advances by `1.1442 x` its text `+ 27 pt`.  That is a little less than the cell the rectangle's width is fitted with,
/// which is why a row's entries are not spread over the whole rectangle.
pub(crate) fn row_cell_lefts(sz_centipt: i32, line_key: bool, text_ws: &[i64]) -> Vec<i64> {
    let total: i64 = text_ws.iter().sum();
    let (first, key) = if line_key {
        (2 * PT, 27 * PT)
    } else {
        (
            round_emu(i128::from(PT) * 120, 100) + scaled(sz_centipt, 37_100),
            scaled(sz_centipt, 128_580),
        )
    };
    let mut left = first + round_emu(i128::from(total) * 557, 10_000);
    let mut out = Vec::with_capacity(text_ws.len());
    for &tw in text_ws {
        out.push(left);
        left += round_emu(i128::from(tw) * 11_442, 10_000) + key;
    }
    out
}

/// The automatic layout of an axis chart, or `None` for a combination this model does not cover (a title together with a top legend).
pub(crate) fn layout(inp: &Inputs) -> Option<Layout> {
    let (w, h) = (inp.frame_w, inp.frame_h);
    let title = title_rect(w, &inp.title);
    let legend_size = inp.legend.as_ref().map(legend_size);
    let side = inp.legend.as_ref().map(|l| l.side);
    if title.is_some() && side == Some(LegendSide::Top) {
        return None;
    }
    let (lw, lh) = legend_size.unwrap_or((0, 0));
    // A legend wider than PowerPoint lets it be wraps its entries (a column is capped near 27% of the frame, a row at the frame less 48 pt), and the
    // wrapped legend is not modelled.
    let cap = match side {
        Some(LegendSide::Right | LegendSide::Left) => w * 27 / 100,
        Some(LegendSide::Top | LegendSide::Bottom) => w - 48 * PT,
        None => i64::MAX,
    };
    if lw > cap || lh > h * 8 / 10 {
        return None;
    }

    // The plot's OUTER rectangle: margins, title, legend.
    let left = if side == Some(LegendSide::Left) {
        2 * PT + lw + 11 * PT
    } else {
        7 * PT
    };
    let top = match (title, side) {
        (Some(t), _) => t.y + t.h + 11 * PT,
        (None, Some(LegendSide::Top)) => 2 * PT + lh + 11 * PT,
        _ => 7 * PT,
    };
    let right = if side == Some(LegendSide::Right) {
        w - 10 * PT - lw - 11 * PT
    } else {
        w - 15 * PT
    };
    let bottom = if side == Some(LegendSide::Bottom) {
        h - 10 * PT - lh - 11 * PT
    } else {
        h - 15 * PT
    };
    if right <= left || bottom <= top {
        return None;
    }
    let outer = Rect {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    };

    // The legend's own rectangle.
    let legend = legend_size.zip(side).map(|((lw, lh), side)| match side {
        LegendSide::Right => Rect {
            x: w - 10 * PT - lw,
            y: outer.y + round_emu(i128::from(outer.h - lh), 2),
            w: lw,
            h: lh,
        },
        LegendSide::Left => Rect {
            x: 2 * PT,
            y: outer.y + round_emu(i128::from(outer.h - lh), 2),
            w: lw,
            h: lh,
        },
        LegendSide::Top => Rect {
            x: round_emu(i128::from(w - lw), 2) - 4 * PT,
            y: 2 * PT,
            w: lw,
            h: lh,
        },
        LegendSide::Bottom => Rect {
            x: round_emu(i128::from(w - lw), 2) - 4 * PT,
            y: h - 10 * PT - lh,
            w: lw,
            h: lh,
        },
    });

    // The plot's INSIDE rectangle: the outer one less the room the axis labels take.
    let (cat, val) = (inp.cat_sz_centipt, inp.val_sz_centipt);
    let left_sz = match inp.chart {
        AxisChart::Bar => cat,
        AxisChart::Col | AxisChart::Line => val,
    };
    // 0.9275 sz - 4.5 on the left, 1.856 sz - 4.5 below, 0.61035 sz - 6 above.
    let left_band = inp.left_label_w + scaled(left_sz, 92_750) - round_emu(i128::from(PT) * 9, 2);
    let bottom_of = |sz: i32| scaled(sz, 185_600) - round_emu(i128::from(PT) * 9, 2);
    let (top_band, right_band, bottom_band) = match inp.chart {
        AxisChart::Col | AxisChart::Line => {
            let stack = (inp.cat_lines - 1).max(0) * line_height(cat);
            (
                (scaled(val, 61_035) - 6 * PT).max(0),
                0,
                bottom_of(cat) + stack,
            )
        }
        AxisChart::Bar => (
            0,
            round_emu(i128::from(inp.last_value_label_w), 2),
            bottom_of(val),
        ),
    };
    let inside = Rect {
        x: outer.x + left_band,
        y: outer.y + top_band,
        w: outer.w - left_band - right_band,
        h: outer.h - top_band - bottom_band,
    };
    if inside.w <= 0 || inside.h <= 0 {
        return None;
    }

    // Out of the object model's coordinates and into the frame's.
    let shift = |r: Rect| Rect {
        x: r.x + ORIGIN_SHIFT,
        y: r.y + ORIGIN_SHIFT,
        ..r
    };
    Some(Layout {
        title: title.map(shift),
        legend: legend.map(shift),
        outer: shift(outer),
        inside: shift(inside),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn pt(v: f64) -> i64 {
        (v * 12_700.0).round() as i64
    }

    fn close(a: i64, b: f64, tol: f64, what: &str) {
        let got = a as f64 / 12_700.0;
        assert!(
            (got - b).abs() < tol,
            "{what}: {got:.3} against PowerPoint's {b:.3}"
        );
    }

    /// Every rectangle of a layout, in points and in the OBJECT MODEL's coordinates (the 4 pt origin shift taken back out).
    fn assert_rects(
        l: &Layout,
        title: Option<[f64; 4]>,
        legend: Option<[f64; 4]>,
        outer: [f64; 4],
        inside: [f64; 4],
        tol: f64,
        what: &str,
    ) {
        let check = |r: Rect, e: [f64; 4], name: &str| {
            close(
                r.x - ORIGIN_SHIFT,
                e[0],
                tol,
                &format!("{what} {name} left"),
            );
            close(r.y - ORIGIN_SHIFT, e[1], tol, &format!("{what} {name} top"));
            close(r.w, e[2], tol, &format!("{what} {name} width"));
            close(r.h, e[3], tol, &format!("{what} {name} height"));
        };
        if let Some(e) = title {
            check(l.title.expect("a title"), e, "title");
        }
        if let Some(e) = legend {
            check(l.legend.expect("a legend"), e, "legend");
        }
        check(l.outer, outer, "outer");
        check(l.inside, inside, "inside");
    }

    /// `poi_bar-chart.pptx`: a horizontal bar chart, 480 x 320, 18 pt text, a 21.6 pt title "Sales", a right legend of one entry.
    /// PowerPoint's own rectangles (chart object model): title (210.165, 2, 51.67 x 29.365), legend (407.207, 159.805, 62.793 x 27.755),
    /// plot outer (7, 42.365, 389.207 x 262.635), inside (75.721, 42.365, 311.362 x 233.733).
    #[test]
    fn the_sample_bar_chart_lays_out_as_powerpoint_does() {
        let l = layout(&Inputs {
            frame_w: 480 * PT,
            frame_h: 320 * PT,
            chart: AxisChart::Bar,
            title: vec![TitleLine {
                w: pt(45.67),
                sz_centipt: 2160,
            }],
            legend: Some(LegendSpec {
                side: LegendSide::Right,
                sz_centipt: 1800,
                line_key: false,
                items: vec![LegendItem { text_w: pt(37.02) }],
            }),
            cat_sz_centipt: 1800,
            val_sz_centipt: 1800,
            left_label_w: pt(56.522),
            last_value_label_w: pt(18.246),
            cat_lines: 1,
        })
        .expect("modelled");
        assert_rects(
            &l,
            Some([210.165, 2.0, 51.67, 29.365]),
            Some([407.207, 159.805, 62.793, 27.755]),
            [7.0, 42.365, 389.207, 262.635],
            [75.721, 42.365, 311.362, 233.733],
            0.03,
            "poi_bar-chart",
        );
    }

    /// `poi_line-chart.pptx`: the same frame as a line chart (whose legend key is a line, 4.2 pt wider than a swatch at 18 pt):
    /// legend (402.985, 159.805, 67.015 x 27.755), outer (7, 42.365, 384.985 x 262.635), inside (28.326, 47.353, 363.659 x 228.746).
    #[test]
    fn the_sample_line_chart_lays_out_as_powerpoint_does() {
        let l = layout(&Inputs {
            frame_w: 480 * PT,
            frame_h: 320 * PT,
            chart: AxisChart::Line,
            title: vec![TitleLine {
                w: pt(45.67),
                sz_centipt: 2160,
            }],
            legend: Some(LegendSpec {
                side: LegendSide::Right,
                sz_centipt: 1800,
                line_key: true,
                items: vec![LegendItem { text_w: pt(37.02) }],
            }),
            cat_sz_centipt: 1800,
            val_sz_centipt: 1800,
            left_label_w: pt(9.126),
            last_value_label_w: 0,
            cat_lines: 1,
        })
        .expect("modelled");
        assert_rects(
            &l,
            Some([210.165, 2.0, 51.67, 29.365]),
            Some([402.985, 159.805, 67.015, 27.755]),
            [7.0, 42.365, 384.985, 262.635],
            [28.326, 47.353, 363.659, 228.746],
            0.03,
            "poi_line-chart",
        );
    }

    /// `poi_chart-slide-bg.pptx`: a column chart 640 x 426.667 whose text the file sets at 11.97 pt, with an 18.62 pt title "Chart Title" and a
    /// BOTTOM legend of "Series 1".."Series 3" (a row 183.345 x 20.464 at (224.327, 396.203)); outer (7, 38.73, 618 x 346.473), inside
    /// (19.668, 40.035, 605.332 x 327.461) -- the top band is the half label that sticks out above the top gridline.  PowerPoint SETS the text at
    /// 11.95 and 18.6 pt (its widths below, 37.723 and 78.695 pt, are those of the quantised sizes) but lays the boxes out at the AUTHORED sizes.
    #[test]
    fn the_sample_column_chart_with_a_bottom_legend_lays_out_as_powerpoint_does() {
        let l = layout(&Inputs {
            frame_w: pt(640.0),
            frame_h: pt(426.667),
            chart: AxisChart::Col,
            title: vec![TitleLine {
                w: pt(78.695),
                sz_centipt: 1862,
            }],
            legend: Some(LegendSpec {
                side: LegendSide::Bottom,
                sz_centipt: 1197,
                line_key: false,
                items: vec![LegendItem { text_w: pt(37.723) }; 3],
            }),
            cat_sz_centipt: 1197,
            val_sz_centipt: 1197,
            left_label_w: pt(6.057),
            last_value_label_w: 0,
            cat_lines: 1,
        })
        .expect("modelled");
        assert_rects(
            &l,
            Some([273.652, 2.0, 84.695, 25.73]),
            Some([224.327, 396.203, 183.345, 20.464]),
            [7.0, 38.73, 618.0, 346.473],
            [19.668, 40.035, 605.332, 327.461],
            // the row legend's entry spacing is fitted to 0.4 pt over thirty rows
            0.1,
            "poi_chart-slide-bg",
        );
    }

    /// The text rules against the ink PowerPoint's own exports show (sizes 8..28 pt; good to a pixel, 0.75 pt):
    /// category row baseline +12.84 / +15.8 / +22.48 / +31.36 pt below the plot at 8 / 10 / 14 / 20 pt, a title's first baseline 13.0 / 15.25 / 19.0 / 20.5 /
    /// 25.0 / 29.5 pt below its rectangle at 12 / 14 / 18 / 20 / 24 / 28 pt, a legend entry's text origin and swatch at 10 / 14 / 18 pt.
    #[test]
    fn the_text_rules_land_where_powerpoints_ink_does() {
        let pt_of = |emu: i64| emu as f64 / 12_700.0;
        for &(sz, baseline) in &[(800, 12.84), (1000, 15.8), (1400, 22.48), (2000, 31.36)] {
            let got = pt_of(baseline_below_plot(sz));
            assert!(
                (got - baseline).abs() < 0.8,
                "{sz}: category baseline {got:.2} against {baseline}"
            );
        }
        for &(sz, baseline) in &[
            (1200, 13.0),
            (1400, 15.25),
            (1800, 19.0),
            (2000, 20.5),
            (2400, 25.0),
            (2800, 29.5),
        ] {
            let got = pt_of(title_first_baseline(sz));
            assert!(
                (got - baseline).abs() < 0.8,
                "{sz}: title baseline {got:.2} against {baseline}"
            );
        }
        // column legend: swatch left 4.95 / 6.08 / 7.2, text ink 12.8 / 17.3 / 21.8 (the ink starts ~0.04 em after the origin)
        for &(sz, swatch_left, text_ink) in
            &[(1000, 4.95, 12.8), (1400, 6.08, 17.3), (1800, 7.2, 21.8)]
        {
            let g = entry_geometry(sz, false, false);
            let em = f64::from(sz) / 100.0;
            assert!(
                (pt_of(g.key_left) - swatch_left).abs() < 0.5,
                "{sz}: swatch left {}",
                pt_of(g.key_left)
            );
            assert!(
                (pt_of(g.text_left) + 0.04 * em - text_ink).abs() < 0.5,
                "{sz}: text {}",
                pt_of(g.text_left)
            );
            assert!((pt_of(g.baseline) - (3.0 + 0.89 * em)).abs() < 0.01);
        }
        // row legend: text ink 7.77 / 10.91 / 14.73 pt after its swatch (the text origin is 0.829 sz - 1.03 after the swatch's left edge)
        for &(sz, ink_after_swatch) in &[(1000, 7.77), (1400, 10.91), (1800, 14.73)] {
            let g = entry_geometry(sz, true, false);
            let em = f64::from(sz) / 100.0;
            assert!(
                (pt_of(g.text_left - g.key_left) + 0.04 * em - ink_after_swatch).abs() < 0.4,
                "{sz}: text {}",
                pt_of(g.text_left)
            );
        }
        // ... and the swatches of three "S1".."S3" entries (0.9663 em of text each) at 14 pt: the first 8.79 pt in, the pitch 33.4
        let tw = (0.9663 * 14.0 * 12_700.0) as i64;
        let lefts = row_cell_lefts(1400, false, &[tw, tw, tw]);
        assert!(
            (pt_of(lefts[0]) - 8.79).abs() < 1.0,
            "first swatch at {}",
            pt_of(lefts[0])
        );
        assert!(
            (pt_of(lefts[1] - lefts[0]) - 33.4).abs() < 1.0,
            "pitch {}",
            pt_of(lefts[1] - lefts[0])
        );
        // ... and two line-key entries at 14 pt: the key starts 7.04 pt in (the cell 2 + 0.0557 x + the key's own 3.2) and the pitch is 42.75
        let g = entry_geometry(1400, true, true);
        let lefts = row_cell_lefts(1400, true, &[tw, tw]);
        assert!(
            (pt_of(lefts[0] + g.key_left) - 7.04).abs() < 1.0,
            "first key at {}",
            pt_of(lefts[0] + g.key_left)
        );
        assert!(
            (pt_of(lefts[1] - lefts[0]) - 42.75).abs() < 1.0,
            "pitch {}",
            pt_of(lefts[1] - lefts[0])
        );
        // a line key is 21.75 pt long wherever the text size, and the text follows at 25.25 pt
        let g = entry_geometry(1400, false, true);
        assert!(
            (pt_of(g.key_extent) - 21.75).abs() < 0.01 && (pt_of(g.text_left) - 25.25).abs() < 0.01
        );
    }

    /// A legend that PowerPoint would wrap (a 14 pt "Projected quarterly revenue" in a column is 180 pt wide in a 480 pt frame; its cap is ~27%) is not
    /// modelled either.
    #[test]
    fn a_legend_that_would_wrap_is_left_to_the_heuristics() {
        let inp = |side, text_w| Inputs {
            frame_w: 480 * PT,
            frame_h: 320 * PT,
            chart: AxisChart::Col,
            title: vec![],
            legend: Some(LegendSpec {
                side,
                sz_centipt: 1400,
                line_key: false,
                items: vec![LegendItem { text_w }],
            }),
            cat_sz_centipt: 1000,
            val_sz_centipt: 1000,
            left_label_w: pt(5.0),
            last_value_label_w: 0,
            cat_lines: 1,
        };
        assert!(layout(&inp(LegendSide::Right, pt(60.0))).is_some());
        assert_eq!(layout(&inp(LegendSide::Right, pt(159.4))), None);
        assert!(layout(&inp(LegendSide::Bottom, pt(300.0))).is_some());
        assert_eq!(layout(&inp(LegendSide::Bottom, pt(380.0))), None);
    }

    /// A title together with a top legend is not modelled: the renderer keeps its own heuristics there.
    #[test]
    fn a_title_with_a_top_legend_is_left_to_the_heuristics() {
        let l = layout(&Inputs {
            frame_w: 480 * PT,
            frame_h: 320 * PT,
            chart: AxisChart::Col,
            title: vec![TitleLine {
                w: pt(40.0),
                sz_centipt: 1800,
            }],
            legend: Some(LegendSpec {
                side: LegendSide::Top,
                sz_centipt: 1000,
                line_key: false,
                items: vec![LegendItem { text_w: pt(10.0) }],
            }),
            cat_sz_centipt: 1000,
            val_sz_centipt: 1000,
            left_label_w: pt(5.0),
            last_value_label_w: 0,
            cat_lines: 1,
        });
        assert_eq!(l, None);
    }

    /// Axis label bands over a sweep PowerPoint laid out (column chart 480 x 320, no title, no legend, labels `0`..`5`): the left band is the
    /// widest label + `0.9275 sz - 4.5`, the bottom band `1.856 sz - 4.5` plus one line height per extra wrapped category line, the top band
    /// `max(0, 0.61035 sz - 6)`: at 8, 10, 14 and 20 pt, with 1, 2 and 3 category lines at 20 pt.
    #[test]
    fn the_label_bands_follow_the_fitted_rules_over_the_sweep() {
        // (size pt, widest value label pt, cat lines) -> (inside left, top, width, height) in the object model's coordinates
        let rows: &[(f64, f64, i64, [f64; 4])] = &[
            (8.0, 4.056, 1, [13.976, 7.0, 451.024, 287.658]),
            (10.0, 5.07, 1, [16.846, 7.103, 448.154, 283.846]),
            (14.0, 7.098, 1, [22.583, 9.545, 442.417, 273.978]),
            (20.0, 10.14, 1, [31.191, 13.207, 433.809, 259.181]),
            (20.0, 10.14, 2, [31.191, 13.207, 433.809, 234.766]),
            (20.0, 40.56, 3, [61.596, 13.207, 403.404, 210.351]),
        ];
        for &(sz, label_w, lines, expected) in rows {
            let l = layout(&Inputs {
                frame_w: 480 * PT,
                frame_h: 320 * PT,
                chart: AxisChart::Col,
                title: vec![],
                legend: None,
                cat_sz_centipt: (sz * 100.0).round() as i32,
                val_sz_centipt: (sz * 100.0).round() as i32,
                left_label_w: pt(label_w),
                last_value_label_w: 0,
                cat_lines: lines,
            })
            .expect("modelled");
            // the 20 pt row with a four-digit label has the wider outer plot of its own; the others share one
            assert_rects(
                &l,
                None,
                None,
                [7.0, 7.0, 458.0, 298.0],
                expected,
                0.03,
                &format!("{sz} pt, {lines} lines"),
            );
        }
    }
}
