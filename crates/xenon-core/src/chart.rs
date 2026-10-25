//! `p:graphicFrame` chart rendering (`a:graphicData@uri` = `.../drawingml/
//! 2006/chart`, embedding `<c:chart r:id="rIdN"/>`) — the *fourth*
//! `GraphicFrame` sub-kind carved out of [`crate::shape_kind::
//! slide_unpaintable_ids`]'s blanket filter, mirroring [`crate::table`]'s
//! and [`crate::diagram`]'s exact precedent: raw extraction here (this
//! module), geometry/paint synthesis in [`crate::render`]
//! (`chart_paint_additions`), zero new `xenon_raster` API surface beyond
//! one small per-instance `PathKind` (`ChartLineSegment` — see that
//! type's own doc comment) and reuse of the already-existing
//! `PathKind::CustomPolygon` (added for `a:custGeom` freeforms, and
//! exactly the right shape for a pie wedge or a radar series' own closed
//! loop: a small per-instance fixed-capacity vertex list, not a `'static`
//! preset).
//!
//! **What a chart frame actually authors** (confirmed against this
//! slice's driving fixtures, `Test_Examples/pptx/poi_{bar,line,pie,
//! scatter,radar}-chart.pptx` and `poi_chart-slide-bg.pptx`): the frame's
//! `a:graphicData` holds only `<c:chart r:id="rIdN"/>` — a single
//! relationship id pointing at a **separate part**
//! (`ppt/charts/chart1.xml`, a whole `c:chartSpace` document), unlike
//! [`crate::table`]'s `a:tbl` (embedded directly in the slide's own
//! `a:graphic` subtree). This module's own navigation is therefore
//! [`crate::diagram`]'s exact precedent (a `Package`, a slide part name,
//! and a scanned rel id chase a separate part), not `crate::table`'s
//! (a raw byte-span scan of an already-captured [`UnknownBag`] entry) —
//! except for the one rel id itself, which *is* scanned out of the bag
//! the identical way `crate::diagram::diagram_data_rel_id_in_graphic_
//! frame_bag` scans its own `r:dm`.
//!
//! **Scope, stated plainly** (mirrors every other narrow-first-slice
//! module in this crate): this reads only what a first, geometrically
//! correct render needs, from the chart part's own **cached** data
//! (`c:numCache`/`c:strCache` — the values PowerPoint itself embeds
//! alongside a `c:numRef`/`c:strRef` formula reference so the chart still
//! renders without a live spreadsheet link). This module **never**
//! chases `c:externalData`/`r:id` to a linked or embedded workbook —
//! every real fixture's own cache is complete for all five target chart
//! families, and the task this module exists for explicitly scopes to
//! cached data only. ECMA's own `CT_NumDataSource`/`CT_AxDataSource` are
//! each a choice between a formula reference plus its cache
//! (`c:numRef/c:numCache`, `c:strRef/c:strCache` — every one of this
//! task's own five single-chart driving fixtures) and a bare inline
//! literal with no formula at all (`c:numLit`, `c:strLit` — confirmed
//! against `Test_Examples/pptx/oxpt_CU018-Chart-Cached-Data-41.pptx`'s
//! own real chart1.xml, whose every series authors the literal form);
//! this module reads both, since `c:numLit`/`c:strLit` share the
//! identical `c:ptCount`/`c:pt[@idx]/c:v` inner shape their `*Cache`
//! counterparts already have.
//!
//! 1. chart kind: `c:barChart` (`c:barDir` `bar`/`col`), `c:lineChart`,
//!    `c:pieChart`, `c:scatterChart`, `c:radarChart` — the first
//!    recognized chart-type element found as a direct child of
//!    `c:plotArea` (ECMA's own `CT_PlotArea` allows more than one, for a
//!    combo chart; this slice reads only the first, a disclosed
//!    narrowing — the remaining plotted type(s) resolve geometry nowhere
//!    and paint nothing, the same honest "not fabricated" degrade every
//!    other scope limit in this crate already has). `c:bar3DChart` and
//!    `c:pie3DChart` are recognized too, as their 2-D sibling's kind plus
//!    a [`Chart3D`] record ([`RawChart::three_d`]); every other plot type
//!    (`c:area3DChart`, `c:doughnutChart`, …) still paints nothing, and
//!    `XENON_CHART_TRACE` names it.
//! 2. each series (`c:ser`): its own name (`c:tx`), directly-authored
//!    color (`c:spPr/a:solidFill/a:schemeClr` or `a:srgbClr` — gradient/
//!    picture/pattern fills are not read, same disclosed narrowing
//!    [`crate::table::tc_pr_direct_fill`] already has for cell fills),
//!    and its cached values (`c:val`, or scatter's own `c:xVal`/`c:yVal`
//!    pair).
//! 3. categories (`c:cat`, `c:strRef`/`c:strCache` or `c:numRef`/
//!    `c:numCache` — taken from the *first* series only; every real
//!    fixture's own series share one identical category list, and this
//!    slice does not detect or handle a chart whose series disagree).
//! 4. axis presence-only signals this slice's geometry needs: whether
//!    the value axis and/or category axis author `c:majorGridlines`
//!    (`c:valAx`/`c:catAx`, any axis of that kind — real files author at
//!    most one of each per plot area) and the legend's own position
//!    (`c:legend/c:legendPos@val`, defaulting to `r`, ECMA's own
//!    documented default, when `c:legend` is present but the position
//!    element itself is absent).
//!
//! 5. `c:title/c:tx/c:rich`'s own plain text, and `c:autoTitleDeleted` —
//!    just enough for `crate::render::chart_paint_additions`'s own
//!    single-series auto-title fallback (real PowerPoint's own behavior
//!    when `c:title` authors no explicit text) to decide whether/what to
//!    paint; no rich formatting (`a:rPr`) is read from it.
//!
//! **Still explicitly not read here** (all deliberate, all documented at
//! their own would-be call site rather than silently absent): explicit
//! `c:valAx/c:scaling/c:max`/`c:min` (axis range is always auto-computed
//! from the cached data — `crate::render::chart_value_axis_range`'s own doc
//! comment), `c:dLbls` (data labels), tick-label number formatting
//! (`c:numFmt`), and `c:dPt`
//! (per-point color overrides — every point in a series paints that
//! series' own single resolved color). Two exceptions: the 3-D record
//! ([`Chart3D`]) reads a pie's `c:dPt` fills for the 3-D painters alone,
//! and `c:dLbls/c:showVal` is read for both the 3-D painters and a 2-D
//! **stacked** bar chart ([`RawChart::bar_data_labels`], whose own doc
//! comment states why a clustered one still paints no labels).
//!
//! `c:barChart/c:grouping` **is** read ([`BarGrouping`]) — its two
//! stacked members change a bar chart's geometry outright; every other
//! value, an absent element included, resolves to `clustered`, the ECMA
//! default and what 21 of this corpus' 22 chart-bearing slides author.
//! A `c:lineChart`/`c:areaChart`'s own `c:grouping` (a different member
//! set) is still read nowhere.
//!
//! Every scan here shares the same real limitation every other raw-XML
//! reader in this crate already discloses: `c:pt/c:v`'s own text content
//! is assumed to contain no literal, unescaped `</` byte sequence (true
//! for every real numCache/strCache this project has seen — PowerPoint
//! always entity-escapes and never authors these as CDATA).
//!
//! **Requirements.** This module implements SPEC-23 (Native Chart
//! Rendering): CHT-REQ-1 (the v1 plot-type set this module recognizes),
//! CHT-REQ-3 (the resolution chain and its graceful degrade at every
//! link — every `None` returned here is that requirement), CHT-REQ-4
//! (both `c:numRef`/`c:numCache` and `c:numLit`/`c:strLit` data sources;
//! `c:externalData` never followed) and CHT-REQ-5 (the single
//! value-scaling boundary, [`VALUE_MICROS_SCALE`]). The exclusions
//! listed above are not incidental gaps: each is a row of SPEC-23 § 5's
//! normative deferral table, tracked under CHT-REQ-2. SPEC-17's
//! preservation posture for the `c:chart` part is untouched by anything
//! here — this module only reads (CHT-REQ-11).

use xenon_model::package::Package;
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::theme::{
    color_transform_ops_from_children, parse_hex_rgb, read_color_scheme, read_font_scheme,
    BgTileInfo, ColorScheme, FillColorRef, FillRef,
};

/// The decimal-text-to-fixed-point boundary conversion every `c:v` cached
/// value crosses exactly once, on the way in
/// ([`num_cache_dense`]) — chart data values are arbitrary real numbers
/// (Excel's own double-precision cache, e.g. `"8.200000000000001"`), not
/// EMU, so they sit outside this workspace's `round_emu`/i128-rational
/// regime; this is this module's own analogous "one deterministic
/// rounding site" for that different domain (`str::parse::<f64>`, times
/// this scale, rounded half-away-from-zero to the nearest integer — a
/// single, disclosed crossing from IEEE754 text into the engine's own
/// integer domain, after which every geometry computation downstream —
/// [`crate::render::chart_paint_additions`] — is exact `i64`/`i128`
/// arithmetic, the same "cross once, then stay exact" shape `round_emu`
/// itself has for EMU).
///
/// Implements CHT-REQ-5 (SPEC-23 § 4): the one decimal-to-integer
/// crossing, after which the chart geometry path is exact integer
/// arithmetic (CHT-REQ-10).
pub const VALUE_MICROS_SCALE: i64 = 1_000_000;

/// ECMA-376's own documented default for `c:barChart/c:gapWidth@val`
/// (`CT_GapAmount`, `ST_GapAmount` default `150`) — the gap between two
/// adjacent category clusters as a percentage of one bar's own width,
/// used when the element is absent entirely. Note this is *not* what
/// modern PowerPoint writes: every chart PowerPoint itself authors in
/// this corpus carries an explicit `219`, and the one file that omits
/// `c:overlap` (`poi_bar-chart.pptx`) still writes `c:gapWidth val="100"`
/// explicitly, so this constant is only ever reached by a file that
/// authors neither.
const DEFAULT_BAR_GAP_WIDTH_PCT: i64 = 150;

/// `c:chartSpace/c:style@val`'s own fallback — what a chart with no
/// `c:style` element at all behaves as.
///
/// `2` is not an invented default: it is the gallery column whose
/// automatic series colour is the plain `accent1..accent6` cycle, i.e.
/// exactly what this engine painted for every chart before `c:style` was
/// read at all, so a file with no `c:style` keeps its previous colours
/// byte for byte. 15 of this corpus' own 33 chart parts omit the element.
pub(crate) const DEFAULT_CHART_STYLE: u32 = 2;

/// How many theme accents one turn of the accent-cycle family's own
/// colour pattern covers before PowerPoint starts shading the next turn.
const ACCENT_SLOTS: usize = 6;

/// `c:style@val`'s own range (`ST_Style`, ECMA-376 21.2.2.196) — one of
/// the 48 cells of PowerPoint's own 6-row-by-8-column chart style
/// gallery. A value outside it falls back to [`DEFAULT_CHART_STYLE`].
const CHART_STYLE_RANGE: std::ops::RangeInclusive<u32> = 1..=48;

/// Which automatic series-colour family a `c:style@val` selects — the
/// *column* of PowerPoint's own 48-cell chart style gallery, the row
/// (`c:style` div 8) choosing only effects this engine does not paint.
///
/// **Measured, for two of the eight columns.** Column 4 is pinned by
/// `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` (`c:style val="12"`,
/// four series, no authored `c:spPr` anywhere): PowerPoint's own COM
/// exports of its slides 6 and 7 paint `7C1E28`/`942632`/`B16F73`/
/// `CFB0B1`, which is `accent2` (`9F2936`) under `a:shade` 58000 /
/// `a:shade` 86000 / `a:tint` 86000 / `a:tint` 58000 and is reproduced by
/// no other slot of that deck's own `theme3` (`accent6`, `902430`, is the
/// near miss and does not fit any of the four). Column 2 is pinned by
/// `poi_pie-chart.pptx` (`c:style val="2"`, one series, `c:varyColors
/// val="1"`, four points, no `c:dPt`): its export paints `4F81BD`/
/// `C0504D`/`9BBB59`/`8064A2`, i.e. `accent1..accent4` with no transform
/// at all, and the four single-series style-2 charts in this corpus each
/// paint plain `accent1`.
///
/// Columns 3 and 5..8 are **interpolated**, not measured: no fixture in
/// this corpus authors a style in them. Column 1 (styles 1, 9, 17, 25,
/// 33, 41) is a greyscale pattern of `dk1` tints rather than an accent
/// family at all; with no export to measure it against, it is mapped onto
/// [`ChartStyleColours::AccentCycle`] here rather than guessed, and that
/// is a disclosed gap, not a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChartStyleColours {
    /// Gallery column 2 (styles 2, 10, 18, 26, 34, 42), and the
    /// stand-in for the unimplemented column 1: the plain
    /// `accent1..accent6` cycle.
    AccentCycle,
    /// Gallery columns 3..8 (styles 3..8, 11..16, 19..24, ...): one
    /// accent, stepped dark-to-light across the plotted series. Carries
    /// the 1-based accent slot, `1..=6`.
    Monochrome(u32),
}

/// One automatic series colour: which theme accent to start from and how
/// far to shade or tint it.
///
/// `fade_permille` is in percent-1000ths, the same unit `a:shade@val`
/// and `a:tint@val` carry: negative means `a:shade` of `100000 + fade`,
/// positive means `a:tint` of `100000 - fade`, and zero means the accent
/// itself with no transform in the chain at all (so the overwhelmingly
/// common accent-cycle case stays bit-identical to a plain accent lookup
/// rather than round-tripping through a no-op transform).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AutoSeriesColour {
    /// 1-based theme accent slot, `1..=6`.
    pub(crate) accent_slot: u32,
    /// Shade (negative) / tint (positive) step, percent-1000ths.
    pub(crate) fade_permille: i64,
}

/// [`ChartStyleColours`] for a `c:style@val`, by gallery column.
///
/// The gallery is laid out in rows of 8, so the column is
/// `(style - 1) % 8` 0-based; the row contributes nothing here.
pub(crate) fn chart_style_colours(style: u32) -> ChartStyleColours {
    let style = if CHART_STYLE_RANGE.contains(&style) {
        style
    } else {
        DEFAULT_CHART_STYLE
    };
    match (style - 1) % 8 {
        // Column 1 (the `dk1`-tint greyscale pattern) is not
        // implemented — see [`ChartStyleColours`]' own doc comment.
        0 | 1 => ChartStyleColours::AccentCycle,
        col => ChartStyleColours::Monochrome(col - 1),
    }
}

/// The automatic colour `c:style@val` assigns to the `index`-th of
/// `count` plotted series (or, for a pie's `c:varyColors`, the `index`-th
/// of `count` points).
///
/// One turn of the family's own colour pattern covers
/// [`ACCENT_SLOTS`] series for [`ChartStyleColours::AccentCycle`] and a
/// single series for [`ChartStyleColours::Monochrome`]; the shade/tint
/// step is applied per *turn*, not per series, which is why a
/// four-series accent-cycle chart gets four plain accents and a
/// four-series monochrome chart gets four steps of one.
///
/// The step itself spans an **exclusive** -70%..+70%: with `turns` turns
/// plotted the `t`-th takes `(t + 1) / (turns + 1) * 140% - 70%`, so
/// neither endpoint is ever used and an odd turn count puts one turn on
/// the untransformed accent. Derived from PowerPoint's own exports of
/// `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slides 6 and 7,
/// whose four monochrome series measure as shade 58000 / shade 86000 /
/// tint 86000 / tint 58000 — i.e. steps of -42%, -14%, +14%, +42%, which
/// is `(t + 1) / 5 * 140% - 70%` exactly, on both slides independently.
/// A single measured series count cannot by itself distinguish that
/// formula from other ramps agreeing at four, and no fixture in this
/// corpus plots a monochrome style at any other count; the exclusive
/// -70%..+70% reading is the one the measurement supports and is
/// disclosed as fitted at `count == 4` only.
pub(crate) fn auto_series_colour(style: u32, index: usize, count: usize) -> AutoSeriesColour {
    let colours = chart_style_colours(style);
    let turn_len = match colours {
        ChartStyleColours::AccentCycle => ACCENT_SLOTS,
        ChartStyleColours::Monochrome(_) => 1,
    };
    let accent_slot = match colours {
        ChartStyleColours::AccentCycle => u32::try_from(index % ACCENT_SLOTS).unwrap_or(0) + 1,
        ChartStyleColours::Monochrome(slot) => slot,
    };
    // `count` is a plotted-series count, so it is >= 1 whenever this is
    // reached at all; `saturating_sub` only guards a caller that passes 0.
    let turn = index / turn_len;
    let turns = count.saturating_sub(1) / turn_len;
    AutoSeriesColour {
        accent_slot,
        fade_permille: fade_permille(turn, turns),
    }
}

/// `(turn + 1) / (turns + 2) * 140000 - 70000`, rounded half-away-from-
/// zero, in percent-1000ths — [`auto_series_colour`]'s own step, split
/// out so it can be read and tested as the arithmetic it is. `turns` is
/// the *largest* turn index, so `turns + 2` is the exclusive-endpoint
/// divisor.
fn fade_permille(turn: usize, turns: usize) -> i64 {
    let num = i128::from(i64::try_from(turn).unwrap_or(i64::MAX).saturating_add(1)) * 140_000;
    let den = i128::from(i64::try_from(turns).unwrap_or(i64::MAX).saturating_add(2));
    let scaled = (num + den / 2) / den;
    i64::try_from(scaled).unwrap_or(0) - 70_000
}

/// `c:barChart/c:grouping@val` (`ST_BarGrouping`) — how a bar chart's
/// several series share one category slot.
///
/// The two stacked members differ only in a normalisation step, which is
/// why they are read and painted together: `stacked` lays each category's
/// series values end to end in their own units, `percentStacked` divides
/// each by that category's own absolute total first, so every column ends
/// at 100%. Implementing one without the other would leave the sibling
/// silently painting as `clustered`.
///
/// `standard` is ECMA's own fourth `ST_BarGrouping` member and is mapped
/// onto [`BarGrouping::Clustered`] here rather than given a variant: a
/// bar chart's `standard` differs from `clustered` only in a 3-D chart's
/// own depth axis (each series gets its own row in depth instead of its
/// own slice of one slot), which this 2-D painter has no way to express
/// and which no file in this corpus authors on a `c:barChart`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarGrouping {
    /// `"clustered"`, `"standard"`, an unrecognized value, or an absent
    /// `c:grouping` — ECMA's own documented default and what every
    /// non-stacked chart in this corpus authors.
    #[default]
    Clustered,
    /// `"stacked"` — series values laid end to end in their own units.
    Stacked,
    /// `"percentStacked"` — each category's series values normalised to
    /// its own absolute total, so every column fills the axis' own
    /// `0%..100%`.
    PercentStacked,
}

/// Which `c:plotArea` chart-type element this frame's own chart data
/// authors — see the module doc comment's item 1 for the exact selection
/// rule (first recognized child, combo charts narrowed to their first
/// plotted type).
///
/// The variant set is exactly CHT-REQ-1's v1 plot-type set; the
/// first-type-only narrowing for combo charts is CHT-REQ-2's deferral
/// row, not an oversight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    /// `c:barChart`. `horizontal` is `c:barDir@val == "bar"` (categories
    /// run top-to-bottom, values run left-to-right) as opposed to `"col"`
    /// (categories left-to-right, values bottom-to-top) — ECMA's own two
    /// `ST_BarDir` values; an absent/unrecognized `c:barDir` degrades to
    /// `false` (`"col"`, ECMA's own documented default).
    BarCol {
        /// `true` for `c:barDir val="bar"`.
        horizontal: bool,
    },
    /// `c:lineChart`.
    Line,
    /// `c:pieChart`.
    Pie,
    /// `c:scatterChart`.
    Scatter,
    /// `c:radarChart`.
    Radar,
}

/// One class of chart text's own character style, as far as this slice
/// paints text at all — read from a `c:txPr/a:p/a:pPr/a:defRPr`, which
/// is where every chart part in this corpus puts it (a chart's text is
/// styled per *element*, not per run: `c:catAx`, `c:valAx`, `c:legend`,
/// `c:title` and `c:chartSpace` each carry at most one `c:txPr`, and
/// their `a:p` is an empty style-carrier paragraph with no runs in it).
///
/// Every field is `Option`, so a missing one falls through to the next
/// element in [`parse_chart_space`]'s own resolution order rather than
/// masking it with a default — the same "absent is not the same as
/// authored-default" discipline the rest of this module has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChartTextStyle {
    /// `a:defRPr@sz`, hundredths of a point. Ignored (left `None`)
    /// outside `100..=40_000`, ECMA's own `ST_TextFontSize` range.
    pub sz_centipt: Option<i32>,
    /// `a:defRPr@b`.
    pub bold: Option<bool>,
    /// `a:defRPr/a:solidFill`, base colour plus its transform chain —
    /// the chain matters: every modern PowerPoint chart writes its
    /// label colour as `tx1` with `a:lumMod val="65000"` and
    /// `a:lumOff val="35000"`, which is the `595959` grey those labels
    /// actually render in, not black.
    pub color: Option<FillRef>,
    /// `a:defRPr/a:latin@typeface` — the face this element's text is
    /// authored in, verbatim and un-substituted (the engine's own
    /// `crate::fonts::family_for_typeface` does the substituting, at the
    /// paint site, exactly as it already does for ordinary shape text).
    ///
    /// **Read for the same reason the size beside it is.** A chart part
    /// names its face right here, and a renderer that reads only the
    /// size paints every label in whatever default face it happens to
    /// have — correct size, wrong metrics. `None` means nothing is
    /// authored at this element, which is not the same as "the default
    /// face": the render side resolves an unauthored face from the
    /// chart's own theme (`crate::render::chart_paint_additions`), the
    /// way PowerPoint does.
    ///
    /// An empty `typeface=""` is `None`, not `Some("")` — PowerPoint
    /// writes the empty form for a genuinely unset slot, the identical
    /// rule [`crate::theme::read_font_scheme`] already applies to the
    /// theme's own latin slots.
    pub latin: Option<String>,
}

impl ChartTextStyle {
    /// Field-wise fallback: `self`'s own authored fields win, `outer`
    /// fills every gap. Used to walk the `c:catAx` -> `c:valAx` ->
    /// `c:legend` -> `c:chartSpace` inheritance chain.
    #[must_use]
    fn or(self, outer: &ChartTextStyle) -> ChartTextStyle {
        ChartTextStyle {
            sz_centipt: self.sz_centipt.or(outer.sz_centipt),
            bold: self.bold.or(outer.bold),
            color: self.color.or_else(|| outer.color.clone()),
            latin: self.latin.or_else(|| outer.latin.clone()),
        }
    }
}

/// One authored paragraph of a chart title's own `c:title/c:tx/c:rich`
/// — its concatenated `a:r/a:t` text and the size its runs ask for.
///
/// Separate from [`ChartTextStyle`] on purpose: that type carries one
/// *element's* `c:txPr/a:defRPr` style, which a title's rich text does
/// not go through at all. A `c:rich` title sizes itself per run, inside
/// `a:p/a:r/a:rPr@sz`, and the two paragraphs of a real title routinely
/// disagree.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChartTitlePara {
    /// Every `a:r/a:t` in this `a:p`, concatenated in document order,
    /// with nothing inserted between runs (the runs of one paragraph are
    /// one continuous string; `"Average scores around age"` + `" 1"`
    /// is `"Average scores around age 1"`, not a doubled space).
    pub text: String,
    /// What this paragraph's own runs ask to be painted in, over its own
    /// `a:pPr/a:defRPr` — size, weight and colour, each left `None` when
    /// nothing in the paragraph authors it so the painter falls back to
    /// the chart's own resolved title style.
    ///
    /// Reading it is not optional detail. Every `c:title` in
    /// `poi_LIBRE_OFFICE-100610-0.pptx` styles itself here and nowhere
    /// else — `sz="1862" b="0"` in `595959` grey, in both the `a:pPr/
    /// a:defRPr` and the run's own `a:rPr` — and none of them authors a
    /// `c:title/c:txPr` at all, which is the only place
    /// [`RawChart::title_style`] looks.
    pub style: ChartTextStyle,
}

/// A chart element's own outline (`c:spPr/a:ln`) -- the colour it is
/// drawn in, plus its width in EMU.
///
/// Real and visible: `poi_chart-texture-bg.pptx` and
/// `poi_chart-picture-bg.pptx` both author
/// `c:chartSpace/c:spPr/a:ln w="28575"` filled `accent1` +
/// `lumMod 75000`, and PowerPoint draws a 3px `2F5597` frame right
/// around the whole chart on both. Painting nothing there left about
/// 8,500 pixels of solid colour missing from each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartLine {
    /// `a:ln/a:solidFill`, base colour plus transform chain. An
    /// `a:noFill` (or any non-solid fill) yields no [`ChartLine`] at
    /// all rather than a transparent one.
    pub color: FillRef,
    /// `a:ln@w`, EMU. [`DEFAULT_CHART_LINE_W_EMU`] when absent or zero.
    pub width_emu: i64,
}

/// `c:majorTickMark@val`: where an axis' major tick marks go. ECMA's default, for an element that is absent, is `cross`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TickMark {
    /// `none`.
    None,
    /// `in`: towards the plot.
    In,
    /// `out`: away from the plot.
    Out,
    /// `cross`: both ways.
    #[default]
    Cross,
}

/// How an axis' own line is authored (`c:catAx/c:spPr/a:ln`, `c:valAx/c:spPr/a:ln`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AxisLine {
    /// Nothing authored: PowerPoint's default axis line (a 1 px rule in `868686`).
    #[default]
    Default,
    /// `a:ln` with `a:noFill`: no axis line.
    None,
    /// `a:ln` with a solid fill and a width.
    Styled(ChartLine),
}

/// `c:marker/c:symbol@val` — which glyph a line/scatter series paints at
/// each of its own data points.
///
/// Only the shapes this renderer can actually draw are named; every other
/// `ST_MarkerStyle` (`star`, `x`, `plus`, `dash`, `dot`, `picture`, …)
/// resolves to [`MarkerSymbol::Other`], which paints the same circle
/// [`MarkerSymbol::Circle`] does rather than nothing — a marker of the
/// wrong outline is much closer to PowerPoint than a missing one.
/// `c:symbol val="none"` is [`MarkerSymbol::None`] and paints nothing at
/// all, which is the *only* value that suppresses a marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerSymbol {
    /// `"none"` — no marker painted.
    None,
    /// `"circle"`.
    Circle,
    /// `"square"`.
    Square,
    /// `"diamond"`.
    Diamond,
    /// `"triangle"`.
    Triangle,
    /// Any other `ST_MarkerStyle`, painted as a circle.
    Other,
}

/// One `c:marker` — a series' own point glyph, or (inside a `c:dPt`) one
/// single point's override of it.
///
/// Real and visible: `poi_aascu.org_workarea_downloadasset.aspx_id=
/// 5864.pptx`'s `chart5.xml` authors a `c:lineChart` series whose line is
/// `a:noFill` and whose entire visible content is
/// `<c:symbol val="circle"/><c:size val="8"/>` filled `FF0000` — 18 red
/// dots that are the only thing that series contributes to the slide.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartMarker {
    /// `c:symbol@val`. Absent `c:symbol` inside a present `c:marker`
    /// resolves to [`MarkerSymbol::Other`] (ECMA leaves the element
    /// optional and PowerPoint then picks from its own symbol cycle;
    /// painting *a* marker is the closer degrade).
    pub symbol: MarkerSymbol,
    /// `c:size@val`, the marker's own **diameter in points**
    /// (`ST_MarkerSize`, documented range `2..=72`). `None` when absent —
    /// the caller applies ECMA's own documented default of `7`.
    pub size_pt: Option<i64>,
    /// `c:marker/c:spPr/a:solidFill`'s own base colour reference. `None`
    /// falls back to the series' own colour at the call site.
    pub fill: Option<FillColorRef>,
    /// `c:marker/c:spPr/a:ln/a:solidFill` — the ring around the marker.
    pub outline: Option<FillColorRef>,
}

/// One `c:ser`, narrowly lifted (see the module's own doc comment for the
/// exact scope).
#[derive(Debug, Clone, PartialEq)]
pub struct RawChartSeries {
    /// `c:tx`'s own cached/direct name, or `None` when absent/unparseable
    /// (an unnamed series — legend/series-color-cycle callers fall back
    /// to a positional label, never a fabricated name).
    pub name: Option<String>,
    /// `c:val` (or scatter's own `c:yVal`)'s cached values, in
    /// [`VALUE_MICROS_SCALE`] units, dense over `0..c:ptCount`. A blank
    /// cached point (`c:pt` absent for some `idx`, or an unparseable
    /// `c:v`) degrades to `0`, not a dropped point — this slice paints a
    /// zero-height bar / a point at the axis baseline rather than
    /// skipping the category entirely (keeps every series' own point
    /// count aligned with [`RawChart::categories`]).
    pub values: Vec<i64>,
    /// Scatter only: `c:xVal`'s own cached *numeric* values (same
    /// [`VALUE_MICROS_SCALE`] units), when `c:xVal` is a real `c:numRef`
    /// with every point present and parseable. `None` when `c:xVal` is a
    /// `c:strRef` (this slice's own driving scatter fixture authors
    /// exactly that — the category labels reused as x "values", which
    /// are not numeric at all) or any point is missing/unparseable —
    /// [`crate::render::chart_paint_additions`]'s own scatter geometry
    /// falls back to each point's plain 1-based position when this is
    /// `None`, matching what real PowerPoint does with a non-numeric x
    /// series (confirmed against the driving fixture's own PowerPoint
    /// export: points land at x = 1, 2, 3, 4).
    pub x_values: Option<Vec<i64>>,
    /// `c:spPr/a:solidFill`'s own base color reference (scheme or direct
    /// RGB only — gradient/picture/pattern fills resolve `None`, the
    /// module doc comment's own disclosed narrowing). `None` when
    /// absent/unresolvable: the caller's own accent-color cycle applies,
    /// matching how real PowerPoint auto-assigns a series color when
    /// none is authored.
    pub color: Option<FillColorRef>,
    /// Which of [`Self::values`]' own points the file actually cached a
    /// `c:pt` for, dense over the same range. **`values` cannot answer
    /// this**: it degrades a blank point to `0`, which is
    /// indistinguishable from a real authored zero — and the difference
    /// is visible, because `c:dispBlanksAs val="gap"` (ECMA's own default,
    /// and what every chart in this corpus authors) means PowerPoint
    /// draws *nothing* at a blank point rather than a marker sitting on
    /// the axis. `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
    /// slide 11's line series caches 19 of its own 28 points; PowerPoint
    /// plots 18 markers (19 less the one point a `c:dPt` silences), not
    /// 28.
    ///
    /// A bar series deliberately ignores this and keeps painting its
    /// degraded `0` — a zero-height bar is invisible either way.
    pub present: Vec<bool>,
    /// `c:ser/c:marker` — this series' own point glyph. `None` when the
    /// element is absent entirely.
    pub marker: Option<ChartMarker>,
    /// Point indices whose own `c:dPt/c:marker/c:symbol val="none"`
    /// silences [`Self::marker`] for that point alone. Ascending, and
    /// small: the driving fixture authors four.
    pub marker_off_points: Vec<usize>,
    /// `c:ser/c:spPr/a:ln/a:noFill` — the series' own connecting line is
    /// explicitly suppressed. A marker-only line series (exactly what
    /// `chart5.xml`'s 1995 series is) authors this; painting the
    /// connecting polyline anyway would draw a red zig-zag across a chart
    /// PowerPoint renders as loose dots.
    pub line_none: bool,
    /// `c:ser/c:spPr/a:ln@w` in EMU, when authored (and positive): the line's own width. `None`: PowerPoint's default for a line series,
    /// 2.25 pt, which the painter supplies.
    pub line_width_emu: Option<i64>,
    /// `c:ser/c:spPr/a:ln` with a solid fill: the outline of each of a bar series' bars (`poi_aascu` slide 7: 1 pt black). `None`: no outline.
    pub outline: Option<ChartLine>,
}

/// One additional `c:plotArea` chart-type element beyond the first — the
/// other half of a **combo chart**.
///
/// `c:plotArea` may hold several chart-type children sharing one pair of
/// axes, and [`find_chart_type_node`] deliberately narrows to the first
/// (CHT-REQ-2's deferral row). That narrowing silently dropped an entire
/// visible series on the one corpus file that uses it:
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`'s
/// `chart5.xml` pairs a `c:barChart` (28 navy columns, "2005") with a
/// `c:lineChart` (18 red dots, "1995") over the same `c:catAx`/`c:valAx`,
/// and only the bars were drawn.
///
/// An overlay carries no geometry inputs of its own: it shares the
/// primary's category list, value-axis bounds and plot rectangle, which
/// is exactly what sharing an `c:axId` pair means.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartOverlay {
    /// This element's own plot type.
    pub kind: ChartKind,
    /// Its `c:ser` children, document order.
    pub series: Vec<RawChartSeries>,
}

/// ECMA-376's own default for `c:bar3DChart/c:gapDepth@val`
/// (`ST_GapAmount`, `150`) — the empty depth in front of and behind a row
/// of 3-D bars, as a percentage of one bar's own depth.
const DEFAULT_GAP_DEPTH_PCT: i64 = 150;

/// What a `c:bar3DChart`/`c:pie3DChart` adds on top of its 2-D sibling's
/// model — present on [`RawChart::three_d`] only when the plot area's
/// primary chart-type element is one of those two.
///
/// **Why this is a side record and not a new [`ChartKind`].** A 3-D bar
/// chart has exactly the 2-D bar chart's categories, series, gap width,
/// legend and title; only the geometry the painter builds from them
/// differs. Keeping [`RawChart::kind`] at [`ChartKind::BarCol`]/
/// [`ChartKind::Pie`] lets every shared decision (legend entries, title,
/// plot reservation) stay one code path, and the painter branches on
/// this field alone — which is also what guarantees a 2-D chart, whose
/// field is `None`, cannot be reached by any of the new code.
///
/// Real and visible: `poi_aascu.org_workarea_downloadasset.aspx_id=5864.
/// pptx` slide 5 (21 teal 3-D columns) and five slides of
/// `poi_LIBRE_OFFICE-100610-0.pptx` (one `c:bar3DChart` and one
/// `c:pie3DChart` each) rendered nothing at all where the chart belongs,
/// because neither element was a recognized plot type.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart3D {
    /// `c:view3D/c:rotX@val`, degrees — the elevation. `None` when absent:
    /// the caller supplies the per-type default (PowerPoint draws an
    /// absent value as 15 for a bar chart — measured, see
    /// `crate::render::paint_bar3d` — and the files' own authored 30 for
    /// every pie in this corpus).
    pub rot_x_deg: Option<i32>,
    /// `c:view3D/c:rotY@val`, degrees — the rotation. `None` when absent
    /// (20 for a bar chart, measured the same way).
    pub rot_y_deg: Option<i32>,
    /// `c:view3D/c:rAngAx@val` — right-angle axes, i.e. an oblique
    /// projection in which the front face of every bar is an undistorted
    /// 2-D rectangle and depth is a fixed screen-space offset. `None` when
    /// absent.
    pub right_angle_axes: Option<bool>,
    /// `c:view3D/c:depthPercent@val` (`ST_DepthPercent`, 20..=2000,
    /// default 100).
    pub depth_pct: i64,
    /// `c:bar3DChart/c:gapDepth@val` (`ST_GapAmount`, 0..=500, default
    /// [`DEFAULT_GAP_DEPTH_PCT`]). `0` for a pie.
    pub gap_depth_pct: i64,
    /// `c:floor/c:spPr`.
    pub floor: Chart3DSurface,
    /// `c:backWall/c:spPr`.
    pub back_wall: Chart3DSurface,
    /// `c:sideWall/c:spPr`.
    pub side_wall: Chart3DSurface,
    /// `c:valAx/c:delete val="1"` — the value axis draws no labels (its
    /// gridlines, a separate element, still draw).
    pub value_axis_deleted: bool,
    /// `c:catAx/c:delete val="1"` — no category labels and no tick marks.
    pub category_axis_deleted: bool,
    /// `c:catAx/c:majorTickMark@val == "none"`.
    pub category_ticks_none: bool,
    /// The primary series' own `c:dLbls/c:showVal` (or the chart-type
    /// element's), with the label's own `c:txPr` style — `None` when no
    /// value label is shown.
    pub data_labels: Option<ChartTextStyle>,
    /// The value labels' number format is a whole-number one (`0` or
    /// `#,##0`) — the labels' own `c:dLbls/c:numFmt@formatCode` when
    /// authored, else the first series' `c:val` cache `c:formatCode`. Any
    /// other format (above all `General`) prints the value as cached.
    pub data_labels_integer: bool,
    /// `c:view3D/c:perspective@val` (`ST_Perspective`, 0..=240, default
    /// 30). Only a pie reads it: right-angle axes have no perspective.
    pub perspective: i64,
    /// The first series' `c:dPt` fills, `(point index, colour)` — a
    /// varied-colour pie's per-slice colours. PowerPoint uses them over
    /// the theme's accent cycle: `poi_LIBRE_OFFICE-100610-0.pptx`'s pies
    /// author `5B9BD5`/`ED7D31`/`A5A5A5`/`FFC000` per point in a deck whose
    /// theme accents are `4F81BD`/`C0504D`/`9BBB59`/`8064A2`, and its export
    /// shows the per-point ones.
    pub point_colors: Vec<(usize, FillColorRef)>,
}

/// One 3-D chart wall or floor: `c:spPr`'s solid fill and its outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart3DSurface {
    /// `c:spPr/a:solidFill`. `None` for `a:noFill`, an absent element, or
    /// any other fill kind.
    pub fill: Option<FillColorRef>,
    /// `c:spPr/a:ln`.
    pub line: SurfaceLine,
}

/// A 3-D wall/floor outline as the file authors it.
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceLine {
    /// No `c:spPr/a:ln` at all (or no element): PowerPoint's own default,
    /// which for the floor is a visible grey outline.
    Default,
    /// `a:ln/a:noFill`.
    None,
    /// `a:ln/a:solidFill`.
    Solid(FillRef),
}

/// `c:legend/c:legendPos@val` — where [`crate::render::
/// chart_paint_additions`] lays out the legend swatch/label column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPos {
    /// `"r"`, or `c:legend` present with `c:legendPos` absent (ECMA's own
    /// documented default).
    Right,
    /// `"l"`.
    Left,
    /// `"t"`.
    Top,
    /// `"b"`.
    Bottom,
    /// `"tr"`.
    TopRight,
}

/// `c:chartSpace/c:spPr` or `c:plotArea/c:spPr`'s own background fill —
/// the chart's *own* background, distinct from its data geometry (series
/// bars/wedges/lines) and distinct from the slide's own background behind
/// the whole chart frame. Confirmed against this task's own real driving
/// fixtures: `Test_Examples/pptx/poi_chart-picture-bg.pptx`'s
/// `c:chartSpace/c:spPr` authors a bare `a:blipFill` (a photo stretched
/// across the whole chart frame, `<a:stretch><a:fillRect/></a:stretch>`,
/// no insets) with its `c:plotArea/c:spPr` left `a:noFill` — the picture
/// shows through the axes/legend/title area too, not just the plot
/// rectangle.
///
/// Only the two fill kinds every real fixture in this task's own scope
/// authors are read — a directly-authored solid color
/// ([`scheme_or_srgb_color_in`], the identical scheme-or-direct-RGB-only
/// scope [`RawChartSeries::color`]'s own doc comment already discloses)
/// or a picture fill. Gradient/pattern/group fills resolve `None` at the
/// [`sp_pr_bg_fill`] call site, same disclosed narrowing.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartBgFill {
    /// `c:spPr/a:solidFill`'s own base color reference.
    Solid(FillColorRef),
    /// `c:spPr/a:blipFill`.
    Picture {
        /// `a:blip@r:embed`'s own relationship id, read verbatim — this
        /// module stays raw-XML-only (no [`xenon_model::package::Package`]
        /// reaches this far), so resolving it to real media-part bytes is
        /// one layer up, in [`crate::render::
        /// resolve_slide_chart_background_images`], the exact same
        /// "resolve the raw rid here, chase it to bytes at the render
        /// layer" split [`xenon_model::tree::Picture::image_rel`]/
        /// [`crate::image::resolve_slide_images`] already establish for an
        /// ordinary `p:pic`.
        rid: String,
        /// `a:stretch/a:fillRect`'s own `[l, t, r, b]` Pct1000 insets,
        /// verbatim, `0` for any absent attribute — the identical
        /// [`crate::theme::shape_blip_fill_stretch_rect`] convention
        /// (that function's own doc comment has the exact sign/semantics
        /// account). `[0, 0, 0, 0]` for a bare `<a:fillRect/>` or an
        /// absent `a:stretch` altogether, both meaning "stretch to exactly
        /// the fill area" — every real fixture in this task's own scope
        /// authors exactly that.
        stretch_rect: [i32; 4],
        /// `a:blipFill/a:tile` — ECMA-376's *other* `EG_FillModeProperties`
        /// branch, mutually exclusive with the `a:stretch` `stretch_rect`
        /// above: the image repeats at its own **native** size (its bytes'
        /// declared physical resolution, not its pixel count at an assumed
        /// 96 DPI) scaled by `@sx`/`@sy`, instead of being stretched once
        /// across the fill area. `None` — the common case — for an
        /// `a:stretch` fill or a `a:blipFill` with no
        /// `EG_FillModeProperties` child at all, leaving this fill on the
        /// pre-existing stretch path.
        ///
        /// A chart's own `c:spPr` is the **third** place `a:tile` is
        /// authored in a real deck, after a slide background (`p:bg`,
        /// `crate::theme::bg_blip_fill_tile`) and an ordinary shape's
        /// `p:spPr` (`crate::theme::shape_blip_fill_tile`) — and it is a
        /// genuinely separate code path from both, because a chart frame
        /// never becomes an ordinary `p:sp`: `crate::render::
        /// chart_paint_additions` synthesizes its background rect itself.
        /// Neither of those two readers can see a `c:chartSpace`, which is
        /// why this reads the same four attributes from this module's own
        /// `RawTree` rather than reusing either.
        ///
        /// **Motivating fixture**: `Test_Examples/pptx/
        /// poi_chart-texture-bg.pptx`'s `ppt/charts/chart1.xml` gives
        /// `c:chartSpace/c:spPr` `<a:blipFill><a:blip r:embed="rId3"/>
        /// <a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none"
        /// algn="tl"/></a:blipFill>` over a 128x128px JPEG whose JFIF
        /// header declares 75 DPI. Autocorrelating PowerPoint's own COM
        /// export of that slide finds a horizontal tile period of **164
        /// px** (`128 / 75 in * 96 px/in = 163.84`); without this read the
        /// chart painted one copy of that 128px tile stretched across the
        /// whole ~856x570px chart frame, i.e. a ~5x magnification that
        /// blurs the weave away entirely.
        tile: Option<BgTileInfo>,
    },
}

/// One chart frame's own narrowly-lifted content (see the module's own
/// doc comment for the exact scope) — the typed model of CHT-REQ-1 /
/// CHT-REQ-4, stage 2 of CHT-REQ-3's pipeline.
#[derive(Debug, Clone, PartialEq)]
pub struct RawChart {
    /// The plotted chart type.
    pub kind: ChartKind,
    /// The shared category axis labels (`c:cat`, taken from the first
    /// series — the module doc comment's own item 3), dense over
    /// `0..c:ptCount`. Empty for a chart with no `c:cat` at all (every
    /// scatter chart: x comes from `c:xVal`, not a category list).
    pub categories: Vec<String>,
    /// Every `c:ser`, document order.
    pub series: Vec<RawChartSeries>,
    /// Every *other* chart-type element on the same `c:plotArea`, in
    /// document order after the one [`Self::kind`] names — see
    /// [`ChartOverlay`]. Empty for the ordinary single-type chart, which
    /// is 32 of this corpus' own 33 chart parts.
    pub overlays: Vec<ChartOverlay>,
    /// The value axis's own authored `c:valAx/c:scaling/c:min` and
    /// `c:max`, in [`VALUE_MICROS_SCALE`] units — `None` on either side
    /// when that bound is left to auto-scaling (the overwhelmingly common
    /// case). See [`value_axis_bounds`] for why an authored bound wins
    /// outright over the computed range.
    /// `c:plotArea/c:layout/c:manualLayout[@layoutTarget="inner"]` as
    /// `[x, y, w, h]` fractions of the chart frame, in millionths, or
    /// `None` when the deck authors no inner layout (the common case) —
    /// see [`plot_area_inner_layout`].
    pub plot_area_inner: Option<[i64; 4]>,
    pub value_axis_min: Option<i64>,
    /// [`Self::value_axis_min`]'s upper sibling.
    pub value_axis_max: Option<i64>,
    /// `c:valAx/c:majorUnit@val` — the gridline spacing the file states,
    /// in [`VALUE_MICROS_SCALE`] units. `None` when it is left to
    /// PowerPoint, which is every chart in this corpus but one.
    ///
    /// ECMA-376 §21.2.2.108: a stated major unit is the spacing, not a
    /// hint, so it replaces the computed step outright the same way an
    /// authored bound replaces a computed bound. The one file that
    /// states it — `poi_aascu.org_workarea_downloadasset.aspx_
    /// id=5864.pptx` slide 11, `majorUnit val="10"` beside its
    /// `max val="70"` — already happens to get 10 out of the
    /// computation, so reading it moves nothing in this corpus; what it
    /// buys is that the computation underneath can now be corrected
    /// without putting that slide's seven gridlines at risk.
    pub value_axis_major_unit: Option<i64>,
    /// `c:barChart/c:gapWidth@val` — the empty space between two
    /// adjacent category clusters, as a percentage of one bar's own
    /// width (`ST_GapAmount`, ECMA's own documented default `150` when
    /// the element is absent). `0` for any non-bar chart, where the
    /// value is meaningless and never consulted.
    ///
    /// Clamped to `ST_GapAmount`'s own documented `0..=500` range, so a
    /// corrupt value can never drive the denominator in
    /// [`crate::render::bar_slot_span`] to zero or negative.
    pub bar_gap_width_pct: i64,
    /// `c:barChart/c:overlap@val` — how much each series' own bar
    /// overlaps the previous one within a category cluster, as a
    /// percentage of one bar's width (`ST_Overlap`, ECMA's own
    /// documented default `0`). A **negative** value is a real, common
    /// authoring: modern PowerPoint's own default clustered bar chart
    /// writes `-27`, which *separates* the series' bars by 27% of a bar
    /// width instead of overlapping them (confirmed against
    /// `poi_chart-slide-bg.pptx`'s own PowerPoint export, whose three
    /// 35px-wide bars sit 9.5px apart — exactly 27%). `0` for any
    /// non-bar chart.
    ///
    /// Clamped to `ST_Overlap`'s own documented `-100..=100`.
    pub bar_overlap_pct: i64,
    /// `c:barChart/c:grouping@val` — see [`BarGrouping`].
    /// [`BarGrouping::Clustered`] for every non-bar chart, where the
    /// element is either absent or governs geometry this module does not
    /// read.
    pub bar_grouping: BarGrouping,
    /// A 2-D bar chart's own value labels (`c:dLbls/c:showVal`) with the
    /// label's own `c:txPr` style, or `None` when no value label is
    /// shown — [`Chart3D::data_labels`]' 2-D counterpart, read by the
    /// same [`data_labels_of`].
    ///
    /// A stacked bar chart's labels are centred in their segments; a clustered one's hang off the outer end of each bar
    /// ([`Self::bar_data_labels_outside`], PowerPoint's default position for a clustered bar: its box 3 pt beyond the bar's end, centred on the
    /// bar). Per-point `c:dLbl` nudges and the collision avoidance PowerPoint applies when two clustered bars' labels meet are not modelled.
    pub bar_data_labels: Option<ChartTextStyle>,
    /// The value labels' `c:dLblPos` is `outEnd` or absent (the clustered default): they hang off the bars' outer ends. Any other position
    /// (`ctr`, `inEnd`, `inBase`) is not placed, and such a chart paints no clustered labels.
    pub bar_data_labels_outside: bool,
    /// [`Self::bar_data_labels`]' number format is a whole-number one --
    /// the same `c:dLbls/c:numFmt@formatCode`-then-cache rule
    /// [`Chart3D::data_labels_integer`] uses.
    pub bar_data_labels_integer: bool,
    /// The style the labels with no class of their own paint with (radar and pie labels, 3-D charts, the fallback of a data label) —
    /// `c:catAx`'s own `c:txPr`, then `c:valAx`'s, then `c:chartSpace`'s, merged field-wise in that order. **The legend's is NOT in the
    /// chain**: an axis that authors no size is drawn at the chart space's (`poi_aascu` slide 16: axes with no size beside a 16 pt
    /// legend), and the legend has [`Self::legend_style`] of its own. The two axes have [`Self::cat_style`] and [`Self::val_style`].
    /// Charts whose axes and legend are styled alike (`poi_chart-slide-bg.pptx`'s `sz="1197"` on all three) read the same from any of them.
    pub label_style: ChartTextStyle,
    /// The category axis' own text style: `c:catAx/c:txPr` over `c:chartSpace`'s. [`Self::label_style`] folds every axis into one; the two
    /// axes of a chart routinely differ (`poi_aascu` slide 8: categories 20 pt bold, values 16 pt bold; slide 9: 10 pt and 20 pt), so the
    /// painter reads these two for the label class each one owns.
    pub cat_style: ChartTextStyle,
    /// `c:valAx/c:crossBetween@val == "midCat"`: the value axis crosses the category axis ON a tick, so a line chart's first and last
    /// points sit on the plot's edges. `false` for `between` (and for an absent element): the axis crosses BETWEEN two categories and
    /// every point sits at the centre of its slot -- what PowerPoint writes for an ordinary line chart.
    pub cross_between_mid_cat: bool,
    /// PowerPoint lays this chart out by its AUTOMATIC rules and nothing adds a band to them ([`crate::chart_layout`]): one category axis and
    /// one value axis, both drawn with their labels at the edge of the plot (`c:tickLblPos` `nextTo` or `low`; not deleted, not titled, not
    /// crossing elsewhere, not in reverse order), no data table, and no manual layout or overlay on the plot area, the title or the legend.
    pub auto_layout: bool,
    /// The category and the value axis' own lines, and their major tick marks (`c:majorTickMark`, `cross` when absent).
    pub cat_axis_line: AxisLine,
    pub val_axis_line: AxisLine,
    pub cat_tick_mark: TickMark,
    pub val_tick_mark: TickMark,
    /// `c:plotArea/c:spPr/a:ln` with a solid fill: a rule round the plot's inside rectangle (`poi_aascu` slide 7: 1 pt black).
    pub plot_area_border: Option<ChartLine>,
    /// `c:majorGridlines/c:spPr/a:ln@w`, when authored: the gridlines' own width, EMU (`poi_aascu` slide 7: 0.25 pt). `None`: PowerPoint's 0.75 pt.
    pub gridline_width_emu: Option<i64>,
    /// `c:catAx/c:tickLblPos val="low"`: the category labels stay at the plot's edge even where the category axis crosses the plot's middle (data
    /// below zero) -- without it, a negative value puts them beside the axis, inside the plot, where the automatic layout has no band for them.
    pub cat_labels_low: bool,
    /// `c:lineChart/c:marker@val == "1"`: markers are on for the chart, so a series that authors no `c:marker` of its own is drawn with
    /// PowerPoint's AUTOMATIC symbol for its position (diamond, square, triangle, ...). `false` for any other chart type.
    pub line_chart_markers: bool,
    /// The value axis' own text style: `c:valAx/c:txPr` over `c:chartSpace`'s (see [`Self::cat_style`]).
    pub val_style: ChartTextStyle,
    /// The chart title's own style — `c:title`'s own `c:txPr` over
    /// `c:chartSpace`'s.
    pub title_style: ChartTextStyle,
    /// The `+mn-lt` latin slot of this chart part's **own**
    /// `themeOverride` part, when it declares one — `ppt/charts/
    /// _rels/chartN.xml.rels` carrying a
    /// `.../relationships/themeOverride` edge to a `a:themeOverride`
    /// document with its own `a:fontScheme`.
    ///
    /// **A chart may not live under the slide's theme.** A chart part
    /// that carries a theme override resolves its unauthored text
    /// against *that* theme's font scheme, not the one its slide
    /// inherits — `chart3.xml` of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` is such
    /// a chart, and the deck holds nine different themes whose minor
    /// latin slots disagree (Calibri, Arial and Lucida Sans Unicode all
    /// appear), so taking the slide's answer for a chart that overrode
    /// it is a real, visible mistake and not a theoretical one.
    ///
    /// `None` when the chart declares no override, has an unresolvable
    /// one, or its override authors no `a:fontScheme/a:minorFont/
    /// a:latin` — the render side then falls through to the slide's own
    /// theme, the same graceful degrade every other chart field has.
    /// Set by [`load_chart`] (which can see the package's rel graph);
    /// [`parse_chart_space`], which sees only one part's tree, always
    /// leaves it `None`.
    pub theme_override_minor_latin: Option<String>,
    /// The **colour scheme** of this chart part's own `themeOverride`
    /// part, when it declares one -- the sibling of
    /// [`Self::theme_override_minor_latin`], reached by the same
    /// `ppt/charts/_rels/chartN.xml.rels` edge.
    ///
    /// **A theme override overrides the colours too, and that is what it
    /// is usually FOR.** The font slot was read from these parts and the
    /// colour scheme was not, so a chart that recoloured itself by
    /// overriding the theme still drew its series out of the slide's
    /// palette. `Test_Examples/pptx/lo_oox_chart-theme-override.pptx` is
    /// the fixture, and is about nothing else: its
    /// `ppt/theme/themeOverride1.xml` differs from the deck's
    /// `theme1.xml` in exactly one slot, `accent1` `4472C4` -> `FF0000`,
    /// and PowerPoint's own export draws the bars **red** where this
    /// engine drew them theme blue.
    ///
    /// `None` when the chart declares no override, has an unresolvable
    /// one, or its override carries no `a:clrScheme` -- the render side
    /// then resolves against the slide's own scheme, the same graceful
    /// degrade every other field here has. Set by [`load_chart`];
    /// [`parse_chart_space`], which sees one part's tree and no rel
    /// graph, always leaves it `None`.
    pub theme_override_scheme: Option<ColorScheme>,
    /// `c:chartSpace/c:spPr/a:ln` -- the outline around the whole chart
    /// frame. `None` for the `<a:ln><a:noFill/></a:ln>` every other
    /// chart in this corpus authors.
    pub chart_space_border: Option<ChartLine>,
    /// `c:valAx/c:majorGridlines/c:spPr/a:ln/a:solidFill` (or
    /// `c:catAx`'s, for a radar chart's own concentric rings), base
    /// colour plus transform chain. `None` when the gridlines are
    /// authored bare (`<c:majorGridlines/>`), which is what every
    /// pre-2013 PowerPoint file in this corpus does and what
    /// [`crate::render::CHART_GRIDLINE_DEFAULT_COLOR`] exists for.
    pub gridline_color: Option<FillRef>,
    /// Any `c:valAx` on this plot area authors a direct `c:majorGridlines`
    /// child.
    pub value_axis_gridlines: bool,
    /// Any `c:catAx` on this plot area authors a direct `c:majorGridlines`
    /// child (real files only author this for a radar chart's own
    /// concentric-polygon gridlines; a bar/line/scatter category axis
    /// authoring it would paint the identical geometry
    /// [`crate::render::chart_paint_additions`]'s own value-axis
    /// gridlines already draw, so this slice reads it but only
    /// [`ChartKind::Radar`] geometry ever consults it).
    pub category_axis_gridlines: bool,
    /// The legend's own position, or `None` when `c:legend` is absent
    /// entirely (no legend painted).
    pub legend: Option<LegendPos>,
    /// `c:legend/c:layout/c:manualLayout` as `[x, y, w, h]` fractions of
    /// the chart frame, in millionths — the legend's own stated box,
    /// which **overrides `c:legendPos` outright** when present.
    ///
    /// The two disagree routinely and the manual layout is the one
    /// PowerPoint honours: `chart5.xml` of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` authors
    /// `c:legendPos val="r"` *and* a manual layout at
    /// `x=0.263, y=0.025, w=0.419, h=0.091` — a wide, short box centred
    /// across the top of the frame, nothing like a right-hand column.
    /// Reading only the position put that chart's legend against the
    /// middle of its right edge, ~300px from where PowerPoint draws it.
    ///
    /// Unlike [`Self::plot_area_inner`] there is no `c:layoutTarget`
    /// here: a legend's manual layout is always its own outer box.
    pub legend_manual: Option<[i64; 4]>,
    /// `c:legend`'s own `c:txPr` character style, kept separate from
    /// [`Self::label_style`] (which merges it *under* the axes' own and
    /// is therefore usually the axes' size, not the legend's). Real
    /// files do differ: `chart5.xml` authors `sz="1000"` on both axes and
    /// `sz="1200"` on its legend.
    pub legend_style: ChartTextStyle,
    /// `c:catAx/c:txPr/a:bodyPr@rot`, 60000ths of a degree, when the file
    /// authors a real rotation for its category labels.
    ///
    /// **`None` also covers PowerPoint's own "auto" sentinel.** Five
    /// charts in this corpus write `rot="-60000000"` (-1000°, far outside
    /// `ST_Angle`'s own documented `-5400000..=5400000`), which is not a
    /// rotation at all — PowerPoint lays those labels out horizontally.
    /// Only a value inside the documented range is kept.
    pub cat_label_rot_60kdeg: Option<i32>,
    /// Whether `c:chart` authors a `c:title` element at all.
    ///
    /// **Absent is not the same as empty.** PowerPoint's own auto-title
    /// (the lone series' name, or the literal `Chart Title`) is what it
    /// shows for a `<c:title>` that carries no `c:tx`; a chart with *no*
    /// `c:title` element shows no title whatever
    /// `c:autoTitleDeleted` says. Seven chart parts in this corpus omit
    /// it, and this renderer painted a fabricated bold heading on every
    /// one of them — a bold "2005" across the top of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11,
    /// where PowerPoint's own export has nothing.
    pub has_title_element: bool,
    /// [`ChartKind::Radar`] only: `c:radarStyle@val == "filled"` — the
    /// series' own closed loop paints a translucent-in-real-PowerPoint,
    /// plain-solid-in-this-slice fill in addition to its outline (a
    /// disclosed simplification: real PowerPoint's own default series
    /// fill alpha for a filled radar is not reproduced, just opaque).
    pub radar_filled: bool,
    /// `c:title/c:tx/c:rich`'s own plain concatenated run text, when
    /// authored explicitly. `None` when `c:title` is absent, deleted
    /// (`c:autoTitleDeleted val="1"`), or present with no explicit
    /// `c:tx` at all — the common real-PowerPoint-authored case for
    /// every one of this task's own five single-series driving fixtures,
    /// where PowerPoint itself auto-generates a title from the lone
    /// series' own name (`c:autoTitleDeleted val="0"`, no `c:tx`); that
    /// heuristic is applied by the caller
    /// (`crate::render::chart_paint_additions`), which has the resolved
    /// series list this module's own parse does too but is where every
    /// other "what actually gets painted" decision already lives.
    pub explicit_title: Option<String>,
    /// `c:title/c:tx/c:rich`'s own authored paragraphs, in order, each
    /// with the size its own runs ask for — [`RawChart::explicit_title`]
    /// *before* it was flattened into one space-joined line.
    ///
    /// A real multi-paragraph title is not decoration: slide 16 of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` carries
    /// three of them, each a 14pt heading paragraph over a 12pt
    /// parenthetical, and PowerPoint's own export breaks between the two
    /// and paints them at their two different sizes. Flattening lost
    /// both the break and the size.
    ///
    /// Empty whenever `explicit_title` is `None`, and never empty when
    /// it is `Some` (the two are built from the same walk).
    pub title_paras: Vec<ChartTitlePara>,
    /// `c:title/c:layout/c:manualLayout/c:y@val`, in millionths of the
    /// chart frame's own height — where the file puts the top of the
    /// title block, when it says.
    ///
    /// Read on its own rather than through [`manual_layout_box`]
    /// because a title's layout routinely authors **only** `c:x` and
    /// `c:y`, no `c:w`/`c:h`, which that function rejects outright. Two
    /// of the three charts on
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide
    /// 16 do exactly that, and both sit 11px above where the automatic
    /// placement puts them.
    ///
    /// `c:x` is deliberately not carried: the same two charts' titles
    /// are measurably *not* left-aligned on it (their ink centres land
    /// 8.5px right and 2px left of their frame centres, in opposite
    /// directions), so no placement this slice can express fits it
    /// better than centring already does.
    pub title_manual_y: Option<i64>,
    /// `c:autoTitleDeleted@val` — `true` only for an explicit `"1"`;
    /// absent or any other value is ECMA's own documented default
    /// (`false`, a title is shown). When `true`, no title paints at all,
    /// not even the auto-generated single-series-name fallback.
    pub auto_title_deleted: bool,
    /// `c:chartSpace/c:spPr`'s own background fill — see [`ChartBgFill`]'s
    /// own doc comment for the exact scope. `None` for `a:noFill`, an
    /// absent `c:spPr`, or an unrecognized fill kind.
    pub chart_space_bg: Option<ChartBgFill>,
    /// `c:plotArea/c:spPr`'s own background fill — [`RawChart::
    /// chart_space_bg`]'s own sibling, one level in. `None` for `a:noFill`
    /// (every one of
    /// this task's own five single-chart-type driving fixtures plus
    /// `poi_chart-picture-bg.pptx` itself), an absent `c:spPr`, or an
    /// unrecognized fill kind.
    pub plot_area_bg: Option<ChartBgFill>,
    /// The 3-D half of a `c:bar3DChart`/`c:pie3DChart` — see [`Chart3D`].
    /// `None` for every 2-D chart.
    pub three_d: Option<Chart3D>,
    /// `c:chartSpace/c:style@val` (`ST_Style`, 1..=48) — which cell of
    /// PowerPoint's own built-in chart style gallery this chart uses.
    /// [`DEFAULT_CHART_STYLE`] when the element is absent or carries a
    /// value outside the range.
    ///
    /// The only thing read off it is the *automatic* series colour
    /// family — see [`chart_style_colours`] / [`auto_series_colour`] and
    /// [`crate::render`]'s own `resolve_chart_color`. The gallery row's
    /// effects (bevels, shadows, gradient series fills, dark-background
    /// variants) are not implemented and this field is deliberately not
    /// consulted for them. A series with an authored `c:spPr` fill is
    /// unaffected either way.
    pub style: u32,
}

/// Scan a `p:graphicFrame`'s own [`UnknownBag`] (`xenon_model::tree::
/// GraphicFrame::unknown`) for its `a:graphic` child and, within it, a
/// `<c:chart r:id="…"/>`'s own relationship id — the exact
/// [`crate::diagram::diagram_data_rel_id_in_graphic_frame_bag`] technique
/// (including that function's own reason for scanning the tag's attribute
/// span only up to its first bare `>`, not `find(['>', '/'])`: `c:chart`
/// conventionally carries `xmlns:c`/`xmlns:r` declarations whose URL
/// values are full of `/` bytes, which would truncate the span before
/// `r:id` is ever reached). `None` when there is no `a:graphic` entry at
/// all, no nested `c:chart`, or that element has no `r:id` attribute.
///
/// Callers are expected to already know this frame's `graphic_ref.uri` is
/// [`crate::shape_kind::CHART_GRAPHIC_DATA_URI`] before calling this —
/// same "caller already classified it" posture as every other bag scanner
/// in this crate.
///
/// Stage 1-to-2 hand-off of CHT-REQ-3's resolution chain.
#[must_use]
pub fn chart_rel_id_in_graphic_frame_bag(bag: &UnknownBag) -> Option<String> {
    let graphic_bytes = bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"graphic".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(graphic_bytes).ok()?;
    let chart_start = find_tag_start(text, "chart")?;
    let tag_end = text[chart_start..].find('>')? + chart_start;
    let tag_text = &text[chart_start..tag_end];
    let needle = "r:id=\"";
    let attr_start = tag_text.find(needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// The two-part navigation [`chart_rel_id_in_graphic_frame_bag`]'s own
/// `r:id` feeds: `(slide part, r:id)` -> the chart part
/// (`ppt/charts/chart1.xml`, typically) -> [`parse_chart_space`]. Same
/// `rel_graph().edge(...).navigable_target()` chain
/// [`crate::diagram::load_dsp_shapes`] already uses (a dangling/external/
/// self-loop edge, a missing part, or unparseable XML all resolve `None`
/// here, same graceful degrade).
///
/// Stage 2 of CHT-REQ-3's resolution chain; the refusal to chase
/// `c:externalData` into a linked or embedded workbook is CHT-REQ-4
/// (and SEC-REQ-4 for the network half).
#[must_use]
pub fn load_chart(
    package: &Package,
    slide_part_name: &str,
    chart_rid: &str,
    xml_limits: &XmlLimits,
) -> Option<RawChart> {
    let chart_part_name = package
        .rel_graph()
        .edge(slide_part_name, chart_rid)?
        .navigable_target()?;
    let chart_tree = package.part(chart_part_name)?.xml(xml_limits).ok()?;
    let mut chart = parse_chart_space(chart_tree)?;
    chart.theme_override_minor_latin =
        chart_theme_override_minor_latin(package, chart_part_name, xml_limits);
    chart.theme_override_scheme =
        chart_theme_override_color_scheme(package, chart_part_name, xml_limits);
    Some(chart)
}

/// This chart part's own `themeOverride` part's colour scheme --
/// [`RawChart::theme_override_scheme`]'s own resolver, and
/// [`chart_theme_override_minor_latin`]'s exact shape: the same
/// `rel_graph().edges_from(...)` -> `navigable_target()` ->
/// `package.part(...)` hop keyed by the **chart part's** rels, the same
/// last-segment match on the relationship type so a transitional/strict
/// namespace difference cannot make the edge invisible, and the same
/// `None` for a dangling, external or self-looping edge, a missing part,
/// unparseable XML, or an override with no `a:clrScheme`.
///
/// The two resolvers stay separate rather than sharing one walk: an
/// override that carries a font scheme and no colour scheme (or the
/// reverse) must still yield the half it does carry, and each field's
/// `None` has to mean "this override said nothing about *this*", not
/// "something about this override failed".
fn chart_theme_override_color_scheme(
    package: &Package,
    chart_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<ColorScheme> {
    let target = package
        .rel_graph()
        .edges_from(chart_part_name)
        .into_iter()
        .find(|e| e.type_uri.rsplit('/').next() == Some("themeOverride"))
        .and_then(|e| e.navigable_target())
        .map(str::to_string)?;
    let tree = package.part(&target)?.xml(xml_limits).ok()?;
    read_color_scheme(tree)
}

/// This chart part's own `themeOverride` part's `+mn-lt` latin slot —
/// [`RawChart::theme_override_minor_latin`]'s own resolver.
///
/// One more hop along the identical `rel_graph().edges_from(...)` ->
/// `navigable_target()` -> `package.part(...)` chain [`load_chart`]
/// itself just took, keyed by the **chart part's** rels
/// (`ppt/charts/_rels/chartN.xml.rels`) rather than the slide's — that
/// is where a chart's own theme override is declared, exactly as
/// [`crate::render::resolve_slide_chart_background_images`] already
/// documents for a chart's own `r:embed`.
///
/// The relationship type is matched on its last segment
/// (`.../officeDocument/2006/relationships/themeOverride`) so a
/// transitional/strict namespace difference in the prefix cannot make
/// the edge invisible. A dangling, external or self-looping edge, a
/// missing part, unparseable XML, or an override with no font scheme
/// all resolve `None` — never a fabricated face.
fn chart_theme_override_minor_latin(
    package: &Package,
    chart_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<String> {
    let target = package
        .rel_graph()
        .edges_from(chart_part_name)
        .into_iter()
        .find(|e| e.type_uri.rsplit('/').next() == Some("themeOverride"))
        .and_then(|e| e.navigable_target())
        .map(str::to_string)?;
    let tree = package.part(&target)?.xml(xml_limits).ok()?;
    read_font_scheme(tree).minor_latin
}

/// `c:chartSpace/c:chart` -> [`RawChart`] (see the module's own doc
/// comment for the exact scope). `None` when there is no `c:chart`, no
/// `c:plotArea`, no recognized chart-type child, or that chart-type
/// element has zero `c:ser` children — nothing to lay geometry out with,
/// the same "never a half-built value" posture
/// [`crate::table::table_in_graphic_frame_bag`] already has for a
/// gridCol-less `a:tblGrid`. Each `None` route here is a CHT-REQ-3
/// degrade path; the data-source handling is CHT-REQ-4.
#[must_use]
pub fn parse_chart_space(tree: &RawTree) -> Option<RawChart> {
    let chart = direct_child_by_local(tree, tree.root_index(), b"chart")?;
    let plot_area = direct_child_by_local(tree, chart, b"plotArea")?;
    let Some((kind, type_node)) = find_chart_type_node(tree, plot_area) else {
        trace_unrecognized_plot_area(tree, plot_area);
        return None;
    };

    let ser_nodes = direct_children_by_local(tree, type_node, b"ser");
    if ser_nodes.is_empty() {
        chart_trace(&format!(
            "chart: `{}` has no c:ser; nothing to paint",
            String::from_utf8_lossy(element_local_tag(tree, type_node))
        ));
        return None;
    }

    let mut categories = Vec::new();
    let series = parse_series_of(tree, type_node, kind, &mut categories);

    // Every *other* chart-type element sharing this plot area — see
    // [`ChartOverlay`]. Their categories never replace the primary's
    // (they share one `c:catAx`), so the scratch vector below is
    // discarded.
    let overlays: Vec<ChartOverlay> = other_chart_type_nodes(tree, plot_area, type_node)
        .into_iter()
        .filter_map(|(okind, onode)| {
            let mut scratch = Vec::new();
            let oseries = parse_series_of(tree, onode, okind, &mut scratch);
            (!oseries.is_empty()).then_some(ChartOverlay {
                kind: okind,
                series: oseries,
            })
        })
        .collect();

    // `c:gapWidth`/`c:overlap` live on the chart-type element itself
    // (`c:barChart`), not on either axis — read here, off `type_node`,
    // and only for a bar/column chart, where they are the sole thing
    // that decides how wide a bar is and how far apart two series' own
    // bars sit inside one category. Every other plot type leaves them
    // at a never-consulted `0`.
    let (bar_gap_width_pct, bar_overlap_pct) = if matches!(kind, ChartKind::BarCol { .. }) {
        (
            direct_child_by_local(tree, type_node, b"gapWidth")
                .and_then(|n| element_attr_utf8(tree, n, b"val"))
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(DEFAULT_BAR_GAP_WIDTH_PCT)
                .clamp(0, 500),
            direct_child_by_local(tree, type_node, b"overlap")
                .and_then(|n| element_attr_utf8(tree, n, b"val"))
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0)
                .clamp(-100, 100),
        )
    } else {
        (0, 0)
    };
    // `c:grouping` and the 2-D value-label switch live on the same
    // chart-type element, and both are meaningless off a bar chart:
    // `c:lineChart`/`c:areaChart` author their own `c:grouping` with a
    // different member set (`ST_Grouping`), which nothing here reads.
    let (bar_grouping, bar_data_labels, bar_data_labels_integer, bar_data_labels_outside) =
        if matches!(kind, ChartKind::BarCol { .. }) {
            (
                bar_grouping_of(tree, type_node),
                data_labels_of(tree, type_node),
                data_labels_integer_of(tree, type_node),
                data_labels_outside_of(tree, type_node),
            )
        } else {
            (BarGrouping::Clustered, None, false, false)
        };
    // Label/title character style, resolved down the same element
    // chain PowerPoint itself inherits along: the category axis' own
    // `c:txPr` first (it is the one every file authors), then the value
    // axis', then the legend's, then the chart space's own document-
    // level default. `ChartTextStyle::or` merges field-wise, so a file
    // that authors only a size on the axis and only a colour on the
    // chart space still gets both.
    let space_style = tx_pr_style(tree, tree.root_index());
    let legend_style = direct_child_by_local(tree, chart, b"legend")
        .map(|l| tx_pr_style(tree, l))
        .unwrap_or_default()
        .or(&space_style);
    let mut axis_style = ChartTextStyle::default();
    for tag in [b"catAx".as_slice(), b"valAx".as_slice()] {
        for axis in direct_children_by_local(tree, plot_area, tag) {
            axis_style = axis_style.or(&tx_pr_style(tree, axis));
        }
    }
    let label_style = axis_style.or(&space_style);
    // The two axes, each over the chart space's own: the first `c:catAx` / `c:valAx` (a chart with two of one kind is a secondary-axis
    // chart, which this module does not model).
    let axis_style_of = |tag: &[u8]| -> ChartTextStyle {
        direct_children_by_local(tree, plot_area, tag)
            .into_iter()
            .next()
            .map(|axis| tx_pr_style(tree, axis))
            .unwrap_or_default()
            .or(&space_style)
    };
    let cat_style = axis_style_of(b"catAx");
    let val_style = axis_style_of(b"valAx");
    let line_chart_markers = matches!(kind, ChartKind::Line)
        && direct_child_by_local(tree, type_node, b"marker")
            .and_then(|n| element_attr_utf8(tree, n, b"val"))
            .is_some_and(|v| matches!(v.trim(), "1" | "true"));
    let cross_between_mid_cat = direct_children_by_local(tree, plot_area, b"valAx")
        .into_iter()
        .next()
        .and_then(|axis| direct_child_by_local(tree, axis, b"crossBetween"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .is_some_and(|v| v.trim() == "midCat");
    let auto_layout = auto_layout_of(tree, chart, plot_area);
    let first_axis = |tag: &[u8]| {
        direct_children_by_local(tree, plot_area, tag)
            .into_iter()
            .next()
    };
    let (cat_axis, val_axis) = (first_axis(b"catAx"), first_axis(b"valAx"));
    let cat_axis_line = axis_line_of(tree, cat_axis);
    let val_axis_line = axis_line_of(tree, val_axis);
    let cat_tick_mark = tick_mark_of(tree, cat_axis);
    let val_tick_mark = tick_mark_of(tree, val_axis);
    let plot_area_border = sp_pr_line(tree, plot_area);
    let gridline_width_emu = val_axis
        .and_then(|ax| direct_child_by_local(tree, ax, b"majorGridlines"))
        .and_then(|g| direct_child_by_local(tree, g, b"spPr"))
        .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))
        .and_then(|ln| element_attr_utf8(tree, ln, b"w"))
        .and_then(|w| w.trim().parse::<i64>().ok())
        .filter(|w| *w > 0);
    let cat_labels_low = direct_children_by_local(tree, plot_area, b"catAx")
        .into_iter()
        .next()
        .and_then(|ax| direct_child_by_local(tree, ax, b"tickLblPos"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .is_some_and(|v| v.trim() == "low");
    let bar_data_labels = bar_data_labels.map(|style| style.or(&space_style));
    // The chart space's text size is NOT the title's: PowerPoint sets a title that authors no size at 120% of it (`poi_line-chart`, `poi_bar-chart`
    // and `poi_scatter-chart` put `sz="1800"` on the chart space and draw their titles at 21.6 pt -- the title rectangle is 29.365 pt tall, 1.2207 x
    // 21.6 + 3), which the renderer applies to a title with no size here. Weight, colour and face do fall back to the chart space's.
    let title_own = direct_child_by_local(tree, chart, b"title")
        .map(|t| tx_pr_style(tree, t))
        .unwrap_or_default();
    let title_style = ChartTextStyle {
        sz_centipt: title_own.sz_centipt,
        ..title_own.or(&space_style)
    };
    let gridline_color = major_gridline_color(tree, plot_area);
    let chart_space_border = sp_pr_line(tree, tree.root_index());
    let value_axis_gridlines = has_major_gridlines(tree, plot_area, b"valAx");
    let category_axis_gridlines = has_major_gridlines(tree, plot_area, b"catAx");
    let legend = legend_of(tree, chart);
    let legend_manual = direct_child_by_local(tree, chart, b"legend")
        .and_then(|l| direct_child_by_local(tree, l, b"layout"))
        .and_then(|layout| direct_child_by_local(tree, layout, b"manualLayout"))
        .and_then(|m| manual_layout_box(tree, m));
    let cat_label_rot_60kdeg = direct_children_by_local(tree, plot_area, b"catAx")
        .into_iter()
        .find_map(|ax| {
            let tx_pr = direct_child_by_local(tree, ax, b"txPr")?;
            let body_pr = direct_child_by_local(tree, tx_pr, b"bodyPr")?;
            let rot = element_attr_utf8(tree, body_pr, b"rot")?
                .trim()
                .parse::<i32>()
                .ok()?;
            // `ST_Angle`'s own documented range. PowerPoint's `-60000000`
            // "auto" sentinel lands far outside it — see the field's own
            // doc comment.
            (rot != 0 && (-5_400_000..=5_400_000).contains(&rot)).then_some(rot)
        });
    let has_title_element = direct_child_by_local(tree, chart, b"title").is_some();
    let radar_filled = matches!(kind, ChartKind::Radar) && is_radar_filled(tree, type_node);
    let (explicit_title, title_paras, auto_title_deleted) = title_of(tree, chart);
    let title_manual_y = direct_child_by_local(tree, chart, b"title")
        .and_then(|t| direct_child_by_local(tree, t, b"layout"))
        .and_then(|l| direct_child_by_local(tree, l, b"manualLayout"))
        .and_then(|m| direct_child_by_local(tree, m, b"y"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| (v.clamp(0.0, 1.0) * 1_000_000.0).round() as i64);
    // `c:chartSpace/c:spPr` is a direct sibling of `c:chart` at the
    // document root (this function's own test fixtures below, and every
    // real chart part this crate has seen, both confirm `c:chartSpace` IS
    // `tree.root_index()`); `c:plotArea/c:spPr` is one level into `chart`.
    let chart_space_bg = sp_pr_bg_fill(tree, tree.root_index());
    let plot_area_bg = sp_pr_bg_fill(tree, plot_area);

    let (value_axis_min, value_axis_max, value_axis_major_unit) =
        value_axis_bounds(tree, plot_area);
    let plot_area_inner = plot_area_inner_layout(tree, plot_area);
    let three_d = is_3d_chart_type(element_local_tag(tree, type_node))
        .then(|| chart_3d_of(tree, chart, plot_area, type_node));
    // `c:style` is a direct child of `c:chartSpace`, a sibling of
    // `c:chart` — not of `c:chart` itself.
    let style = direct_child_by_local(tree, tree.root_index(), b"style")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|v| CHART_STYLE_RANGE.contains(v))
        .unwrap_or(DEFAULT_CHART_STYLE);

    Some(RawChart {
        kind,
        categories,
        series,
        overlays,
        legend_manual,
        legend_style: legend_style.clone(),
        cat_label_rot_60kdeg,
        has_title_element,
        plot_area_inner,
        value_axis_min,
        value_axis_max,
        value_axis_major_unit,
        bar_gap_width_pct,
        bar_overlap_pct,
        bar_grouping,
        bar_data_labels,
        bar_data_labels_integer,
        bar_data_labels_outside,
        label_style,
        cat_style,
        cross_between_mid_cat,
        auto_layout,
        cat_axis_line,
        val_axis_line,
        cat_tick_mark,
        val_tick_mark,
        plot_area_border,
        gridline_width_emu,
        cat_labels_low,
        line_chart_markers,
        val_style,
        title_style,
        // Only `load_chart` can see the chart part's own rel graph; a
        // lone tree never carries a theme override.
        theme_override_minor_latin: None,
        theme_override_scheme: None,
        chart_space_border,
        gridline_color,
        value_axis_gridlines,
        category_axis_gridlines,
        legend,
        radar_filled,
        explicit_title,
        title_paras,
        title_manual_y,
        auto_title_deleted,
        chart_space_bg,
        plot_area_bg,
        three_d,
        style,
    })
}

/// [`RawChart::bar_grouping`]'s reader — `c:barChart/c:grouping@val`.
/// Anything other than the two stacked members (including an absent
/// element, ECMA's own `clustered` default, and the `standard` member
/// [`BarGrouping`]'s own doc comment accounts for) is
/// [`BarGrouping::Clustered`], so this can only ever move a file that
/// literally says `stacked` or `percentStacked`.
fn bar_grouping_of(tree: &RawTree, type_node: usize) -> BarGrouping {
    match direct_child_by_local(tree, type_node, b"grouping")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .as_deref()
        .map(str::trim)
    {
        Some("stacked") => BarGrouping::Stacked,
        Some("percentStacked") => BarGrouping::PercentStacked,
        _ => BarGrouping::Clustered,
    }
}

/// `c:bar3DChart` and `c:pie3DChart` — the two 3-D plot types this module
/// recognizes (as the *primary* type only; see [`find_chart_type_node`]).
fn is_3d_chart_type(local: &[u8]) -> bool {
    matches!(local, b"bar3DChart" | b"pie3DChart")
}

/// [`Chart3D`]'s reader: `c:view3D` off `c:chart`, the walls and floor off
/// `c:chart`, axis deletion off the plot area's axes, and the gap depth
/// and value labels off the chart-type element itself.
fn chart_3d_of(tree: &RawTree, chart: usize, plot_area: usize, type_node: usize) -> Chart3D {
    let view = direct_child_by_local(tree, chart, b"view3D");
    let view_int = |tag: &[u8]| -> Option<i64> {
        let n = direct_child_by_local(tree, view?, tag)?;
        element_attr_utf8(tree, n, b"val")?.trim().parse::<i64>().ok()
    };
    let rot_x_deg = view_int(b"rotX")
        .and_then(|v| i32::try_from(v.clamp(-90, 90)).ok());
    let rot_y_deg = view_int(b"rotY")
        .and_then(|v| i32::try_from(v.rem_euclid(360)).ok());
    let right_angle_axes = view
        .and_then(|v| direct_child_by_local(tree, v, b"rAngAx"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .map(|v| matches!(v.trim(), "1" | "true"));
    let depth_pct = view_int(b"depthPercent").unwrap_or(100).clamp(20, 2000);
    let gap_depth_pct = if element_local_tag(tree, type_node) == b"bar3DChart" {
        direct_child_by_local(tree, type_node, b"gapDepth")
            .and_then(|n| element_attr_utf8(tree, n, b"val"))
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(DEFAULT_GAP_DEPTH_PCT)
            .clamp(0, 500)
    } else {
        0
    };
    let surface = |tag: &[u8]| -> Chart3DSurface {
        let sp_pr = direct_child_by_local(tree, chart, tag)
            .and_then(|n| direct_child_by_local(tree, n, b"spPr"));
        let fill = sp_pr
            .and_then(|sp| direct_child_by_local(tree, sp, b"solidFill"))
            .and_then(|sf| scheme_or_srgb_color_in(tree, sf));
        let line = match sp_pr.and_then(|sp| direct_child_by_local(tree, sp, b"ln")) {
            None => SurfaceLine::Default,
            Some(ln) => {
                if direct_child_by_local(tree, ln, b"noFill").is_some() {
                    SurfaceLine::None
                } else {
                    direct_child_by_local(tree, ln, b"solidFill")
                        .and_then(|sf| solid_fill_ref_in(tree, sf))
                        .map_or(SurfaceLine::Default, SurfaceLine::Solid)
                }
            }
        };
        Chart3DSurface { fill, line }
    };
    let axis_deleted = |tag: &[u8]| -> bool {
        direct_children_by_local(tree, plot_area, tag)
            .into_iter()
            .next()
            .and_then(|ax| direct_child_by_local(tree, ax, b"delete"))
            .and_then(|n| element_attr_utf8(tree, n, b"val"))
            .is_some_and(|v| matches!(v.trim(), "1" | "true"))
    };
    let category_ticks_none = direct_children_by_local(tree, plot_area, b"catAx")
        .into_iter()
        .next()
        .and_then(|ax| direct_child_by_local(tree, ax, b"majorTickMark"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .is_some_and(|v| v.trim() == "none");
    Chart3D {
        rot_x_deg,
        rot_y_deg,
        right_angle_axes,
        depth_pct,
        gap_depth_pct,
        floor: surface(b"floor"),
        back_wall: surface(b"backWall"),
        side_wall: surface(b"sideWall"),
        value_axis_deleted: axis_deleted(b"valAx"),
        category_axis_deleted: axis_deleted(b"catAx"),
        category_ticks_none,
        data_labels: data_labels_of(tree, type_node),
        data_labels_integer: data_labels_integer_of(tree, type_node),
        perspective: view_int(b"perspective").unwrap_or(30).clamp(0, 240),
        point_colors: point_colors_of(tree, type_node),
    }
}

/// [`Chart3D::point_colors`]' reader: the first series' `c:dPt` entries
/// with both a `c:idx` and a `c:spPr/a:solidFill`.
fn point_colors_of(tree: &RawTree, type_node: usize) -> Vec<(usize, FillColorRef)> {
    let Some(ser) = direct_children_by_local(tree, type_node, b"ser").into_iter().next() else {
        return Vec::new();
    };
    direct_children_by_local(tree, ser, b"dPt")
        .into_iter()
        .filter_map(|d| {
            let idx = direct_child_by_local(tree, d, b"idx")
                .and_then(|n| element_attr_utf8(tree, n, b"val"))
                .and_then(|v| v.trim().parse::<usize>().ok())?;
            let color = direct_child_by_local(tree, d, b"spPr")
                .and_then(|sp| direct_child_by_local(tree, sp, b"solidFill"))
                .and_then(|sf| scheme_or_srgb_color_in(tree, sf))?;
            Some((idx, color))
        })
        .collect()
}

/// [`Chart3D::data_labels_integer`]'s reader.
fn data_labels_integer_of(tree: &RawTree, type_node: usize) -> bool {
    let first_ser = direct_children_by_local(tree, type_node, b"ser").into_iter().next();
    let authored = first_ser
        .and_then(|ser| direct_child_by_local(tree, ser, b"dLbls"))
        .or_else(|| direct_child_by_local(tree, type_node, b"dLbls"))
        .and_then(|d| direct_child_by_local(tree, d, b"numFmt"))
        .and_then(|n| element_attr_utf8(tree, n, b"formatCode"));
    let cached = || {
        first_ser
            .and_then(|ser| direct_child_by_local(tree, ser, b"val"))
            .and_then(|v| direct_child_by_local(tree, v, b"numRef"))
            .and_then(|r| direct_child_by_local(tree, r, b"numCache"))
            .and_then(|c| direct_child_by_local(tree, c, b"formatCode"))
            .and_then(|n| xenon_xml::text::element_text(tree, n).ok())
    };
    authored
        .or_else(cached)
        .is_some_and(|f| matches!(f.trim(), "0" | "#,##0"))
}

/// The value-label switch for a 3-D chart: the first series' own
/// `c:dLbls` (every 3-D chart in this corpus authors it there), else the
/// chart-type element's own `c:dLbls`. `Some(style)` only when that
/// element says `c:showVal val="1"`; the style is its own `c:txPr`.
///
/// Per-point `c:dLbl` overrides are not read: the one corpus file that
/// authors them (`poi_LIBRE_OFFICE-100610-0.pptx`'s pies) repeats the
/// series-level `showVal` on every one.
fn data_labels_of(tree: &RawTree, type_node: usize) -> Option<ChartTextStyle> {
    let d_lbls = direct_children_by_local(tree, type_node, b"ser")
        .into_iter()
        .next()
        .and_then(|ser| direct_child_by_local(tree, ser, b"dLbls"))
        .or_else(|| direct_child_by_local(tree, type_node, b"dLbls"))?;
    let show_val = direct_child_by_local(tree, d_lbls, b"showVal")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .is_some_and(|v| matches!(v.trim(), "1" | "true"));
    show_val.then(|| tx_pr_style(tree, d_lbls))
}

/// [`RawChart::bar_data_labels_outside`]'s reader: the same `c:dLbls` [`data_labels_of`] reads (the first series', else the chart-type
/// element's) says `outEnd` for `c:dLblPos`, or nothing.
fn data_labels_outside_of(tree: &RawTree, type_node: usize) -> bool {
    direct_children_by_local(tree, type_node, b"ser")
        .into_iter()
        .next()
        .and_then(|ser| direct_child_by_local(tree, ser, b"dLbls"))
        .or_else(|| direct_child_by_local(tree, type_node, b"dLbls"))
        .and_then(|d| direct_child_by_local(tree, d, b"dLblPos"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .is_none_or(|v| v.trim() == "outEnd")
}

/// `XENON_CHART_TRACE`: one line to stderr per chart part this module
/// declines, naming why. Silent otherwise, and it changes no pixel either
/// way -- the metafile decoders' `XENON_WMF_TRACE`/`XENON_EMF_TRACE`
/// precedent.
///
/// It exists because an unsupported plot type renders as *nothing*, with
/// no diagnostic at all: the corpus's two worst-scoring slides were blank
/// charts that went unnoticed for exactly that reason.
fn chart_trace(msg: &str) {
    if std::env::var_os("XENON_CHART_TRACE").is_some() {
        eprintln!("{msg}");
    }
}

/// Names every element child of a plot area that holds no chart type
/// this module recognizes -- `c:area3DChart`, `c:doughnutChart`, … --
/// under `XENON_CHART_TRACE`.
fn trace_unrecognized_plot_area(tree: &RawTree, plot_area: usize) {
    if std::env::var_os("XENON_CHART_TRACE").is_none() {
        return;
    }
    let RawKind::Element { children, .. } = &tree.node(plot_area).kind else {
        return;
    };
    let names: Vec<String> = children
        .iter()
        .filter(|&&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
        .map(|&c| String::from_utf8_lossy(element_local_tag(tree, c)).into_owned())
        .filter(|n| n.ends_with("Chart"))
        .collect();
    chart_trace(&format!(
        "chart: no recognized plot type in c:plotArea (found: [{}]); chart not painted",
        names.join(", ")
    ));
}

/// `node`'s own local element name, or empty for a non-element.
fn element_local_tag(tree: &RawTree, node: usize) -> &[u8] {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => local_tag(name),
        _ => b"",
    }
}

/// [`ChartBgFill`]'s own reader: `node`'s direct `c:spPr` child's own
/// `a:solidFill` (-> [`ChartBgFill::Solid`], via the same
/// [`scheme_or_srgb_color_in`] [`parse_ser_common`] already uses for a
/// series' own color) or `a:blipFill` (-> [`ChartBgFill::Picture`], its
/// own `a:blip@r:embed` plus whichever `EG_FillModeProperties` branch is
/// authored: `a:stretch/a:fillRect`'s insets, defaulting each side to `0`
/// the identical way [`crate::theme::shape_blip_fill_stretch_rect`] does
/// for an ordinary shape, and/or `a:tile`'s four repeat attributes, each
/// defaulted the identical way [`crate::theme::bg_blip_fill_tile`] does
/// for a slide background). The two are mutually exclusive in ECMA's own
/// grammar, so a fill authoring `a:tile` leaves `stretch_rect` at its
/// all-zero default and vice versa. `None` for `a:noFill`, an absent
/// `c:spPr`, or any other fill kind (`a:gradFill`, `a:pattFill`,
/// `a:grpFill`) — this reader's own disclosed narrowing,
/// [`ChartBgFill`]'s own doc comment has the real-fixture scope it was
/// sized to.
fn sp_pr_bg_fill(tree: &RawTree, node: usize) -> Option<ChartBgFill> {
    let sp_pr = direct_child_by_local(tree, node, b"spPr")?;
    if let Some(solid_fill) = direct_child_by_local(tree, sp_pr, b"solidFill") {
        return scheme_or_srgb_color_in(tree, solid_fill).map(ChartBgFill::Solid);
    }
    let blip_fill = direct_child_by_local(tree, sp_pr, b"blipFill")?;
    let blip = direct_child_by_local(tree, blip_fill, b"blip")?;
    let rid = element_attr_utf8(tree, blip, b"r:embed")?;
    let stretch_rect = direct_child_by_local(tree, blip_fill, b"stretch")
        .and_then(|stretch| direct_child_by_local(tree, stretch, b"fillRect"))
        .map(|fill_rect| {
            let side = |name: &[u8]| {
                element_attr_utf8(tree, fill_rect, name)
                    .and_then(|v| v.trim().parse::<i32>().ok())
                    .unwrap_or(0)
            };
            [side(b"l"), side(b"t"), side(b"r"), side(b"b")]
        })
        .unwrap_or([0, 0, 0, 0]);
    // `a:tile`, the other `EG_FillModeProperties` branch. Each of the four
    // attributes is defaulted independently to ECMA's own stated default
    // when absent or unparsable, the identical convention
    // `crate::theme::parse_tile_info_from_span` already applies for the
    // slide-background and shape cases — read here off this module's own
    // `RawTree` rather than through that function, which takes a raw
    // `UnknownBag` byte span no `c:chartSpace` parse ever produces.
    let tile = direct_child_by_local(tree, blip_fill, b"tile").map(|tile_node| {
        let num = |name: &[u8]| element_attr_utf8(tree, tile_node, name);
        BgTileInfo {
            sx_pct1000: num(b"sx")
                .and_then(|v| v.trim().parse::<i32>().ok())
                .unwrap_or(100_000),
            sy_pct1000: num(b"sy")
                .and_then(|v| v.trim().parse::<i32>().ok())
                .unwrap_or(100_000),
            tx_emu: num(b"tx")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0),
            ty_emu: num(b"ty")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0),
        }
    });
    Some(ChartBgFill::Picture {
        rid,
        stretch_rect,
        tile,
    })
}

/// `c:chart/c:title/c:tx/c:rich`'s own authored paragraphs — one
/// [`ChartTitlePara`] per `a:p` that carries any run text — the same
/// text flattened to one space-joined string (what
/// [`RawChart::explicit_title`] has always been), and
/// `c:chart/c:autoTitleDeleted@val`. `(None, vec![], false)` when
/// `c:title` itself is absent (no explicit text, title not deleted —
/// the caller's own single-series auto-title fallback still applies) or
/// has no `c:tx` at all (the common real-file case — module doc comment
/// item on [`RawChart::explicit_title`]).
fn title_of(tree: &RawTree, chart: usize) -> (Option<String>, Vec<ChartTitlePara>, bool) {
    let auto_title_deleted = direct_child_by_local(tree, chart, b"autoTitleDeleted")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .as_deref()
        == Some("1");
    // A `c:title/c:tx/c:rich` is AUTHORED text even when it holds none: the title was emptied, and paints nothing.
    let rich_authored = direct_child_by_local(tree, chart, b"title")
        .and_then(|title| direct_child_by_local(tree, title, b"tx"))
        .and_then(|tx| direct_child_by_local(tree, tx, b"rich"))
        .is_some();
    let paras = direct_child_by_local(tree, chart, b"title")
        .and_then(|title| {
            let tx = direct_child_by_local(tree, title, b"tx")?;
            let rich = direct_child_by_local(tree, tx, b"rich")?;
            let RawKind::Element { children, .. } = &tree.node(rich).kind else {
                return None;
            };
            let mut parts: Vec<ChartTitlePara> = Vec::new();
            for &p in children {
                let RawKind::Element {
                    name,
                    children: p_children,
                    ..
                } = &tree.node(p).kind
                else {
                    continue;
                };
                if local_tag(name) != b"p" {
                    continue;
                }
                let mut line = String::new();
                let mut style = ChartTextStyle::default();
                for &r in p_children {
                    let RawKind::Element { name, .. } = &tree.node(r).kind else {
                        continue;
                    };
                    if local_tag(name) != b"r" {
                        continue;
                    }
                    if let Some(t) = direct_child_by_local(tree, r, b"t")
                        .and_then(|n| xenon_xml::text::element_text(tree, n).ok())
                    {
                        line.push_str(&t);
                    }
                    // One paragraph paints in one style here, so the
                    // first run that authors a field wins it — except
                    // the size, where a paragraph whose runs disagree
                    // takes the largest, the line box PowerPoint itself
                    // would give it. Every multi-run title paragraph in
                    // this corpus authors one size across all its runs,
                    // so neither reduction is currently exercised by a
                    // real file; both only keep a mixed paragraph from
                    // silently picking whichever run came last.
                    if let Some(rpr) = direct_child_by_local(tree, r, b"rPr") {
                        let run = run_props_style(tree, rpr);
                        let sz = match (style.sz_centipt, run.sz_centipt) {
                            (Some(a), Some(b)) => Some(a.max(b)),
                            (a, b) => a.or(b),
                        };
                        style = style.or(&run);
                        style.sz_centipt = sz;
                    }
                }
                // `a:pPr/a:defRPr` is the paragraph's own fallback for
                // whatever its runs left unsaid.
                if let Some(def) = direct_child_by_local(tree, p, b"pPr")
                    .and_then(|ppr| direct_child_by_local(tree, ppr, b"defRPr"))
                {
                    style = style.or(&run_props_style(tree, def));
                }
                if !line.is_empty() {
                    parts.push(ChartTitlePara { text: line, style });
                }
            }
            (!parts.is_empty()).then_some(parts)
        })
        .unwrap_or_default();
    let joined = paras
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let explicit_title = (rich_authored || !joined.is_empty()).then_some(joined);
    (explicit_title, paras, auto_title_deleted)
}

/// The first recognized chart-type direct child of `c:plotArea` (module
/// doc comment item 1) plus that element's own node index (so the caller
/// can walk its `c:ser` children next).
///
/// `c:bar3DChart` and `c:pie3DChart` are recognized here, as primary
/// types, and deliberately **not** in [`other_chart_type_nodes`]: a 3-D
/// element riding along as a combo overlay on a 2-D chart would start
/// painting over that 2-D chart,
/// and no file in this corpus authors one. Each lifts to the same
/// [`ChartKind`] its 2-D sibling does ([`ChartKind::BarCol`],
/// [`ChartKind::Pie`]), with [`RawChart::three_d`] carrying what is
/// different.
fn find_chart_type_node(tree: &RawTree, plot_area: usize) -> Option<(ChartKind, usize)> {
    let RawKind::Element { children, .. } = &tree.node(plot_area).kind else {
        return None;
    };
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        let kind = match local_tag(name) {
            b"barChart" | b"bar3DChart" => {
                let horizontal = direct_child_by_local(tree, child, b"barDir")
                    .and_then(|n| element_attr_utf8(tree, n, b"val"))
                    .as_deref()
                    == Some("bar");
                ChartKind::BarCol { horizontal }
            }
            b"lineChart" => ChartKind::Line,
            b"pieChart" | b"pie3DChart" => ChartKind::Pie,
            b"scatterChart" => ChartKind::Scatter,
            b"radarChart" => ChartKind::Radar,
            _ => continue,
        };
        return Some((kind, child));
    }
    None
}

/// Every chart-type child of `c:plotArea` **except** `first` — the
/// combo-chart overlays ([`ChartOverlay`]), in document order. Empty for
/// the ordinary single-type plot area.
fn other_chart_type_nodes(
    tree: &RawTree,
    plot_area: usize,
    first: usize,
) -> Vec<(ChartKind, usize)> {
    let RawKind::Element { children, .. } = &tree.node(plot_area).kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &child in children {
        if child == first {
            continue;
        }
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        let kind = match local_tag(name) {
            b"barChart" => {
                let horizontal = direct_child_by_local(tree, child, b"barDir")
                    .and_then(|n| element_attr_utf8(tree, n, b"val"))
                    .as_deref()
                    == Some("bar");
                ChartKind::BarCol { horizontal }
            }
            b"lineChart" => ChartKind::Line,
            b"pieChart" => ChartKind::Pie,
            b"scatterChart" => ChartKind::Scatter,
            b"radarChart" => ChartKind::Radar,
            _ => continue,
        };
        out.push((kind, child));
    }
    out
}

/// Every `c:ser` of one chart-type element, lifted per [`RawChartSeries`].
/// `categories` is filled from the first series that has a `c:cat` and
/// left alone otherwise, so a caller with a category list already
/// resolved (a combo overlay, which shares the primary's `c:catAx`)
/// simply passes a scratch vector.
fn parse_series_of(
    tree: &RawTree,
    type_node: usize,
    kind: ChartKind,
    categories: &mut Vec<String>,
) -> Vec<RawChartSeries> {
    let ser_nodes = direct_children_by_local(tree, type_node, b"ser");
    let mut series = Vec::with_capacity(ser_nodes.len());
    for &ser in &ser_nodes {
        let (name, color) = parse_ser_common(tree, ser);
        let marker = direct_child_by_local(tree, ser, b"marker").map(|m| marker_of(tree, m));
        let marker_off_points = marker_off_points_of(tree, ser);
        let line_none = direct_child_by_local(tree, ser, b"spPr")
            .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))
            .is_some_and(|ln| direct_child_by_local(tree, ln, b"noFill").is_some());
        let line_width_emu = direct_child_by_local(tree, ser, b"spPr")
            .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))
            .and_then(|ln| element_attr_utf8(tree, ln, b"w"))
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|w| *w > 0);
        let value_tag: &[u8] = if matches!(kind, ChartKind::Scatter) {
            b"yVal"
        } else {
            b"val"
        };
        let (values, present) = value_child_dense_present(tree, ser, value_tag);
        let x_values = if matches!(kind, ChartKind::Scatter) {
            x_values_of(tree, ser)
        } else {
            if categories.is_empty() {
                *categories = categories_of(tree, ser);
            }
            None
        };
        series.push(RawChartSeries {
            name,
            values,
            x_values,
            color,
            present,
            marker,
            marker_off_points,
            line_none,
            line_width_emu,
            outline: sp_pr_line(tree, ser),
        });
    }
    series
}

/// One `c:marker` element -> [`ChartMarker`].
fn marker_of(tree: &RawTree, marker: usize) -> ChartMarker {
    let symbol = direct_child_by_local(tree, marker, b"symbol")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .map_or(MarkerSymbol::Other, |v| match v.trim() {
            "none" => MarkerSymbol::None,
            "circle" => MarkerSymbol::Circle,
            "square" => MarkerSymbol::Square,
            "diamond" => MarkerSymbol::Diamond,
            "triangle" => MarkerSymbol::Triangle,
            _ => MarkerSymbol::Other,
        });
    let size_pt = direct_child_by_local(tree, marker, b"size")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|v| (2..=72).contains(v));
    let sp_pr = direct_child_by_local(tree, marker, b"spPr");
    let fill = sp_pr
        .and_then(|sp| direct_child_by_local(tree, sp, b"solidFill"))
        .and_then(|sf| scheme_or_srgb_color_in(tree, sf));
    let outline = sp_pr
        .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))
        .and_then(|ln| direct_child_by_local(tree, ln, b"solidFill"))
        .and_then(|sf| scheme_or_srgb_color_in(tree, sf));
    ChartMarker {
        symbol,
        size_pt,
        fill,
        outline,
    }
}

/// `c:ser/c:dPt` entries whose own `c:marker/c:symbol val="none"`
/// silences that single point's marker — [`RawChartSeries::
/// marker_off_points`]. Only the suppression is read: a `c:dPt` that
/// *changes* a point's marker colour or size is not modelled (no corpus
/// file authors one), and one with no `c:idx` is skipped rather than
/// defaulted to point 0.
fn marker_off_points_of(tree: &RawTree, ser: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for d_pt in direct_children_by_local(tree, ser, b"dPt") {
        let suppressed = direct_child_by_local(tree, d_pt, b"marker")
            .and_then(|m| direct_child_by_local(tree, m, b"symbol"))
            .and_then(|s| element_attr_utf8(tree, s, b"val"))
            .is_some_and(|v| v.trim() == "none");
        if !suppressed {
            continue;
        }
        if let Some(idx) = direct_child_by_local(tree, d_pt, b"idx")
            .and_then(|n| element_attr_utf8(tree, n, b"val"))
            .and_then(|v| v.trim().parse::<usize>().ok())
        {
            out.push(idx);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// `c:ser`'s own name (`c:tx/c:strRef/c:strCache`'s first cached point,
/// or a direct `c:tx/c:v`) and directly-authored color
/// (`c:spPr/a:solidFill`).
fn parse_ser_common(tree: &RawTree, ser: usize) -> (Option<String>, Option<FillColorRef>) {
    let name = direct_child_by_local(tree, ser, b"tx").and_then(|tx| {
        if let Some(v) = direct_child_by_local(tree, tx, b"v") {
            return xenon_xml::text::element_text(tree, v).ok();
        }
        let cache = direct_child_by_local(tree, tx, b"strRef")
            .and_then(|sr| direct_child_by_local(tree, sr, b"strCache"))?;
        str_cache_dense(tree, cache).into_iter().next()
    });
    let color = direct_child_by_local(tree, ser, b"spPr")
        .and_then(|sppr| direct_child_by_local(tree, sppr, b"solidFill"))
        .and_then(|sf| scheme_or_srgb_color_in(tree, sf));
    (name, color)
}

/// `ser`'s `child_name` (`c:val` or `c:yVal`) -> dense values, each
/// blank/missing point defaulted `0` ([`RawChartSeries::values`]'s own
/// contract, unlike [`num_cache_dense`]'s sparse `Option`), **plus** the
/// presence mask that says which of those zeros were real — see
/// [`RawChartSeries::present`] for why a blank point and an authored zero
/// have to stay distinguishable.
///
/// ECMA's `CT_NumDataSource` is a choice: `c:numRef/c:numCache` (a
/// formula reference plus its own cached snapshot — every one of this
/// task's own five single-chart driving fixtures) *or* `c:numLit`
/// directly (an inline literal with no formula at all — confirmed
/// against `oxpt_CU018-Chart-Cached-Data-41.pptx`'s own real chart1.xml,
/// whose every series authors `c:val/c:numLit`, not `c:numRef`). Both
/// share the identical `c:ptCount`/`c:pt[@idx]/c:v` inner shape
/// [`num_cache_dense`] already reads, so this just widens which element
/// it is handed.
fn value_child_dense_present(
    tree: &RawTree,
    ser: usize,
    child_name: &[u8],
) -> (Vec<i64>, Vec<bool>) {
    let Some(v) = direct_child_by_local(tree, ser, child_name) else {
        return (Vec::new(), Vec::new());
    };
    let cache = direct_child_by_local(tree, v, b"numRef")
        .and_then(|nr| direct_child_by_local(tree, nr, b"numCache"))
        .or_else(|| direct_child_by_local(tree, v, b"numLit"));
    cache
        .map(|cache| {
            let sparse = num_cache_dense(tree, cache);
            let present = sparse.iter().map(Option::is_some).collect();
            let values = sparse.into_iter().map(Option::unwrap_or_default).collect();
            (values, present)
        })
        .unwrap_or_default()
}

/// `c:xVal` -> a real numeric series, only when every point is present
/// and parseable (see [`RawChartSeries::x_values`]'s own doc comment for
/// the all-or-nothing rule and its real-fixture rationale). Same
/// `c:numRef/c:numCache` **or** `c:numLit` choice as [`value_child_dense_present`].
fn x_values_of(tree: &RawTree, ser: usize) -> Option<Vec<i64>> {
    let xv = direct_child_by_local(tree, ser, b"xVal")?;
    let cache = direct_child_by_local(tree, xv, b"numRef")
        .and_then(|nr| direct_child_by_local(tree, nr, b"numCache"))
        .or_else(|| direct_child_by_local(tree, xv, b"numLit"))?;
    num_cache_dense(tree, cache).into_iter().collect()
}

/// `c:cat` -> dense category labels: a `c:strRef/c:strCache` or direct
/// `c:strLit` used verbatim, or a `c:numRef/c:numCache`/`c:numLit`
/// reformatted per [`format_value_micros`] (numeric categories — module
/// doc comment item 3's own disclosed "reasonable, not exact"
/// formatting). `c:strLit`/`c:numLit` are ECMA's own inline-literal
/// alternative to the formula-reference-plus-cache shape (same
/// `oxpt_CU018-Chart-Cached-Data-41.pptx` real-fixture evidence
/// [`value_child_dense_present`]'s own doc comment cites — that file's every
/// `c:cat` is a `c:strLit`, not `c:strRef`). Empty for any other/absent
/// `c:cat` shape (e.g. `c:multiLvlStrRef`, unsupported).
fn categories_of(tree: &RawTree, ser: usize) -> Vec<String> {
    let Some(cat) = direct_child_by_local(tree, ser, b"cat") else {
        return Vec::new();
    };
    let str_cache = direct_child_by_local(tree, cat, b"strRef")
        .and_then(|sr| direct_child_by_local(tree, sr, b"strCache"))
        .or_else(|| direct_child_by_local(tree, cat, b"strLit"));
    if let Some(cache) = str_cache {
        return str_cache_dense(tree, cache);
    }
    let num_cache = direct_child_by_local(tree, cat, b"numRef")
        .and_then(|nr| direct_child_by_local(tree, nr, b"numCache"))
        .or_else(|| direct_child_by_local(tree, cat, b"numLit"));
    if let Some(cache) = num_cache {
        return num_cache_dense(tree, cache)
            .into_iter()
            .map(|v| v.map(format_value_micros).unwrap_or_default())
            .collect();
    }
    Vec::new()
}

/// [`VALUE_MICROS_SCALE`]-scaled integer -> a plain decimal string,
/// trimming a trailing `.000000`/trailing zeros (`8200000` -> `"8.2"`,
/// `4000000` -> `"4"`) — used only for the rare numeric-category
/// fallback ([`categories_of`]); not a general number formatter (no
/// locale, no thousands separator, no `c:numFmt` — module doc comment's
/// own disclosed gap).
pub(crate) fn format_value_micros(v: i64) -> String {
    let sign = if v < 0 { "-" } else { "" };
    let abs = v.unsigned_abs();
    let whole = abs / VALUE_MICROS_SCALE.unsigned_abs();
    let frac = abs % VALUE_MICROS_SCALE.unsigned_abs();
    if frac == 0 {
        return format!("{sign}{whole}");
    }
    let frac_str = format!("{:06}", frac);
    let trimmed = frac_str.trim_end_matches('0');
    format!("{sign}{whole}.{trimmed}")
}

/// `c:numCache`/`c:strCache`'s own `c:ptCount@val` (dense length) and
/// `c:pt[@idx]/c:v` (sparse points, document order, an `idx` may
/// legally repeat or skip — a blank cell).
fn cache_points(tree: &RawTree, cache: usize) -> (usize, Vec<(usize, String)>) {
    let count = direct_child_by_local(tree, cache, b"ptCount")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let RawKind::Element { children, .. } = &tree.node(cache).kind else {
        return (count, Vec::new());
    };
    let mut pts = Vec::new();
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        if local_tag(name) != b"pt" {
            continue;
        }
        let Some(idx) = element_attr_utf8(tree, child, b"idx").and_then(|s| s.parse::<usize>().ok())
        else {
            continue;
        };
        let Some(v) = direct_child_by_local(tree, child, b"v")
            .and_then(|n| xenon_xml::text::element_text(tree, n).ok())
        else {
            continue;
        };
        pts.push((idx, v));
    }
    (count, pts)
}

fn str_cache_dense(tree: &RawTree, cache: usize) -> Vec<String> {
    let (count, pts) = cache_points(tree, cache);
    let mut out = vec![String::new(); count];
    for (idx, v) in pts {
        if idx < out.len() {
            out[idx] = v;
        }
    }
    out
}

/// [`VALUE_MICROS_SCALE`]-scaled dense values — `None` per point for a
/// blank/missing/unparseable cache entry (see [`VALUE_MICROS_SCALE`]'s
/// own doc comment for the parse-and-round boundary conversion).
#[allow(clippy::cast_possible_truncation)]
fn num_cache_dense(tree: &RawTree, cache: usize) -> Vec<Option<i64>> {
    let (count, pts) = cache_points(tree, cache);
    let mut out = vec![None; count];
    for (idx, v) in pts {
        if idx < out.len() {
            out[idx] = v
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(|f| (f * VALUE_MICROS_SCALE as f64).round() as i64);
        }
    }
    out
}

/// A `solidFill`'s own direct `a:schemeClr@val` or `a:srgbClr@val` — the
/// module doc comment's disclosed "scheme or direct RGB only" scope
/// (gradient/picture/pattern siblings resolve `None`).
fn scheme_or_srgb_color_in(tree: &RawTree, solid_fill: usize) -> Option<FillColorRef> {
    if let Some(n) = direct_child_by_local(tree, solid_fill, b"schemeClr") {
        return element_attr_utf8(tree, n, b"val").map(FillColorRef::Scheme);
    }
    if let Some(n) = direct_child_by_local(tree, solid_fill, b"srgbClr") {
        return element_attr_utf8(tree, n, b"val")
            .and_then(|v| parse_hex_rgb(&v))
            .map(FillColorRef::Srgb);
    }
    None
}

/// An `a:solidFill` node -> its base colour reference plus the ordered
/// transform-op chain its colour element authors — [`scheme_or_srgb_
/// color_in`]'s transform-aware sibling.
///
/// The plain one is right where the chain provably cannot matter (a
/// series fill: every `c:ser/c:spPr/a:solidFill` in this corpus is a
/// bare `a:schemeClr val="accentN"` with no children). It is wrong for
/// text, where the chain is the whole answer: `tx1` + `lumMod 65000` +
/// `lumOff 35000` is `595959`, and dropping the chain paints it pure
/// black.
fn solid_fill_ref_in(tree: &RawTree, solid_fill: usize) -> Option<FillRef> {
    if let Some(n) = direct_child_by_local(tree, solid_fill, b"schemeClr") {
        return element_attr_utf8(tree, n, b"val").map(|val| FillRef {
            base: FillColorRef::Scheme(val),
            transforms: color_transform_ops_from_children(tree, n),
        });
    }
    if let Some(n) = direct_child_by_local(tree, solid_fill, b"srgbClr") {
        return element_attr_utf8(tree, n, b"val")
            .and_then(|v| parse_hex_rgb(&v))
            .map(|rgb| FillRef {
                base: FillColorRef::Srgb(rgb),
                transforms: color_transform_ops_from_children(tree, n),
            });
    }
    None
}

/// ECMA-376's own "absent or zero `a:ln@w` is a hairline" rule, resolved
/// to this project's own hairline size -- `9_525` EMU, 0.75pt, one device
/// pixel at the reference 96dpi. Only reached by a chart that authors an
/// `a:ln` with a real `a:solidFill` but no width; both files in this
/// corpus that author a chart-space outline give it `w="28575"`.
const DEFAULT_CHART_LINE_W_EMU: i64 = 9_525;

/// `node`'s own `c:spPr/a:ln` -> [`ChartLine`]. `None` when there is no
/// `c:spPr`, no `a:ln`, or the line's fill is anything but
/// `a:solidFill` (`a:noFill` above all -- the common case).
fn sp_pr_line(tree: &RawTree, node: usize) -> Option<ChartLine> {
    let ln = direct_child_by_local(tree, node, b"spPr")
        .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))?;
    let color = direct_child_by_local(tree, ln, b"solidFill")
        .and_then(|sf| solid_fill_ref_in(tree, sf))?;
    let width_emu = element_attr_utf8(tree, ln, b"w")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|w| *w > 0)
        .unwrap_or(DEFAULT_CHART_LINE_W_EMU);
    Some(ChartLine { color, width_emu })
}

/// `axis`' own `c:spPr/a:ln` -> [`AxisLine`]: absent is PowerPoint's default line, `a:noFill` no line, a solid fill a styled one.
fn axis_line_of(tree: &RawTree, axis: Option<usize>) -> AxisLine {
    let Some(axis) = axis else {
        return AxisLine::Default;
    };
    if deleted(tree, axis) {
        return AxisLine::None;
    }
    let Some(ln) = direct_child_by_local(tree, axis, b"spPr")
        .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))
    else {
        return AxisLine::Default;
    };
    if direct_child_by_local(tree, ln, b"noFill").is_some() {
        return AxisLine::None;
    }
    sp_pr_line(tree, axis).map_or(AxisLine::Default, AxisLine::Styled)
}

/// `c:delete val="1"` on an axis: it draws nothing at all (no line, no tick marks, no labels).
fn deleted(tree: &RawTree, axis: usize) -> bool {
    direct_child_by_local(tree, axis, b"delete")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .is_some_and(|v| matches!(v.trim(), "1" | "true"))
}

/// `axis`' own `c:majorTickMark@val` -> [`TickMark`] (`cross` when absent, ECMA's default).
fn tick_mark_of(tree: &RawTree, axis: Option<usize>) -> TickMark {
    if axis.is_some_and(|ax| deleted(tree, ax)) {
        return TickMark::None;
    }
    match axis
        .and_then(|ax| direct_child_by_local(tree, ax, b"majorTickMark"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .as_deref()
        .map(str::trim)
    {
        Some("none") => TickMark::None,
        Some("in") => TickMark::In,
        Some("out") => TickMark::Out,
        _ => TickMark::Cross,
    }
}

/// One `a:defRPr`/`a:rPr` element -> [`ChartTextStyle`]. The two carry
/// the same three attributes this slice reads, so they share one reader:
/// `c:txPr` reaches it through [`tx_pr_style`], a `c:rich` title's own
/// runs through [`title_of`].
fn run_props_style(tree: &RawTree, rpr: usize) -> ChartTextStyle {
    ChartTextStyle {
        sz_centipt: element_attr_utf8(tree, rpr, b"sz")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .filter(|v| (100..=40_000).contains(v)),
        bold: element_attr_utf8(tree, rpr, b"b")
            .map(|v| matches!(v.trim(), "1" | "true")),
        color: direct_child_by_local(tree, rpr, b"solidFill")
            .and_then(|sf| solid_fill_ref_in(tree, sf)),
        latin: direct_child_by_local(tree, rpr, b"latin")
            .and_then(|l| element_attr_utf8(tree, l, b"typeface"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    }
}

/// `owner`'s own `c:txPr/a:p/a:pPr/a:defRPr` -> [`ChartTextStyle`]; an
/// all-`None` style when `owner` has no `c:txPr`, or one that carries no
/// `a:defRPr` (a bare `<c:txPr><a:bodyPr/><a:lstStyle/></c:txPr>`).
fn tx_pr_style(tree: &RawTree, owner: usize) -> ChartTextStyle {
    direct_child_by_local(tree, owner, b"txPr")
        .and_then(|tx| direct_child_by_local(tree, tx, b"p"))
        .and_then(|p| direct_child_by_local(tree, p, b"pPr"))
        .and_then(|ppr| direct_child_by_local(tree, ppr, b"defRPr"))
        .map(|def| run_props_style(tree, def))
        .unwrap_or_default()
}

/// The first `c:majorGridlines/c:spPr/a:ln/a:solidFill` any `c:valAx` or
/// `c:catAx` on this plot area authors. `None` when the gridlines are
/// bare, which is not the same as "no gridlines" — [`has_major_
/// gridlines`] answers that separately.
fn major_gridline_color(tree: &RawTree, plot_area: usize) -> Option<FillRef> {
    for tag in [b"valAx".as_slice(), b"catAx".as_slice()] {
        for axis in direct_children_by_local(tree, plot_area, tag) {
            let found = direct_child_by_local(tree, axis, b"majorGridlines")
                .and_then(|g| direct_child_by_local(tree, g, b"spPr"))
                .and_then(|sp| direct_child_by_local(tree, sp, b"ln"))
                .and_then(|ln| direct_child_by_local(tree, ln, b"solidFill"))
                .and_then(|sf| solid_fill_ref_in(tree, sf));
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// Does any direct `plot_area` child named `axis_tag` (`b"valAx"` or
/// `b"catAx"`) author a direct `c:majorGridlines` child.
/// `c:plotArea/c:layout/c:manualLayout` with `layoutTarget="inner"` — the
/// plot's own INNER rectangle, authored as fractions of the chart frame,
/// returned as `[x, y, w, h]` in millionths.
///
/// **Why an authored layout has to win over the computed one.**
/// [`crate::render::chart_plot_rect`] derives its plot box from fixed
/// proportional margins plus text-extent reserves — its own doc comment
/// calls that "a disclosed approximation, not a measured layout". When the
/// deck states the box outright there is nothing to approximate, and the
/// approximation can be badly wrong: `Test_Examples/pptx/
/// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11
/// authors `h=0.712` because it reserves the bottom quarter of the frame
/// for 28 category labels rotated on their side, which this engine does
/// not model and therefore does not reserve for — so the computed plot
/// ran most of the way down the frame and every bar was drawn against the
/// wrong baseline.
///
/// **`layoutTarget="inner"` only.** ECMA's default target is `outer`,
/// which places the plot area INCLUDING its axis labels and tick marks —
/// a different rectangle this engine has no way to convert into the inner
/// one it actually paints against (that conversion is exactly the
/// text-extent measurement it cannot do). An `outer` layout, or one
/// missing any of the four values, therefore returns `None` and leaves the
/// chart on the computed box, unchanged.
///
/// Values are clamped to `0.0..=1.0` and a non-positive width or height is
/// rejected: a corrupt fraction must not produce an inverted or
/// zero-area plot rect downstream (REL-REQ-5).
fn plot_area_inner_layout(tree: &RawTree, plot_area: usize) -> Option<[i64; 4]> {
    let layout = direct_child_by_local(tree, plot_area, b"layout")?;
    let manual = direct_child_by_local(tree, layout, b"manualLayout")?;
    let target = direct_child_by_local(tree, manual, b"layoutTarget")
        .and_then(|n| element_attr_utf8(tree, n, b"val"));
    if target.as_deref() != Some("inner") {
        return None;
    }
    manual_layout_box(tree, manual)
}

/// [`RawChart::auto_layout`]'s reader: whether anything in the chart moves its title, legend or plot off PowerPoint's automatic placement
/// or adds a band to it. A chart this says `false` for stays on the renderer's own heuristics.
fn auto_layout_of(tree: &RawTree, chart: usize, plot_area: usize) -> bool {
    let on = |node: usize, tag: &[u8]| -> bool {
        direct_child_by_local(tree, node, tag)
            .and_then(|n| element_attr_utf8(tree, n, b"val"))
            .is_some_and(|v| matches!(v.trim(), "1" | "true"))
    };
    let manual = |node: usize| -> bool {
        direct_child_by_local(tree, node, b"layout")
            .and_then(|l| direct_child_by_local(tree, l, b"manualLayout"))
            .is_some()
    };
    let plain_axis = |tag: &[u8]| -> bool {
        let axes = direct_children_by_local(tree, plot_area, tag);
        let [ax] = axes.as_slice() else {
            return false;
        };
        let ax = *ax;
        let attr = |child: &[u8]| -> Option<String> {
            direct_child_by_local(tree, ax, child).and_then(|n| element_attr_utf8(tree, n, b"val"))
        };
        let orientation = direct_child_by_local(tree, ax, b"scaling")
            .and_then(|s| direct_child_by_local(tree, s, b"orientation"))
            .and_then(|n| element_attr_utf8(tree, n, b"val"));
        !on(ax, b"delete")
            && direct_child_by_local(tree, ax, b"title").is_none()
            && direct_child_by_local(tree, ax, b"dispUnits").is_none()
            && direct_child_by_local(tree, ax, b"crossesAt").is_none()
            && attr(b"tickLblPos").is_none_or(|v| matches!(v.trim(), "nextTo" | "low"))
            && attr(b"crosses").is_none_or(|v| v.trim() == "autoZero")
            && orientation.is_none_or(|v| v.trim() == "minMax")
    };
    plain_axis(b"catAx")
        && plain_axis(b"valAx")
        && direct_child_by_local(tree, plot_area, b"dTable").is_none()
        && !manual(plot_area)
        && [b"title".as_slice(), b"legend".as_slice()]
            .iter()
            .all(|tag| {
                direct_child_by_local(tree, chart, tag)
                    .is_none_or(|n| !manual(n) && !on(n, b"overlay"))
            })
}

/// A `c:manualLayout`'s own four `c:x`/`c:y`/`c:w`/`c:h` fractions, as
/// `[x, y, w, h]` in millionths — shared by
/// [`plot_area_inner_layout`] (after it has checked
/// `c:layoutTarget`, which a legend's layout does not have) and by the
/// legend's own box ([`RawChart::legend_manual`]).
///
/// Values are clamped to `0.0..=1.0` and a non-positive width or height
/// is rejected: a corrupt fraction must not produce an inverted or
/// zero-area rect downstream (REL-REQ-5). `c:xMode`/`c:yMode` are not
/// read — both real manual layouts in this corpus author `edge`, which
/// is the interpretation used here; ECMA's other mode (`factor`, offsets
/// from the auto position) would need the auto layout this engine is
/// replacing, so a `factor` layout is simply taken as `edge` rather than
/// dropped.
fn manual_layout_box(tree: &RawTree, manual: usize) -> Option<[i64; 4]> {
    let frac = |tag: &[u8]| -> Option<i64> {
        let node = direct_child_by_local(tree, manual, tag)?;
        let raw = element_attr_utf8(tree, node, b"val")?;
        let v = raw.trim().parse::<f64>().ok().filter(|f| f.is_finite())?;
        Some((v.clamp(0.0, 1.0) * 1_000_000.0).round() as i64)
    };
    let (x, y, w, h) = (frac(b"x")?, frac(b"y")?, frac(b"w")?, frac(b"h")?);
    if w <= 0 || h <= 0 {
        return None;
    }
    Some([x, y, w, h])
}

/// The value axis's own AUTHORED range, `c:valAx/c:scaling/c:max` and
/// `c:min`, in [`VALUE_MICROS_SCALE`] units — `(min, max)`, each `None`
/// when that bound is left to auto-scaling.
///
/// **Why this stopped being a deferral.** This module's own doc comment
/// used to list `c:scaling/c:max`/`c:min` among the things it deliberately
/// does not read, on the grounds that the auto-computed range reproduces
/// every driving fixture. `Test_Examples/pptx/
/// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 11 is the
/// counter-example: its value axis authors `<c:max val="70"/>` over data
/// whose own maximum is 59, so auto-scaling picks 60 and every bar on the
/// slide paints 70/60 = 17% too tall, with all seven gridlines and their
/// labels landing at the wrong height too.
///
/// An authored bound is not a hint — PowerPoint uses it verbatim — so it
/// wins outright over [`crate::render::chart_value_axis`]'s computation
/// rather than being blended with it. A bound this cannot parse (absent,
/// empty, non-numeric, non-finite) leaves that side on auto-scaling, which
/// is exactly the pre-existing behaviour.
///
/// Read off the FIRST `c:valAx` under the plot area, matching
/// [`has_major_gridlines`]'s own single-value-axis assumption — a chart
/// with two value axes is a secondary-axis chart, which this module does
/// not model at all.
fn value_axis_bounds(
    tree: &RawTree,
    plot_area: usize,
) -> (Option<i64>, Option<i64>, Option<i64>) {
    let Some(axis) = direct_children_by_local(tree, plot_area, b"valAx")
        .into_iter()
        .next()
    else {
        return (None, None, None);
    };
    let micros = |node: usize| -> Option<i64> {
        let raw = element_attr_utf8(tree, node, b"val")?;
        raw.trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|f| (f * VALUE_MICROS_SCALE as f64).round() as i64)
    };
    // `c:majorUnit` is a direct child of `c:valAx`; the two bounds are
    // one level further in, under `c:scaling`.
    let major_unit = direct_child_by_local(tree, axis, b"majorUnit")
        .and_then(micros)
        .filter(|v| *v > 0);
    let Some(scaling) = direct_child_by_local(tree, axis, b"scaling") else {
        return (None, None, major_unit);
    };
    let bound = |tag: &[u8]| -> Option<i64> {
        direct_child_by_local(tree, scaling, tag).and_then(micros)
    };
    (bound(b"min"), bound(b"max"), major_unit)
}

fn has_major_gridlines(tree: &RawTree, plot_area: usize, axis_tag: &[u8]) -> bool {
    direct_children_by_local(tree, plot_area, axis_tag)
        .into_iter()
        .any(|axis| direct_child_by_local(tree, axis, b"majorGridlines").is_some())
}

/// `c:chart/c:legend/c:legendPos@val` -> [`LegendPos`]; `None` when
/// `c:legend` itself is absent.
fn legend_of(tree: &RawTree, chart: usize) -> Option<LegendPos> {
    let legend = direct_child_by_local(tree, chart, b"legend")?;
    let pos = direct_child_by_local(tree, legend, b"legendPos")
        .and_then(|n| element_attr_utf8(tree, n, b"val"));
    Some(match pos.as_deref() {
        Some("l") => LegendPos::Left,
        Some("t") => LegendPos::Top,
        Some("b") => LegendPos::Bottom,
        Some("tr") => LegendPos::TopRight,
        _ => LegendPos::Right,
    })
}

fn is_radar_filled(tree: &RawTree, radar_chart: usize) -> bool {
    direct_child_by_local(tree, radar_chart, b"radarStyle")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .as_deref()
        == Some("filled")
}

// ---------------------------------------------------------------------
// RawTree local-name helpers — this module's own copies, same tiny
// single-purpose shape as `crate::diagram`'s/`crate::table`'s own (kept
// separate rather than shared, per those modules' own doc comments).
// ---------------------------------------------------------------------

/// `node`'s direct element children whose local name is `local`, document
/// order — [`direct_child_by_local`]'s own multi-match sibling (a chart
/// part legitimately repeats `c:ser`/`c:valAx` at the direct-child level,
/// unlike every other single-instance element `direct_child_by_local`
/// alone already covers elsewhere in this crate).
fn direct_children_by_local(tree: &RawTree, node: usize, local: &[u8]) -> Vec<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return Vec::new();
    };
    children
        .iter()
        .copied()
        .filter(|&c| matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_tag(name) == local))
        .collect()
}

/// `node`'s first *direct* element child whose local name is `local` —
/// same helper (and same "deliberately not recursive" posture) as
/// `crate::diagram::direct_child_by_local`.
fn direct_child_by_local(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_tag(name) == local)
    })
}

fn local_tag(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

/// `node`'s own attribute `attr` (exact byte match, prefix included as
/// written), UTF-8-decoded — same helper as `crate::diagram::
/// element_attr_utf8`. Chart attribute values (rel ids, axis positions,
/// legend positions, indices) never carry entity references, so a plain
/// `from_utf8` read suffices.
fn element_attr_utf8(tree: &RawTree, node: usize, attr: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let a = attrs.iter().find(|a| a.name.as_slice() == attr)?;
    std::str::from_utf8(&a.value_raw).ok().map(str::to_string)
}

/// The local element name of one `<tag …>`-starting byte span — same
/// helper as `crate::table`'s/`crate::diagram`'s own copies.
fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    let name = &rest[..end];
    Some(match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    })
}

/// Byte offset just past `<` for a tag whose local name is `tag` — same
/// helper as `crate::diagram::find_tag_start`.
fn find_tag_start(text: &str, tag: &str) -> Option<usize> {
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find('<') {
        let start = search_from + rel + 1;
        let after = &text[start..];
        let Some(name_end) = after.find([' ', '\t', '\n', '\r', '/', '>']) else {
            return None;
        };
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(start);
        }
        search_from = start;
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::emit::Anchor;
    use xenon_xml::guard::XmlLimits;

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    // --------------------------------------------------- chart rel id scan

    /// REQ: CHT-REQ-3 (rel id scan on a real frame)
    #[test]
    fn chart_rel_id_reads_the_real_fixtures_r_id() {
        // Byte-for-byte `poi_bar-chart.pptx` slide1's own `a:graphic`
        // subtree.
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId2" /></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        assert_eq!(
            chart_rel_id_in_graphic_frame_bag(&bag),
            Some("rId2".to_string())
        );
    }

    /// REQ: CHT-REQ-3 (no r:id means no paint, never an error)
    #[test]
    fn chart_rel_id_none_without_a_graphic_entry_or_chart_element() {
        assert_eq!(chart_rel_id_in_graphic_frame_bag(&UnknownBag::new()), None);
        let no_chart = bag_with(
            br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl/></a:graphicData></a:graphic>"#,
        );
        assert_eq!(chart_rel_id_in_graphic_frame_bag(&no_chart), None);
    }

    // --------------------------------------------------------- chart parse

    /// Byte-for-byte `poi_bar-chart.pptx`'s own `ppt/charts/chart1.xml`
    /// `c:chart` subtree (trimmed of the unrelated `mc:AlternateContent`/
    /// `c:txPr`/`c:externalData` siblings that precede/follow it —
    /// [`parse_chart_space`] only ever reaches into `c:chart` itself).
    fn bar_chart_xml() -> Vec<u8> {
        br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:layout/><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:layout/><c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Sales</c:v></c:pt></c:strCache></c:strRef></c:tx><c:invertIfNegative val="0"/><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$5</c:f><c:strCache><c:ptCount val="4"/><c:pt idx="0"><c:v>1st Qtr</c:v></c:pt><c:pt idx="1"><c:v>2nd Qtr</c:v></c:pt><c:pt idx="2"><c:v>3rd Qtr</c:v></c:pt><c:pt idx="3"><c:v>4th Qtr</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B$5</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="4"/><c:pt idx="0"><c:v>8.200000000000001</c:v></c:pt><c:pt idx="1"><c:v>3.2</c:v></c:pt><c:pt idx="2"><c:v>1.4</c:v></c:pt><c:pt idx="3"><c:v>1.2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:dLbls><c:showLegendKey val="0"/></c:dLbls><c:gapWidth val="100"/><c:axId val="-1884094432"/><c:axId val="-1884097184"/></c:barChart><c:valAx><c:axId val="-1884097184"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorGridlines/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="-1884094432"/><c:crossBetween val="between"/></c:valAx><c:catAx><c:axId val="-1884094432"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="-1884097184"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx></c:plotArea><c:legend><c:legendPos val="r"/><c:layout/><c:overlay val="0"/></c:legend><c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/><c:showDLblsOverMax val="0"/></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1800"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#.to_vec()
    }

    /// REQ: CHT-REQ-1, CHT-REQ-4 (real fixture lift)
    #[test]
    fn parse_chart_space_reads_the_real_bar_chart_fixture() {
        let tree = RawTree::parse(&bar_chart_xml(), &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("real fixture must parse");
        assert_eq!(chart.kind, ChartKind::BarCol { horizontal: true });
        assert_eq!(
            chart.categories,
            vec!["1st Qtr", "2nd Qtr", "3rd Qtr", "4th Qtr"]
        );
        assert_eq!(chart.series.len(), 1);
        assert_eq!(chart.series[0].name.as_deref(), Some("Sales"));
        assert_eq!(
            chart.series[0].values,
            vec![8_200_000, 3_200_000, 1_400_000, 1_200_000]
        );
        assert_eq!(chart.series[0].color, None, "no direct spPr fill authored");
        assert_eq!(chart.bar_gap_width_pct, 100, "this file's own c:gapWidth");
        assert_eq!(
            chart.bar_overlap_pct, 0,
            "no c:overlap authored -> ECMA's own default"
        );
        assert!(chart.value_axis_gridlines);
        assert!(!chart.category_axis_gridlines);
        assert_eq!(chart.legend, Some(LegendPos::Right));
        assert!(!chart.radar_filled);
        assert_eq!(
            chart.explicit_title, None,
            "the real fixture's own c:title has no c:tx at all"
        );
        assert!(
            !chart.auto_title_deleted,
            "the real fixture's own c:autoTitleDeleted val=\"0\""
        );
    }

    /// `c:gapWidth`/`c:overlap`: the values modern PowerPoint itself
    /// writes (`219`/`-27`, as in `poi_chart-slide-bg.pptx`,
    /// `poi_chart-picture-bg.pptx`, `poi_chart-texture-bg.pptx`,
    /// `lo_oox_chart-theme-override.pptx` and both `oxpt_CU01*` files),
    /// ECMA's own defaults when absent, and the documented clamps.
    /// A negative `c:overlap` must survive as negative — it is what
    /// *separates* a cluster's bars, and clamping it to zero would
    /// silently collapse the gaps PowerPoint draws.
    /// REQ: CHT-REQ-7 (bar geometry inputs)
    #[test]
    fn parse_chart_space_reads_gap_width_and_overlap() {
        let make = |bar_children: &str| {
            format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>{bar_children}</c:barChart></c:plotArea></c:chart></c:chartSpace>"#
            )
            .into_bytes()
        };
        let read = |bar_children: &str| {
            let xml = make(bar_children);
            let tree = RawTree::parse(&xml, &XmlLimits::default()).expect("parses");
            let chart = parse_chart_space(&tree).expect("parses");
            (chart.bar_gap_width_pct, chart.bar_overlap_pct)
        };
        assert_eq!(
            read(r#"<c:gapWidth val="219"/><c:overlap val="-27"/>"#),
            (219, -27),
            "what real PowerPoint writes"
        );
        assert_eq!(read(""), (150, 0), "ECMA's own documented defaults");
        assert_eq!(
            read(r#"<c:gapWidth val="9000"/><c:overlap val="-4000"/>"#),
            (500, -100),
            "clamped to ST_GapAmount / ST_Overlap"
        );
        assert_eq!(
            read(r#"<c:gapWidth val="not a number"/>"#),
            (150, 0),
            "an unparseable value falls back, never panics"
        );
    }

    /// `c:txPr` character style and `c:majorGridlines` colour, off a
    /// byte-faithful excerpt of `poi_chart-slide-bg.pptx`'s own
    /// `ppt/charts/chart1.xml` (its `c:catAx`, `c:valAx`, `c:legend` and
    /// `c:title` `c:txPr` elements, and the `c:majorGridlines/c:spPr`
    /// between them). Every value asserted here is what that file
    /// authors, and each one shows up in PowerPoint's own export of it:
    /// `sz="1197"` labels whose glyph pixels are exactly `595959`, an
    /// `sz="1862"` non-bold title, and gridlines exactly `D9D9D9`.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn parse_chart_space_reads_tx_pr_style_and_gridline_colour() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:overlay val="0"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1862" b="0" i="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill></a:defRPr></a:pPr></a:p></c:txPr></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:gapWidth val="219"/><c:overlap val="-27"/></c:barChart><c:catAx><c:axId val="1"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1197" b="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill></a:defRPr></a:pPr></a:p></c:txPr></c:catAx><c:valAx><c:axId val="2"/><c:majorGridlines><c:spPr><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill><a:round/></a:ln></c:spPr></c:majorGridlines></c:valAx></c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");

        assert_eq!(chart.label_style.sz_centipt, Some(1197));
        assert_eq!(chart.label_style.bold, Some(false));
        let label_fill = chart.label_style.color.expect("c:catAx authors a fill");
        assert_eq!(label_fill.base, FillColorRef::Scheme("tx1".to_string()));
        assert_eq!(
            label_fill.transforms,
            vec![
                xenon_layout::color::ColorTransformOp::LumMod(65_000),
                xenon_layout::color::ColorTransformOp::LumOff(35_000),
            ],
            "the transform chain IS the colour -- tx1 alone is black, and              PowerPoint draws these labels 595959"
        );

        assert_eq!(chart.title_style.sz_centipt, Some(1862));
        assert_eq!(
            chart.title_style.bold,
            Some(false),
            "b=\"0\" -- this title is NOT bold, unlike the auto-title default"
        );

        let grid = chart.gridline_color.expect("c:majorGridlines authors spPr");
        assert_eq!(grid.base, FillColorRef::Scheme("tx1".to_string()));
        assert_eq!(
            grid.transforms,
            vec![
                xenon_layout::color::ColorTransformOp::LumMod(15_000),
                xenon_layout::color::ColorTransformOp::LumOff(85_000),
            ]
        );
    }

    /// `c:chartSpace/c:spPr/a:ln` -- byte-faithful from
    /// `poi_chart-texture-bg.pptx`, whose 3px `2F5597` frame PowerPoint
    /// draws and this renderer used to omit entirely. The
    /// `<a:ln><a:noFill/></a:ln>` every other chart authors must stay
    /// `None`, not a transparent line.
    /// REQ: CHT-REQ-8 (chart element outlines)
    #[test]
    fn parse_chart_space_reads_the_chart_space_outline() {
        let body = r#"<c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart>"#;
        let read = |sp_pr: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{body}{sp_pr}</c:chartSpace>"#
            )
            .into_bytes();
            let tree = RawTree::parse(&xml, &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses").chart_space_border
        };
        let border = read(
            r#"<c:spPr><a:ln w="28575"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst/></c:spPr>"#,
        )
        .expect("a solid a:ln is a real outline");
        assert_eq!(border.width_emu, 28_575, "2.25pt, 3px at 96dpi");
        assert_eq!(border.color.base, FillColorRef::Scheme("accent1".to_string()));
        assert_eq!(
            border.color.transforms,
            vec![xenon_layout::color::ColorTransformOp::LumMod(75_000)]
        );

        assert_eq!(
            read(r#"<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>"#),
            None,
            "an explicitly unfilled line paints nothing"
        );
        assert_eq!(read(""), None, "no c:spPr at all");
        assert_eq!(
            read(r#"<c:spPr><a:ln><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr>"#)
                .expect("solid")
                .width_emu,
            9_525,
            "absent a:ln@w is ECMA's own hairline"
        );
    }

    /// A file with no `c:txPr` anywhere leaves every field `None`, so
    /// the render side reaches its own documented fallbacks rather than
    /// a fabricated default that would read as authored.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn parse_chart_space_leaves_text_style_unset_when_nothing_authors_it() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:valAx><c:axId val="1"/><c:majorGridlines/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.label_style, ChartTextStyle::default());
        assert_eq!(chart.title_style, ChartTextStyle::default());
        assert!(chart.value_axis_gridlines, "the gridlines ARE there");
        assert_eq!(
            chart.gridline_color, None,
            "bare c:majorGridlines authors no colour -- absent, not black"
        );
    }

    /// `a:defRPr/a:latin@typeface` is read alongside the size on every
    /// `c:txPr` this module already walks, and inherits down the same
    /// `c:catAx` -> `c:valAx` -> `c:legend` -> `c:chartSpace` chain.
    ///
    /// **This is the half the renderer was missing.** A chart part names
    /// the face its labels paint in exactly where it names their size,
    /// and reading only the size left every chart label in the engine's
    /// own default substitute face regardless.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn parse_chart_space_reads_the_authored_latin_typeface() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1862"><a:latin typeface="Cambria"/></a:defRPr></a:pPr></a:p></c:txPr></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1000"><a:latin typeface="Verdana"/></a:defRPr></a:pPr></a:p></c:txPr></c:catAx><c:valAx><c:axId val="2"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.label_style.latin.as_deref(), Some("Verdana"));
        assert_eq!(chart.title_style.latin.as_deref(), Some("Cambria"));
    }

    /// An element that authors no `a:latin` of its own takes the next
    /// one up the chain, and a chart that authors none anywhere leaves
    /// the field `None` so the render side reaches the theme.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn authored_latin_typeface_inherits_and_stays_unset_when_absent() {
        let with_space = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/></c:catAx></c:plotArea></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1800"><a:latin typeface="Arial"/></a:defRPr></a:pPr></a:p></c:txPr></c:chartSpace>"#;
        let tree = RawTree::parse(with_space, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart.label_style.latin.as_deref(),
            Some("Arial"),
            "an unstyled axis inherits the document-level face"
        );
        assert_eq!(chart.title_style.latin.as_deref(), Some("Arial"));

        let bare = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/></c:catAx></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(bare, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart.label_style.latin, None,
            "nothing authored is absent, never a fabricated face name"
        );
        assert_eq!(
            chart.theme_override_minor_latin, None,
            "a tree alone carries no theme override -- only `load_chart` can"
        );
    }

    /// An empty `typeface=""` -- what PowerPoint writes for a genuinely
    /// unset slot -- degrades to "nothing authored", never to a literal
    /// empty-string lookup. Same rule
    /// [`crate::theme::read_font_scheme`] already applies to the theme's
    /// own slots.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn an_empty_latin_typeface_is_not_an_authored_face() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1000"><a:latin typeface=""/></a:defRPr></a:pPr></a:p></c:txPr></c:catAx></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.label_style.sz_centipt, Some(1000));
        assert_eq!(chart.label_style.latin, None);
    }

    /// The chart-space-level `c:txPr` is the fallback for elements that
    /// author none of their own -- what `poi_line-chart.pptx`,
    /// `poi_bar-chart.pptx` and `poi_scatter-chart.pptx` all rely on
    /// (`sz="1800"` on `c:chartSpace`, nothing on any axis).
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn chart_space_tx_pr_is_the_fallback_for_every_label() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/></c:catAx></c:plotArea></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1800"/></a:pPr></a:p></c:txPr></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.label_style.sz_centipt, Some(1800));
        assert_eq!(
            chart.title_style.sz_centipt, None,
            "an unstyled title takes none of the chart space's size: PowerPoint sets it at 120% of it (21.6 pt over 18)"
        );
    }

    /// **Each axis keeps its OWN text style over the chart space's, and an axis that authors none takes the chart space's -- never the
    /// legend's.** `poi_aascu` slide 8's categories are 20 pt bold and its values 16 pt bold, slide 9's 10 pt and 20 pt; slide 16's axes
    /// author no size next to a 16 pt legend and PowerPoint draws them at the chart space's. One merged `label_style` took the first
    /// size it found for everything.
    /// REQ: CHT-REQ-9 (chart text style)
    #[test]
    fn each_axis_keeps_its_own_text_style_and_the_legends_never_leaks_into_an_unstyled_one() {
        let chart_of = |axes: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>x</c:f><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart>{axes}</c:plotArea><c:legend><c:legendPos val="r"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1600" b="1"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:legend></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1000"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses")
        };
        let styled = chart_of(
            r#"<c:catAx><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="2000" b="1"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:catAx><c:valAx><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1200"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:valAx>"#,
        );
        assert_eq!(styled.cat_style.sz_centipt, Some(2000));
        assert_eq!(styled.cat_style.bold, Some(true));
        assert_eq!(styled.val_style.sz_centipt, Some(1200));
        assert_eq!(
            styled.val_style.bold, None,
            "bold is only what the axis says"
        );
        assert_eq!(styled.legend_style.sz_centipt, Some(1600));
        assert_eq!(styled.legend_style.bold, Some(true));

        let bare = chart_of(r#"<c:catAx/><c:valAx/>"#);
        assert_eq!(
            bare.cat_style.sz_centipt,
            Some(1000),
            "the chart space's, not the legend's 1600"
        );
        assert_eq!(bare.val_style.sz_centipt, Some(1000));
        assert_eq!(bare.cat_style.bold, None);
        assert_eq!(bare.label_style.sz_centipt, Some(1000));
        assert_eq!(bare.legend_style.sz_centipt, Some(1600));
    }

    /// **A `c:title` whose `c:tx/c:rich` holds no text is an EMPTIED title: PowerPoint paints nothing for it, where a `c:title` with no
    /// `c:tx` at all is the auto title** (the lone series' name, or "Chart Title"). `poi_aascu` slide 9's chart authors a rich title that
    /// is one empty paragraph (`a:endParaRPr` only); PowerPoint's export shows no title, and this renderer painted the series name
    /// ("Total Enrollment (Millions)") across the slide's own heading.
    /// REQ: CHT-REQ-9 (chart title)
    #[test]
    fn an_emptied_rich_title_is_no_title_where_a_bare_title_element_is_the_auto_title() {
        let chart_of = |title: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{title}<c:plotArea><c:lineChart><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>x</c:f><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:lineChart></c:plotArea></c:chart></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses")
        };
        let emptied = chart_of(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US" sz="2000"/></a:p></c:rich></c:tx><c:layout/></c:title>"#,
        );
        assert_eq!(
            emptied.explicit_title.as_deref(),
            Some(""),
            "authored, and empty"
        );
        assert!(emptied.title_paras.is_empty());
        let bare = chart_of(r#"<c:title><c:layout/></c:title>"#);
        assert_eq!(bare.explicit_title, None, "no c:tx: the auto title applies");
        let worded = chart_of(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx></c:title>"#,
        );
        assert_eq!(worded.explicit_title.as_deref(), Some("Sales"));
    }

    /// **Axis lines, tick marks, the plot border, gridline width and a series' outline** are read as authored: `poi_aascu` slide 7 draws 0.25 pt black
    /// axes and gridlines, a 1 pt black plot border and 1 pt black bar outlines; `poi_line-chart` authors `majorTickMark out` and nothing else (a
    /// default axis line); the modern files turn the value axis line off with `a:noFill` and the tick marks with `none`.
    /// REQ: CHT-REQ-9 (axis decoration)
    #[test]
    fn axis_lines_tick_marks_the_plot_border_and_series_outlines_are_read() {
        let chart_of = |ser_sp: &str, cat: &str, val: &str, plot_sp: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/>{ser_sp}<c:val><c:numRef><c:f>x</c:f><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/>{cat}</c:catAx><c:valAx><c:axId val="2"/>{val}</c:valAx>{plot_sp}</c:plotArea></c:chart></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses")
        };
        let plain = chart_of("", "", "", "");
        assert_eq!(
            (plain.cat_axis_line.clone(), plain.val_axis_line.clone()),
            (AxisLine::Default, AxisLine::Default)
        );
        assert_eq!(
            (plain.cat_tick_mark, plain.val_tick_mark),
            (TickMark::Cross, TickMark::Cross),
            "absent: ECMA's cross"
        );
        assert_eq!(
            (
                plain.plot_area_border.clone(),
                plain.gridline_width_emu,
                plain.series[0].outline.clone()
            ),
            (None, None, None)
        );
        let line = |w: i64| {
            format!(r#"<a:ln w="{w}"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#)
        };
        let drawn = chart_of(
            &format!("<c:spPr>{}</c:spPr>", line(12_681)),
            &format!(
                r#"<c:majorTickMark val="out"/><c:spPr>{}</c:spPr>"#,
                line(3_170)
            ),
            r#"<c:majorGridlines><c:spPr><a:ln w="3170"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:majorTickMark val="in"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>"#,
            &format!("<c:spPr>{}</c:spPr>", line(12_681)),
        );
        assert!(matches!(&drawn.cat_axis_line, AxisLine::Styled(l) if l.width_emu == 3_170));
        assert_eq!(
            drawn.val_axis_line,
            AxisLine::None,
            "a:noFill: no axis line"
        );
        assert_eq!(
            (drawn.cat_tick_mark, drawn.val_tick_mark),
            (TickMark::Out, TickMark::In)
        );
        assert_eq!(drawn.gridline_width_emu, Some(3_170));
        assert_eq!(
            drawn.plot_area_border.as_ref().map(|l| l.width_emu),
            Some(12_681)
        );
        assert_eq!(
            drawn.series[0].outline.as_ref().map(|l| l.width_emu),
            Some(12_681)
        );
    }

    /// **`auto_layout`**: whether [`crate::chart_layout`]'s rules describe the chart. They do for one category and one value axis, labelled next to
    /// the axis, with nothing manual or overlaid; every one of the exceptions below changes PowerPoint's layout and sends the chart back to the
    /// renderer's heuristics.
    /// REQ: CHT-REQ-9 (automatic layout)
    #[test]
    fn auto_layout_is_set_only_for_plain_axes_and_no_manual_placement() {
        let chart_of = |cat: &str, val: &str, plot_extra: &str, title: &str, legend: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{title}<c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>x</c:f><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:catAx><c:axId val="1"/>{cat}</c:catAx><c:valAx><c:axId val="2"/>{val}</c:valAx>{plot_extra}</c:plotArea>{legend}</c:chart></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses").auto_layout
        };
        assert!(chart_of("", "", "", "", ""), "the plain chart");
        assert!(
            chart_of(
                r#"<c:delete val="0"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:tickLblPos val="nextTo"/><c:crosses val="autoZero"/>"#,
                r#"<c:delete val="0"/><c:crossBetween val="between"/>"#,
                "",
                r#"<c:title><c:layout/><c:overlay val="0"/></c:title>"#,
                r#"<c:legend><c:legendPos val="b"/><c:layout/><c:overlay val="0"/></c:legend>"#
            ),
            "the usual explicit defaults"
        );
        assert!(
            !chart_of(r#"<c:delete val="1"/>"#, "", "", "", ""),
            "a deleted category axis"
        );
        assert!(
            !chart_of("", r#"<c:delete val="1"/>"#, "", "", ""),
            "a deleted value axis"
        );
        assert!(
            !chart_of("<c:title/>", "", "", "", ""),
            "a titled category axis"
        );
        assert!(
            !chart_of("", "<c:title/>", "", "", ""),
            "a titled value axis"
        );
        assert!(
            chart_of(r#"<c:tickLblPos val="low"/>"#, "", "", "", ""),
            "labels at the low edge are still at the plot's edge"
        );
        assert!(
            !chart_of(r#"<c:tickLblPos val="high"/>"#, "", "", "", ""),
            "labels moved to the far side"
        );
        assert!(
            !chart_of(r#"<c:tickLblPos val="none"/>"#, "", "", "", ""),
            "no labels"
        );
        assert!(
            !chart_of(
                r#"<c:scaling><c:orientation val="maxMin"/></c:scaling>"#,
                "",
                "",
                "",
                ""
            ),
            "categories in reverse order"
        );
        assert!(
            !chart_of("", r#"<c:crosses val="max"/>"#, "", "", ""),
            "the axis crosses at the far end"
        );
        assert!(!chart_of("", "", "<c:dTable/>", "", ""), "a data table");
        assert!(
            !chart_of("", "", "", r#"<c:title><c:overlay val="1"/></c:title>"#, ""),
            "a title over the plot"
        );
        assert!(
            !chart_of(
                "",
                "",
                "",
                "",
                r#"<c:legend><c:legendPos val="r"/><c:overlay val="1"/></c:legend>"#
            ),
            "a legend over the plot"
        );
        assert!(
            !chart_of(
                "",
                "",
                "",
                "",
                r#"<c:legend><c:layout><c:manualLayout><c:x val="0.1"/></c:manualLayout></c:layout></c:legend>"#
            ),
            "a placed legend"
        );
        assert!(
            !chart_of(
                "",
                "",
                "",
                r#"<c:title><c:layout><c:manualLayout><c:y val="0.1"/></c:manualLayout></c:layout></c:title>"#,
                ""
            ),
            "a placed title"
        );
    }

    /// **`c:valAx/c:crossBetween`** says where a line chart's points sit: `between` (what PowerPoint writes for every ordinary line chart)
    /// puts each point at the CENTRE of its category slot, `midCat` on the tick, so the first and last points are on the plot's edges.
    /// `poi_line-chart`'s export starts its line at 1/8 of the plot width, not at the left edge. The default is `between`.
    /// REQ: CHT-REQ-7 (line geometry)
    #[test]
    fn the_value_axis_says_whether_line_points_sit_between_ticks_or_on_them() {
        let chart_of = |cross: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:lineChart><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>x</c:f><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:lineChart><c:valAx>{cross}</c:valAx></c:plotArea></c:chart></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses")
        };
        assert!(!chart_of(r#"<c:crossBetween val="between"/>"#).cross_between_mid_cat);
        assert!(chart_of(r#"<c:crossBetween val="midCat"/>"#).cross_between_mid_cat);
        assert!(!chart_of("").cross_between_mid_cat, "absent: between");
    }

    /// **A line series' own width and the chart's marker switch.** `c:ser/c:spPr/a:ln@w` is the line's width in EMU (absent: PowerPoint's
    /// 2.25 pt default is the painter's); `c:lineChart/c:marker@val="1"` says every series without a `c:marker` of its own gets
    /// PowerPoint's automatic symbol (`poi_aascu` slide 9: diamonds on a series that authors none).
    /// REQ: CHT-REQ-7 (line geometry)
    #[test]
    fn a_line_series_keeps_its_width_and_the_chart_keeps_its_marker_switch() {
        let chart_of = |marker_flag: &str, ln: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:lineChart><c:ser><c:idx val="0"/><c:order val="0"/>{ln}<c:val><c:numRef><c:f>x</c:f><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>{marker_flag}</c:lineChart></c:plotArea></c:chart></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            parse_chart_space(&tree).expect("parses")
        };
        let wide = chart_of(
            r#"<c:marker val="1"/>"#,
            r#"<c:spPr><a:ln w="57150"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr>"#,
        );
        assert_eq!(wide.series[0].line_width_emu, Some(57_150));
        assert!(wide.line_chart_markers);
        let plain = chart_of("", "");
        assert_eq!(
            plain.series[0].line_width_emu, None,
            "absent: the painter's default"
        );
        assert!(!plain.line_chart_markers);
        assert!(!chart_of(r#"<c:marker val="0"/>"#, "").line_chart_markers);
    }

    /// A non-bar chart never consults the two fields, so they stay at a
    /// fixed `0` rather than picking up a default that would read as
    /// meaningful.
    /// REQ: CHT-REQ-7 (bar geometry inputs)
    #[test]
    fn gap_width_and_overlap_are_zero_for_a_non_bar_chart() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:lineChart><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:lineChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!((chart.bar_gap_width_pct, chart.bar_overlap_pct), (0, 0));
    }

    /// A `c:title/c:tx/c:rich` with real run text overrides the caller's
    /// own single-series-name auto-title fallback.
    /// REQ: CHT-REQ-9 (c:title/c:tx/c:rich text)
    #[test]
    fn parse_chart_space_reads_an_explicit_title() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Quarterly </a:t></a:r><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.explicit_title.as_deref(), Some("Quarterly Sales"));
        assert!(!chart.auto_title_deleted);
    }

    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`'s own
    /// `ppt/charts/chart6.xml` (slide 16, the left-hand chart of three):
    /// a 14pt heading paragraph over a 12pt parenthetical, which
    /// PowerPoint's own export paints on separate lines at those two
    /// separate sizes. The flattened `explicit_title` keeps its old
    /// space-joined shape beside them.
    /// REQ: CHT-REQ-9 (c:title/c:tx/c:rich text)
    #[test]
    fn parse_chart_space_keeps_a_two_paragraph_title_as_two_sized_paragraphs() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr><a:r><a:rPr lang="en-US" sz="1400" dirty="0"/><a:t>Average scores around age</a:t></a:r><a:r><a:rPr lang="en-US" sz="1400" baseline="0" dirty="0"/><a:t> 1</a:t></a:r></a:p><a:p><a:pPr><a:defRPr/></a:pPr><a:r><a:rPr lang="en-US" sz="1200" baseline="0" dirty="0"/><a:t>(relative to those with grad-school parents)</a:t></a:r><a:endParaRPr lang="en-US" sz="1200" dirty="0"/></a:p></c:rich></c:tx><c:layout/></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart
                .title_paras
                .iter()
                .map(|p| (p.text.as_str(), p.style.sz_centipt, p.style.bold))
                .collect::<Vec<_>>(),
            vec![
                ("Average scores around age 1", Some(1400), None),
                (
                    "(relative to those with grad-school parents)",
                    Some(1200),
                    None,
                ),
            ],
        );
        assert_eq!(
            chart.explicit_title.as_deref(),
            Some("Average scores around age 1 (relative to those with grad-school parents)"),
        );
        assert_eq!(
            chart.title_manual_y, None,
            "that chart's own title authors a bare <c:layout/>"
        );
    }

    /// Its two neighbours on the same slide author `c:x` and `c:y` and
    /// no `c:w`/`c:h`, which [`manual_layout_box`] rejects — hence the
    /// separate reader.
    /// REQ: CHT-REQ-9 (c:title placement)
    #[test]
    fn a_title_layout_with_only_x_and_y_still_yields_its_y() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>T</a:t></a:r></a:p></c:rich></c:tx><c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.18404413111151827"/><c:y val="4.6613491495381431E-4"/></c:manualLayout></c:layout></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.title_manual_y, Some(466));
    }

    /// A title paragraph whose runs author no `sz` at all leaves the
    /// size unresolved, so the painter's own chart-level title size
    /// still applies.
    /// REQ: CHT-REQ-9 (c:title/c:tx/c:rich text)
    #[test]
    fn a_title_paragraph_with_no_authored_run_size_leaves_it_none() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Quarterly </a:t></a:r><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart.title_paras,
            vec![ChartTitlePara {
                text: "Quarterly Sales".to_string(),
                style: ChartTextStyle::default(),
            }],
        );
    }

    /// `poi_LIBRE_OFFICE-100610-0.pptx` styles all ten of its chart
    /// titles inside the `c:rich` body — `sz="1862" b="0"` in `595959`
    /// grey, on both the paragraph's `a:defRPr` and its run's own
    /// `a:rPr` — and authors no `c:title/c:txPr` whatever, so
    /// [`RawChart::title_style`] stays empty and the paragraph is the
    /// only place that style exists.
    /// REQ: CHT-REQ-9 (c:title/c:tx/c:rich text)
    #[test]
    fn a_rich_titles_own_run_carries_its_size_weight_and_colour() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr rot="0"/><a:lstStyle/><a:p><a:pPr><a:defRPr b="0" sz="1862" spc="-1" strike="noStrike"><a:solidFill><a:srgbClr val="595959"/></a:solidFill></a:defRPr></a:pPr><a:r><a:rPr b="0" sz="1862" spc="-1" strike="noStrike"><a:solidFill><a:srgbClr val="595959"/></a:solidFill></a:rPr><a:t>Gr&#225;fico de Setores ou Pizza</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart.title_style,
            ChartTextStyle::default(),
            "no c:title/c:txPr exists, so the element-level style must stay empty"
        );
        use crate::theme::Rgb;
        let para = chart.title_paras.first().expect("one paragraph");
        assert_eq!(para.style.sz_centipt, Some(1862));
        assert_eq!(para.style.bold, Some(false));
        assert_eq!(
            para.style.color,
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb {
                    r: 0x59,
                    g: 0x59,
                    b: 0x59,
                }),
                transforms: Vec::new(),
            }),
        );
    }

    /// REQ: CHT-REQ-9 (c:autoTitleDeleted suppresses the auto title)
    #[test]
    fn parse_chart_space_reads_auto_title_deleted() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.explicit_title, None);
        assert!(chart.auto_title_deleted);
    }

    /// REQ: CHT-REQ-1 (c:barDir col vs bar)
    #[test]
    fn parse_chart_space_reads_col_bar_dir_as_not_horizontal() {
        let xml_text = String::from_utf8(bar_chart_xml()).expect("valid utf8");
        let xml = xml_text.replace(r#"barDir val="bar""#, r#"barDir val="col""#);
        let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.kind, ChartKind::BarCol { horizontal: false });
    }

    /// Byte-for-byte `poi_chart-slide-bg.pptx`'s own two-series `c:ser`
    /// pair (trimmed to the minimum this test needs) — proves per-series
    /// direct `c:spPr/a:solidFill/a:schemeClr` colors resolve distinctly.
    /// REQ: CHT-REQ-6 (direct c:spPr/a:solidFill overrides the accent cycle)
    #[test]
    fn parse_chart_space_reads_two_series_own_direct_scheme_colors() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Series 1</c:v></c:pt></c:strCache></c:strRef></c:tx><c:spPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></c:spPr><c:cat><c:strRef><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Category 1</c:v></c:pt><c:pt idx="1"><c:v>Category 2</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>4.3</c:v></c:pt><c:pt idx="1"><c:v>2.5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:ser><c:idx val="1"/><c:order val="1"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Series 2</c:v></c:pt></c:strCache></c:strRef></c:tx><c:spPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></c:spPr><c:cat><c:strRef><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Category 1</c:v></c:pt><c:pt idx="1"><c:v>Category 2</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>1.1</c:v></c:pt><c:pt idx="1"><c:v>2.2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.series.len(), 2);
        assert_eq!(
            chart.series[0].color,
            Some(FillColorRef::Scheme("accent1".to_string()))
        );
        assert_eq!(
            chart.series[1].color,
            Some(FillColorRef::Scheme("accent2".to_string()))
        );
        assert_eq!(chart.series[1].values, vec![1_100_000, 2_200_000]);
    }

    /// Byte-for-byte `poi_pie-chart.pptx`'s own `c:pieChart` -- proves the
    /// pie kind, `c:firstSliceAng` neighbor element does not confuse
    /// parsing, and a chart with no `c:valAx`/`c:catAx`/gridlines at all
    /// (pie charts author neither) degrades those fields to `false`.
    /// REQ: CHT-REQ-1, CHT-REQ-4 (real fixture lift)
    #[test]
    fn parse_chart_space_reads_the_real_pie_chart_fixture() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:layout/><c:pieChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Sales</c:v></c:pt></c:strCache></c:strRef></c:tx><c:cat><c:strRef><c:strCache><c:ptCount val="4"/><c:pt idx="0"><c:v>1st Qtr</c:v></c:pt><c:pt idx="1"><c:v>2nd Qtr</c:v></c:pt><c:pt idx="2"><c:v>3rd Qtr</c:v></c:pt><c:pt idx="3"><c:v>4th Qtr</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="4"/><c:pt idx="0"><c:v>8.1999999999999993</c:v></c:pt><c:pt idx="1"><c:v>3.2</c:v></c:pt><c:pt idx="2"><c:v>1.4</c:v></c:pt><c:pt idx="3"><c:v>1.2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:firstSliceAng val="0"/></c:pieChart></c:plotArea><c:legend><c:legendPos val="r"/></c:legend></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.kind, ChartKind::Pie);
        assert_eq!(chart.series[0].values[0], 8_200_000);
        assert!(!chart.value_axis_gridlines);
        assert!(!chart.category_axis_gridlines);
    }

    /// Byte-for-byte `poi_scatter-chart.pptx`'s own `c:scatterChart` --
    /// proves `c:xVal` as a `c:strRef` (not numeric) resolves
    /// `x_values: None`, and `c:yVal` feeds `values`.
    /// REQ: CHT-REQ-3 (degrade rather than fabricate an x axis)
    #[test]
    fn parse_chart_space_reads_scatter_with_non_numeric_x_as_none() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:scatterChart><c:scatterStyle val="lineMarker"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Sales</c:v></c:pt></c:strCache></c:strRef></c:tx><c:xVal><c:strRef><c:strCache><c:ptCount val="4"/><c:pt idx="0"><c:v>1st Qtr</c:v></c:pt><c:pt idx="1"><c:v>2nd Qtr</c:v></c:pt><c:pt idx="2"><c:v>3rd Qtr</c:v></c:pt><c:pt idx="3"><c:v>4th Qtr</c:v></c:pt></c:strCache></c:strRef></c:xVal><c:yVal><c:numRef><c:numCache><c:ptCount val="4"/><c:pt idx="0"><c:v>8.200000000000001</c:v></c:pt><c:pt idx="1"><c:v>3.2</c:v></c:pt><c:pt idx="2"><c:v>1.4</c:v></c:pt><c:pt idx="3"><c:v>1.2</c:v></c:pt></c:numCache></c:numRef></c:yVal></c:ser></c:scatterChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.kind, ChartKind::Scatter);
        assert_eq!(chart.series[0].x_values, None);
        assert_eq!(
            chart.series[0].values,
            vec![8_200_000, 3_200_000, 1_400_000, 1_200_000]
        );
    }

    /// A scatter series whose `c:xVal` IS a real `c:numRef` with every
    /// point present resolves `Some` numeric x values.
    /// REQ: CHT-REQ-1, CHT-REQ-4 (scatter x/y pair lift)
    #[test]
    fn parse_chart_space_reads_scatter_with_numeric_x_as_some() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:scatterChart><c:ser><c:idx val="0"/><c:order val="0"/><c:xVal><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>2.5</c:v></c:pt></c:numCache></c:numRef></c:xVal><c:yVal><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt></c:numCache></c:numRef></c:yVal></c:ser></c:scatterChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.series[0].x_values, Some(vec![1_500_000, 2_500_000]));
        assert_eq!(chart.series[0].values, vec![10_000_000, 20_000_000]);
    }

    /// Byte-for-byte `poi_radar-chart.pptx`'s own `c:radarChart` -- proves
    /// the radar kind, `c:radarStyle` "marker" (not "filled") resolves
    /// `radar_filled: false`, and `c:catAx`'s own `c:majorGridlines`
    /// (radar's concentric-polygon axis lines) is read distinctly from
    /// the value axis's.
    /// REQ: CHT-REQ-1, CHT-REQ-4 (real fixture lift)
    #[test]
    fn parse_chart_space_reads_the_real_radar_chart_fixture() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:radarChart><c:radarStyle val="marker"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Sales</c:v></c:pt></c:strCache></c:strRef></c:tx><c:marker><c:symbol val="none"/></c:marker><c:cat><c:strRef><c:strCache><c:ptCount val="4"/><c:pt idx="0"><c:v>1st Qtr</c:v></c:pt><c:pt idx="1"><c:v>2nd Qtr</c:v></c:pt><c:pt idx="2"><c:v>3rd Qtr</c:v></c:pt><c:pt idx="3"><c:v>4th Qtr</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="4"/><c:pt idx="0"><c:v>8.2</c:v></c:pt><c:pt idx="1"><c:v>3.2</c:v></c:pt><c:pt idx="2"><c:v>1.4</c:v></c:pt><c:pt idx="3"><c:v>1.2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:radarChart><c:valAx><c:axId val="2"/><c:majorGridlines/></c:valAx><c:catAx><c:axId val="1"/><c:majorGridlines/></c:catAx></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.kind, ChartKind::Radar);
        assert!(!chart.radar_filled);
        assert!(chart.value_axis_gridlines);
        assert!(chart.category_axis_gridlines);
    }

    /// REQ: CHT-REQ-1 (radar is in the v1 plot-type set)
    #[test]
    fn parse_chart_space_reads_radar_style_filled() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:radarChart><c:radarStyle val="filled"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:radarChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert!(chart.radar_filled);
    }

    /// REQ: CHT-REQ-3 (graceful degrade at every link)
    #[test]
    fn parse_chart_space_none_without_a_chart_or_plot_area_or_recognized_type() {
        assert_eq!(
            parse_chart_space(
                &RawTree::parse(b"<c:chartSpace/>", &XmlLimits::default()).unwrap()
            ),
            None
        );
        assert_eq!(
            parse_chart_space(
                &RawTree::parse(b"<c:chartSpace><c:chart/></c:chartSpace>", &XmlLimits::default())
                    .unwrap()
            ),
            None
        );
        let unrecognized = br#"<c:chartSpace><c:chart><c:plotArea><c:surfaceChart/></c:plotArea></c:chart></c:chartSpace>"#;
        assert_eq!(
            parse_chart_space(&RawTree::parse(unrecognized, &XmlLimits::default()).unwrap()),
            None
        );
    }

    /// REQ: CHT-REQ-3 (never a half-built value)
    #[test]
    fn parse_chart_space_none_with_a_recognized_type_but_zero_series() {
        let xml = br#"<c:chartSpace><c:chart><c:plotArea><c:barChart><c:barDir val="col"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        assert_eq!(
            parse_chart_space(&RawTree::parse(xml, &XmlLimits::default()).unwrap()),
            None
        );
    }

    /// REQ: CHT-REQ-4 (sparse c:pt@idx to dense series)
    #[test]
    fn num_cache_dense_defaults_a_missing_point_to_none_then_the_caller_zero_fills() {
        let xml = br#"<c:chartSpace><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="2"><c:v>C</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="2"><c:v>3</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.categories, vec!["A", "", "C"]);
        assert_eq!(chart.series[0].values, vec![1_000_000, 0, 3_000_000]);
    }

    /// Byte-for-byte the shape of `oxpt_CU018-Chart-Cached-Data-41.pptx`'s
    /// own real `c:ser` (trimmed to one series): `c:tx/c:v` (direct,
    /// already covered elsewhere), `c:cat/c:strLit`, `c:val/c:numLit` --
    /// the inline-literal `CT_AxDataSource`/`CT_NumDataSource` choice,
    /// with no `c:strRef`/`c:numRef`/`c:f` formula anywhere in the file.
    /// Confirmed real bug this test locks in: before `value_child_dense`/
    /// `categories_of` read `c:numLit`/`c:strLit`, this fixture's own
    /// bars/gridlines/categories silently resolved to nothing (only the
    /// legend, built from `c:tx/c:v`, painted) -- found by rendering the
    /// real fixture and looking, not by a prior test (none of the other
    /// nine driving fixtures use the literal form).
    /// REQ: CHT-REQ-4 (c:numLit/c:strLit inline literal data source)
    #[test]
    fn parse_chart_space_reads_inline_literal_cat_and_val() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Car</c:v></c:tx><c:spPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></c:spPr><c:cat><c:strLit><c:ptCount val="4"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt><c:pt idx="2"><c:v>Q3</c:v></c:pt><c:pt idx="3"><c:v>Q4</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="4"/><c:pt idx="0"><c:v>320</c:v></c:pt><c:pt idx="1"><c:v>310</c:v></c:pt><c:pt idx="2"><c:v>320</c:v></c:pt><c:pt idx="3"><c:v>330</c:v></c:pt></c:numLit></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("real fixture shape must parse");
        assert_eq!(chart.categories, vec!["Q1", "Q2", "Q3", "Q4"]);
        assert_eq!(chart.series[0].name.as_deref(), Some("Car"));
        assert_eq!(
            chart.series[0].values,
            vec![320_000_000, 310_000_000, 320_000_000, 330_000_000]
        );
        assert_eq!(
            chart.series[0].color,
            Some(FillColorRef::Scheme("accent1".to_string()))
        );
    }

    /// The identical `c:numLit` literal form, this time on a scatter
    /// series' own `c:xVal` (mirroring [`x_values_of`]'s own `c:numRef`
    /// coverage in `parse_chart_space_reads_scatter_with_numeric_x_as_some`).
    /// REQ: CHT-REQ-4 (literal c:xVal source)
    #[test]
    fn parse_chart_space_reads_scatter_xval_as_inline_literal() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:scatterChart><c:ser><c:idx val="0"/><c:order val="0"/><c:xVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>2.5</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt></c:numLit></c:yVal></c:ser></c:scatterChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.series[0].x_values, Some(vec![1_500_000, 2_500_000]));
        assert_eq!(chart.series[0].values, vec![10_000_000, 20_000_000]);
    }

    /// REQ: CHT-REQ-5 (the single value-scaling boundary's formatting side)
    #[test]
    fn format_value_micros_trims_trailing_zeros_and_handles_whole_numbers() {
        assert_eq!(format_value_micros(8_200_000), "8.2");
        assert_eq!(format_value_micros(4_000_000), "4");
        assert_eq!(format_value_micros(-1_500_000), "-1.5");
        assert_eq!(format_value_micros(0), "0");
    }

    // ------------------------------------------------------- chart bg fill

    /// Byte-for-byte `poi_chart-picture-bg.pptx`'s own real `c:chartSpace/
    /// c:spPr` (trimmed of the unrelated `a:ln`/`a:effectLst` siblings —
    /// [`sp_pr_bg_fill`] only ever reaches into the fill itself) and
    /// `c:plotArea/c:spPr` (real `a:noFill`). Confirmed real gap this
    /// closes: before this reader, neither `c:spPr` was read at all, so
    /// the chart kept a plain white background where real PowerPoint
    /// shows a full-bleed photo (`docs/PROGRESS.md`'s own disclosed gap
    /// note on this exact fixture).
    #[test]
    fn parse_chart_space_reads_the_real_picture_bg_fixtures_blip_fill() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr></c:plotArea></c:chart><c:spPr><a:blipFill><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:ln w="28575"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst/></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("real fixture must parse");
        assert_eq!(
            chart.chart_space_bg,
            Some(ChartBgFill::Picture {
                rid: "rId3".to_string(),
                stretch_rect: [0, 0, 0, 0],
                tile: None,
            })
        );
        assert_eq!(chart.plot_area_bg, None);
    }

    /// `Test_Examples/pptx/poi_chart-texture-bg.pptx`'s own
    /// `ppt/charts/chart1.xml` `c:chartSpace/c:spPr`, verbatim: the
    /// `a:blipFill` authors `a:tile`, not `a:stretch`.
    ///
    /// Pins the distinction that actually drives the pixels: `tile` must
    /// come back `Some` with ECMA's own 100% default preserved from the
    /// authored `sx`/`sy`, and `stretch_rect` must stay at its all-zero
    /// default rather than being read as "stretch to the fill area". The
    /// two branches are mutually exclusive, and treating this file's
    /// `a:tile` as a stretch is exactly the bug this test exists to keep
    /// fixed — one 128px tile magnified ~5x across the chart frame
    /// instead of repeating at a 164px period.
    #[test]
    fn parse_chart_space_reads_the_texture_bg_fixtures_authored_tile() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:blipFill><a:blip r:embed="rId3"/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill><a:ln w="28575"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst/></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("real fixture must parse");
        assert_eq!(
            chart.chart_space_bg,
            Some(ChartBgFill::Picture {
                rid: "rId3".to_string(),
                stretch_rect: [0, 0, 0, 0],
                tile: Some(BgTileInfo {
                    sx_pct1000: 100_000,
                    sy_pct1000: 100_000,
                    tx_emu: 0,
                    ty_emu: 0,
                }),
            })
        );
    }

    /// Every `a:tile` attribute is optional; each falls back to ECMA's
    /// own stated default independently (`sx`/`sy` -> 100%, `tx`/`ty` ->
    /// 0), and a non-default authored value is carried through verbatim
    /// rather than being normalized. A bare `<a:tile/>` must still read
    /// as a tile — "tile at native size", not as an absent fill mode that
    /// would silently fall back to the stretch path.
    #[test]
    fn parse_chart_space_tile_defaults_each_attribute_independently() {
        let one = |tile_attrs: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:blipFill><a:blip r:embed="rId1"/><a:tile {tile_attrs}/></a:blipFill></c:spPr></c:chartSpace>"#
            );
            let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
            match parse_chart_space(&tree).expect("parses").chart_space_bg {
                Some(ChartBgFill::Picture { tile, .. }) => tile,
                other => panic!("expected a picture fill, got {other:?}"),
            }
        };
        assert_eq!(
            one(""),
            Some(BgTileInfo {
                sx_pct1000: 100_000,
                sy_pct1000: 100_000,
                tx_emu: 0,
                ty_emu: 0,
            }),
            "a bare <a:tile/> is still a tile, at ECMA's own defaults"
        );
        assert_eq!(
            one(r#"sx="50000" ty="914400""#),
            Some(BgTileInfo {
                sx_pct1000: 50_000,
                sy_pct1000: 100_000,
                tx_emu: 0,
                ty_emu: 914_400,
            }),
            "authored attributes carry through; absent ones default alone"
        );
    }

    #[test]
    fn parse_chart_space_reads_a_solid_chart_space_background() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart.chart_space_bg,
            Some(ChartBgFill::Solid(FillColorRef::Srgb(
                parse_hex_rgb("336699").unwrap()
            )))
        );
    }

    #[test]
    fn parse_chart_space_reads_a_picture_fill_with_authored_stretch_insets() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:spPr><a:blipFill><a:blip r:embed="rId9"/><a:stretch><a:fillRect l="1000" t="-2000" r="3000" b="4000"/></a:stretch></a:blipFill></c:spPr></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(
            chart.plot_area_bg,
            Some(ChartBgFill::Picture {
                rid: "rId9".to_string(),
                stretch_rect: [1000, -2000, 3000, 4000],
                tile: None,
            })
        );
    }

    #[test]
    fn parse_chart_space_bg_is_none_for_nofill_and_for_a_gradient_fill() {
        let no_fill = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:noFill/></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(no_fill, &XmlLimits::default()).expect("parses");
        assert_eq!(parse_chart_space(&tree).expect("parses").chart_space_bg, None);

        let grad_fill = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst></a:gradFill></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(grad_fill, &XmlLimits::default()).expect("parses");
        assert_eq!(parse_chart_space(&tree).expect("parses").chart_space_bg, None);
    }

    #[test]
    fn parse_chart_space_bg_is_none_when_no_sppr_is_authored_at_all() {
        // `bar_chart_xml()`'s own `c:chartSpace` authors no `c:spPr` at
        // all (real `poi_bar-chart.pptx` shape) -- both fields must stay
        // `None`, not a fabricated default.
        let tree = RawTree::parse(&bar_chart_xml(), &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("real fixture must parse");
        assert_eq!(chart.chart_space_bg, None);
        assert_eq!(chart.plot_area_bg, None);
    }

    // ------------------------------------------------------------ 3-D charts

    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`'s own
    /// `chart1.xml` (slide 5), caches trimmed to two points: a
    /// `c:bar3DChart` whose `c:view3D` authors only `rAngAx`.
    fn aascu_bar3d_xml() -> &'static [u8] {
        br##"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:view3D><c:rAngAx val="1"/></c:view3D><c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="8.5593128983877054E-2"/><c:y val="2.8571428571428574E-2"/><c:w val="0.90916455755530567"/><c:h val="0.75600487439070141"/></c:manualLayout></c:layout><c:bar3DChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:dLbls><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="1"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:showVal val="1"/></c:dLbls><c:cat><c:strRef><c:f>Data!$A$9:$A$10</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>100 years and over</c:v></c:pt><c:pt idx="1"><c:v>95 to 99 years</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Data!$B$9:$B$10</c:f><c:numCache><c:formatCode>#,##0</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>79.626390103711074</c:v></c:pt><c:pt idx="1"><c:v>83.57194565858245</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:shape val="box"/><c:axId val="171811200"/><c:axId val="171812736"/><c:axId val="0"/></c:bar3DChart><c:catAx><c:axId val="171811200"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="b"/><c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr b="1"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:crossAx val="171812736"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx><c:valAx><c:axId val="171812736"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="#,##0" sourceLinked="1"/><c:tickLblPos val="none"/><c:crossAx val="171811200"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"##
    }

    /// A `c:bar3DChart` lifts to the same [`ChartKind::BarCol`] its 2-D
    /// sibling does, with everything 3-D-specific on [`RawChart::three_d`].
    #[test]
    fn parse_bar3d_chart_lifts_to_bar_col_plus_its_3d_record() {
        let tree = RawTree::parse(aascu_bar3d_xml(), &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("a bar3DChart is a recognized plot type");
        assert_eq!(chart.kind, ChartKind::BarCol { horizontal: false });
        assert_eq!(chart.categories.len(), 2);
        assert_eq!(chart.series[0].values, vec![79_626_390, 83_571_946]);
        assert_eq!(chart.bar_gap_width_pct, 150, "ECMA default gap width applies to 3-D too");
        assert!(chart.value_axis_gridlines);
        let t = chart.three_d.expect("3-D record present");
        assert_eq!(t.rot_x_deg, None, "rotX absent stays absent; the painter supplies 15");
        assert_eq!(t.rot_y_deg, None);
        assert_eq!(t.right_angle_axes, Some(true));
        assert_eq!(t.depth_pct, 100);
        assert_eq!(t.gap_depth_pct, 150);
        assert_eq!(
            t.floor,
            Chart3DSurface {
                fill: None,
                line: SurfaceLine::Default
            }
        );
        assert!(t.value_axis_deleted);
        assert!(!t.category_axis_deleted);
        assert!(!t.category_ticks_none);
        let labels = t.data_labels.expect("showVal is on");
        assert_eq!(labels.sz_centipt, Some(1400));
        assert_eq!(labels.bold, Some(true));
        assert!(t.data_labels_integer, "#,##0 is a whole-number format");
    }

    /// `poi_LIBRE_OFFICE-100610-0.pptx`'s `chart18.xml` shape: authored
    /// view angles, hidden floor, a filled back wall, both axes deleted,
    /// a General value format.
    #[test]
    fn parse_bar3d_reads_authored_view_angles_hidden_walls_and_deleted_axes() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/><c:perspective val="30"/></c:view3D><c:floor><c:spPr><a:noFill/><a:ln w="6480"><a:noFill/></a:ln></c:spPr></c:floor><c:backWall><c:spPr><a:solidFill><a:srgbClr val="d9d9d9"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:backWall><c:plotArea><c:bar3DChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:dLbls><c:showVal val="1"/></c:dLbls><c:val><c:numRef><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>6</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:gapWidth val="0"/><c:gapDepth val="80"/><c:shape val="box"/></c:bar3DChart><c:catAx><c:axId val="1"/><c:delete val="1"/><c:majorTickMark val="none"/></c:catAx><c:valAx><c:axId val="2"/><c:delete val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.kind, ChartKind::BarCol { horizontal: true });
        assert_eq!(chart.bar_gap_width_pct, 0);
        let t = chart.three_d.expect("3-D record present");
        assert_eq!((t.rot_x_deg, t.rot_y_deg), (Some(15), Some(20)));
        assert_eq!(t.gap_depth_pct, 80);
        assert_eq!(t.floor.line, SurfaceLine::None);
        assert_eq!(t.floor.fill, None);
        assert_eq!(
            t.back_wall.fill,
            Some(FillColorRef::Srgb(parse_hex_rgb("d9d9d9").expect("hex")))
        );
        assert_eq!(
            t.side_wall,
            Chart3DSurface {
                fill: None,
                line: SurfaceLine::Default
            }
        );
        assert!(t.value_axis_deleted && t.category_axis_deleted && t.category_ticks_none);
        assert_eq!(t.data_labels, Some(ChartTextStyle::default()));
        assert!(!t.data_labels_integer, "General prints the value as cached");
    }

    /// Every 2-D chart keeps `three_d: None` -- the painter's only switch
    /// into the 3-D path.
    #[test]
    fn parse_2d_bar_chart_has_no_3d_record() {
        let tree = RawTree::parse(&bar_chart_xml(), &XmlLimits::default()).expect("parses");
        assert_eq!(parse_chart_space(&tree).expect("parses").three_d, None);
    }

    /// A 3-D type is admitted as the PRIMARY plot type only: riding along
    /// after a 2-D one it must not become a combo overlay that paints
    /// over the 2-D chart.
    #[test]
    fn a_bar3d_after_a_2d_bar_chart_is_not_an_overlay() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart><c:bar3DChart><c:barDir val="col"/><c:ser><c:idx val="1"/><c:order val="1"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:bar3DChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.three_d, None);
        assert!(chart.overlays.is_empty());
    }

    /// `poi_LIBRE_OFFICE-100610-0.pptx`'s `chart17.xml` shape: a
    /// `c:pie3DChart` with per-point `c:dPt` colours and a perspective.
    #[test]
    fn parse_pie3d_lifts_to_pie_with_point_colours_and_perspective() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:view3D><c:rotX val="30"/><c:rotY val="0"/><c:rAngAx val="0"/><c:perspective val="30"/></c:view3D><c:plotArea><c:pie3DChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/><c:spPr><a:solidFill><a:srgbClr val="5b9bd5"/></a:solidFill></c:spPr><c:dPt><c:idx val="0"/><c:spPr><a:solidFill><a:srgbClr val="5b9bd5"/></a:solidFill></c:spPr></c:dPt><c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="ed7d31"/></a:solidFill></c:spPr></c:dPt><c:dLbls><c:showVal val="1"/></c:dLbls><c:cat><c:strRef><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Branco</c:v></c:pt><c:pt idx="1"><c:v>Prata</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>4</c:v></c:pt><c:pt idx="1"><c:v>6</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:pie3DChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("a pie3DChart is a recognized plot type");
        assert_eq!(chart.kind, ChartKind::Pie);
        let t = chart.three_d.expect("3-D record present");
        assert_eq!((t.rot_x_deg, t.rot_y_deg), (Some(30), Some(0)));
        assert_eq!(t.right_angle_axes, Some(false));
        assert_eq!(t.perspective, 30);
        assert_eq!(t.gap_depth_pct, 0, "gap depth is a bar-only setting");
        assert_eq!(
            t.point_colors,
            vec![
                (0, FillColorRef::Srgb(parse_hex_rgb("5b9bd5").expect("hex"))),
                (1, FillColorRef::Srgb(parse_hex_rgb("ed7d31").expect("hex"))),
            ]
        );
        assert!(t.data_labels.is_some());
    }

    /// `c:chartSpace/c:style@val` is read off the chart space, and an
    /// absent element leaves the gallery default -- the value whose
    /// automatic colour is the plain accent cycle, i.e. this engine's own
    /// pre-`c:style` behaviour.
    #[test]
    fn chart_style_reads_off_the_chart_space_and_defaults_to_the_accent_cycle() {
        let with_style = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:style val="12"/><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(with_style, &XmlLimits::default()).expect("parses");
        assert_eq!(parse_chart_space(&tree).expect("chart").style, 12);

        let no_style = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(no_style, &XmlLimits::default()).expect("parses");
        assert_eq!(
            parse_chart_space(&tree).expect("chart").style,
            DEFAULT_CHART_STYLE
        );

        // Out of `ST_Style`'s own 1..=48, and non-numeric, both fall back.
        for bad in [
            br#"<c:style val="0"/>"#.as_slice(),
            br#"<c:style val="49"/>"#.as_slice(),
            br#"<c:style val="plain"/>"#.as_slice(),
            br#"<c:style/>"#.as_slice(),
        ] {
            let mut xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">"#.to_vec();
            xml.extend_from_slice(bad);
            xml.extend_from_slice(br#"<c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#);
            let tree = RawTree::parse(&xml, &XmlLimits::default()).expect("parses");
            assert_eq!(
                parse_chart_space(&tree).expect("chart").style,
                DEFAULT_CHART_STYLE,
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    /// The gallery column each `c:style` lands in: columns 1 and 2 are the
    /// accent cycle (column 1's own `dk1` greyscale pattern is a disclosed
    /// gap mapped onto the cycle), columns 3..8 are `accent1..accent6`
    /// monochromatic, and the pattern repeats every 8 for all six rows.
    #[test]
    fn chart_style_columns_map_to_the_accent_cycle_and_the_six_monochrome_families() {
        for row_base in [1u32, 9, 17, 25, 33, 41] {
            assert_eq!(
                chart_style_colours(row_base),
                ChartStyleColours::AccentCycle,
                "style {row_base}"
            );
            assert_eq!(
                chart_style_colours(row_base + 1),
                ChartStyleColours::AccentCycle,
                "style {}",
                row_base + 1
            );
            for slot in 1..=6u32 {
                assert_eq!(
                    chart_style_colours(row_base + 1 + slot),
                    ChartStyleColours::Monochrome(slot),
                    "style {}",
                    row_base + 1 + slot
                );
            }
        }
        // The two styles this corpus actually authors, spelled out.
        assert_eq!(chart_style_colours(2), ChartStyleColours::AccentCycle);
        assert_eq!(chart_style_colours(18), ChartStyleColours::AccentCycle);
        assert_eq!(chart_style_colours(12), ChartStyleColours::Monochrome(2));
        // Out of range -> the default's own column.
        assert_eq!(chart_style_colours(0), ChartStyleColours::AccentCycle);
        assert_eq!(chart_style_colours(49), ChartStyleColours::AccentCycle);
    }

    /// Style 2's own accent cycle, at every series count this corpus
    /// plots (1..=5): plain `accent1..accentN`, no shade and no tint, so
    /// the five style-2 chart slides keep the colours they already had.
    #[test]
    fn the_accent_cycle_family_applies_no_fade_within_one_turn() {
        for count in 1..=6usize {
            for index in 0..count {
                let auto = auto_series_colour(2, index, count);
                assert_eq!(
                    auto,
                    AutoSeriesColour {
                        accent_slot: u32::try_from(index).expect("small") + 1,
                        fade_permille: 0,
                    },
                    "count {count} index {index}"
                );
            }
        }
    }

    /// Style 12's own `accent2` ramp at four series -- the measurement
    /// this whole path was derived from. PowerPoint's own exports of
    /// `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slides 6 and 7
    /// paint `7C1E28`/`942632`/`B16F73`/`CFB0B1` over that deck's
    /// `accent2` = `9F2936`; the steps below are shade 58000, shade
    /// 86000, tint 86000, tint 58000, and the final assertion carries
    /// each one through the real transform to the measured bytes.
    #[test]
    fn chart_style_12_ramps_accent2_from_shade_58_to_tint_58_at_four_series() {
        let steps: Vec<AutoSeriesColour> =
            (0..4).map(|i| auto_series_colour(12, i, 4)).collect();
        assert_eq!(
            steps,
            vec![
                AutoSeriesColour {
                    accent_slot: 2,
                    fade_permille: -42_000
                },
                AutoSeriesColour {
                    accent_slot: 2,
                    fade_permille: -14_000
                },
                AutoSeriesColour {
                    accent_slot: 2,
                    fade_permille: 14_000
                },
                AutoSeriesColour {
                    accent_slot: 2,
                    fade_permille: 42_000
                },
            ]
        );

        let accent2 = (0x9F, 0x29, 0x36);
        let measured = [
            (0x7Cu8, 0x1Eu8, 0x28u8),
            (0x94, 0x26, 0x32),
            (0xB1, 0x6F, 0x73),
            (0xCF, 0xB0, 0xB1),
        ];
        for (step, want) in steps.iter().zip(measured) {
            let op = if step.fade_permille < 0 {
                xenon_layout::color::ColorTransformOp::Shade(100_000 + step.fade_permille)
            } else {
                xenon_layout::color::ColorTransformOp::Tint(100_000 - step.fade_permille)
            };
            let got = xenon_layout::color::apply_color_transforms(accent2, &[op]);
            assert_eq!(
                (got.r, got.g, got.b),
                want,
                "{:?} over accent2",
                step.fade_permille
            );
        }
    }

    /// The step ramp is exclusive at both ends and symmetric about zero,
    /// at every count: nothing ever reaches shade 30000 or tint 30000,
    /// an odd count leaves its middle series on the bare accent, and the
    /// single-series case -- every monochrome chart in this corpus bar
    /// the two cooper slides -- is that bare accent too.
    #[test]
    fn the_monochrome_ramp_is_exclusive_and_symmetric_at_every_count() {
        assert_eq!(auto_series_colour(12, 0, 1).fade_permille, 0);
        for count in 1..=12usize {
            let fades: Vec<i64> = (0..count)
                .map(|i| auto_series_colour(12, i, count).fade_permille)
                .collect();
            for (i, f) in fades.iter().enumerate() {
                assert!(
                    f.abs() < 70_000,
                    "count {count} index {i} step {f} reached the endpoint"
                );
            }
            for (lo, hi) in fades.iter().zip(fades.iter().rev()) {
                assert_eq!(*lo, -*hi, "count {count} is not symmetric: {fades:?}");
            }
            assert!(
                fades.windows(2).all(|w| w[0] < w[1]),
                "count {count} does not run dark to light: {fades:?}"
            );
        }
        // Every series of a monochrome style stays on its one accent.
        assert!((0..9)
            .all(|i| auto_series_colour(12, i, 9).accent_slot == 2));
    }

    /// A plot type this module does not paint still resolves `None` -- the
    /// frame paints nothing, as before -- and never panics.
    #[test]
    fn an_unrecognized_3d_plot_type_still_resolves_none() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:area3DChart><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:area3DChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        assert!(parse_chart_space(&tree).is_none());
    }
}
