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
//!    other scope limit in this crate already has).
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
//! (`c:numFmt`), `c:dPt`
//! (per-point color overrides — every point in a series paints that
//! series' own single resolved color), and stacked/percent-stacked
//! bar grouping (`c:grouping` is read nowhere; every bar chart paints as
//! `clustered`, the ECMA default and the only grouping any driving
//! fixture authors).
//!
//! Every scan here shares the same real limitation every other raw-XML
//! reader in this crate already discloses: `c:pt/c:v`'s own text content
//! is assumed to contain no literal, unescaped `</` byte sequence (true
//! for every real numCache/strCache this project has seen — PowerPoint
//! always entity-escapes and never authors these as CDATA).

use xenon_model::package::Package;
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use xenon_layout::math::EMU_PER_PX_AT_SCALE_1;

use crate::theme::{color_ref_in, parse_hex_rgb, BgTileInfo, FillColorRef, FillRef};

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
pub const VALUE_MICROS_SCALE: i64 = 1_000_000;

/// Which `c:plotArea` chart-type element this frame's own chart data
/// authors — see the module doc comment's item 1 for the exact selection
/// rule (first recognized child, combo charts narrowed to their first
/// plotted type).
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

/// One chart frame's own narrowly-lifted content (see the module's own
/// doc comment for the exact scope).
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
    /// `c:autoTitleDeleted@val` — `true` only for an explicit `"1"`;
    /// absent or any other value is ECMA's own documented default
    /// (`false`, a title is shown). When `true`, no title paints at all,
    /// not even the auto-generated single-series-name fallback.
    pub auto_title_deleted: bool,
    /// `c:chartSpace/c:spPr`'s own background fill + border, covering the
    /// *entire* chart frame — painted by `crate::render::
    /// chart_paint_additions` before any data geometry, real PowerPoint's
    /// own bottom layer for a chart (confirmed against
    /// `Test_Examples/pptx/poi_chart-texture-bg.pptx`, whose own
    /// `c:spPr` authors an `a:blipFill/a:tile` — a repeating texture —
    /// plus an `a:ln` border). `None` when `c:spPr` is absent, or present
    /// but authors neither a recognized fill nor a line (see
    /// [`ChartAreaFill`]'s own doc comment for the disclosed fill-kind
    /// scope).
    pub chart_space_bg: Option<ChartAreaFill>,
    /// `c:plotArea/c:spPr`'s own background fill + border — the identical
    /// shape as [`Self::chart_space_bg`], scoped to just the plotted
    /// region instead of the whole frame, painted immediately after it
    /// (and still before any series/gridline geometry).
    pub plot_area_bg: Option<ChartAreaFill>,
    /// The chart part's own package part name (e.g. `"ppt/charts/
    /// chart1.xml"`), set by [`load_chart`] after parsing — needed to
    /// resolve [`ChartAreaFillKind::Blip::r_id`] against *this part's
    /// own* relationships (a chart's `a:blip@r:embed` is relative to the
    /// chart part, never the slide part). Empty for a [`RawChart`] built
    /// directly by [`parse_chart_space`] without going through
    /// [`load_chart`] (every one of this module's own unit tests) — an
    /// empty part name simply never matches a real rel-graph edge, so a
    /// blip fill on such a value resolves no bytes rather than panicking.
    pub chart_part_name: String,
}

/// One `c:spPr`'s own background fill + border — either `c:chartSpace`'s
/// (the whole chart frame) or `c:plotArea`'s (just the plotted region),
/// see [`RawChart::chart_space_bg`]/[`RawChart::plot_area_bg`]'s own doc
/// comments. Scope, disclosed like every other narrow-first-slice reader
/// in this crate: only `a:solidFill` and `a:blipFill` (`a:tile` or the
/// ECMA-default `a:stretch`) are read as a *fill* — `a:gradFill`/
/// `a:pattFill`/an explicit `a:noFill` all resolve `fill: None`, same as
/// "absent" (the caller simply paints nothing for that half).
#[derive(Debug, Clone, PartialEq)]
pub struct ChartAreaFill {
    /// The background fill, if any recognized kind is authored.
    pub fill: Option<ChartAreaFillKind>,
    /// `c:spPr/a:ln`'s own solid-color border, if authored with a
    /// resolvable `a:solidFill` — `a:noFill`/gradient/pattern line fills,
    /// and a `c:spPr` with no `a:ln` at all, both resolve `None`.
    pub line: Option<ChartAreaLine>,
}

/// [`ChartAreaFill::fill`]'s own two recognized `EG_FillProperties`
/// choices.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartAreaFillKind {
    /// `a:solidFill` — base color plus its LR-A2 transform chain (`a:
    /// lumMod`/`a:lumOff`/etc.), resolved at paint time the same way
    /// [`crate::theme::resolve_shape_fill`] resolves an ordinary shape's
    /// own solid fill.
    Solid(FillRef),
    /// `a:blipFill` — `a:blip@r:embed`'s own (unresolved) relationship
    /// id, plus `a:tile`'s own repeat parameters when that's the
    /// authored `EG_FillModeProperties` choice. `tile: None` means the
    /// *other* choice, `a:stretch` (or no fill-mode child at all, ECMA's
    /// own stretch default) — a plain single-image stretch across the
    /// whole background rect, [`BgTileInfo`]'s own doc comment has the
    /// tile-case field semantics.
    Blip {
        /// `a:blip@r:embed`, relative to [`RawChart::chart_part_name`].
        r_id: String,
        tile: Option<BgTileInfo>,
    },
}

/// [`ChartAreaFill::line`]'s own resolved shape: a solid border color
/// (base + transform chain, same posture as [`ChartAreaFillKind::Solid`])
/// plus its width in EMU (`a:ln@w`, defaulting to the same one-device-
/// pixel-at-scale-1 hairline [`crate::theme::resolve_shape_line_width_
/// full`]'s own doc comment documents for an ordinary shape's line, for
/// the identical "0/absent = hairline" ECMA rule — this chart-area
/// reader has no `p:style/a:lnRef` style-matrix tier to fall back through
/// first, since `c:spPr` carries no `c:style` sibling at all).
#[derive(Debug, Clone, PartialEq)]
pub struct ChartAreaLine {
    pub color: FillRef,
    pub width_emu: i64,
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
    // [`RawChart::chart_part_name`]'s own doc comment: needed so a later
    // `c:spPr/a:blipFill/a:blip@r:embed` (chart_space_bg/plot_area_bg)
    // resolves against *this* part's own relationships, not the slide's.
    chart.chart_part_name = chart_part_name.to_string();
    Some(chart)
}

/// `c:chartSpace/c:chart` -> [`RawChart`] (see the module's own doc
/// comment for the exact scope). `None` when there is no `c:chart`, no
/// `c:plotArea`, no recognized chart-type child, or that chart-type
/// element has zero `c:ser` children — nothing to lay geometry out with,
/// the same "never a half-built value" posture
/// [`crate::table::table_in_graphic_frame_bag`] already has for a
/// gridCol-less `a:tblGrid`.
#[must_use]
pub fn parse_chart_space(tree: &RawTree) -> Option<RawChart> {
    let chart = direct_child_by_local(tree, tree.root_index(), b"chart")?;
    let plot_area = direct_child_by_local(tree, chart, b"plotArea")?;
    let (kind, type_node) = find_chart_type_node(tree, plot_area)?;

    let ser_nodes = direct_children_by_local(tree, type_node, b"ser");
    if ser_nodes.is_empty() {
        return None;
    }

    let mut series = Vec::with_capacity(ser_nodes.len());
    let mut categories = Vec::new();
    for &ser in &ser_nodes {
        let (name, color) = parse_ser_common(tree, ser);
        if matches!(kind, ChartKind::Scatter) {
            let values = value_child_dense(tree, ser, b"yVal");
            let x_values = x_values_of(tree, ser);
            series.push(RawChartSeries {
                name,
                values,
                x_values,
                color,
            });
        } else {
            let values = value_child_dense(tree, ser, b"val");
            if categories.is_empty() {
                categories = categories_of(tree, ser);
            }
            series.push(RawChartSeries {
                name,
                values,
                x_values: None,
                color,
            });
        }
    }

    let value_axis_gridlines = has_major_gridlines(tree, plot_area, b"valAx");
    let category_axis_gridlines = has_major_gridlines(tree, plot_area, b"catAx");
    let legend = legend_of(tree, chart);
    let radar_filled = matches!(kind, ChartKind::Radar) && is_radar_filled(tree, type_node);
    let (explicit_title, auto_title_deleted) = title_of(tree, chart);
    // `c:chartSpace/c:spPr` is a direct child of the document root (the
    // `c:chartSpace` element itself), a sibling of `c:chart` — never
    // nested inside it.
    let chart_space_bg = chart_area_fill_of(tree, tree.root_index());
    let plot_area_bg = chart_area_fill_of(tree, plot_area);

    Some(RawChart {
        kind,
        categories,
        series,
        value_axis_gridlines,
        category_axis_gridlines,
        legend,
        radar_filled,
        explicit_title,
        auto_title_deleted,
        chart_space_bg,
        plot_area_bg,
        chart_part_name: String::new(),
    })
}

/// [`RawChart::chart_space_bg`]/[`RawChart::plot_area_bg`]'s own reader:
/// `owner`'s direct `c:spPr` child (`owner` is either the `c:chartSpace`
/// root or a `c:plotArea` node — both carry a `c:spPr` in the identical
/// `CT_ShapeProperties`-like shape), resolved into a fill (first direct
/// `a:solidFill` or `a:blipFill` child found — `EG_FillProperties` is a
/// choice, so only one of them is ever actually present) plus an `a:ln`
/// border. `None` when there is no `c:spPr` at all, or one that resolves
/// neither a fill nor a line (module scope note on [`ChartAreaFill`]).
fn chart_area_fill_of(tree: &RawTree, owner: usize) -> Option<ChartAreaFill> {
    let sp_pr = direct_child_by_local(tree, owner, b"spPr")?;

    let fill = if let Some(solid) = direct_child_by_local(tree, sp_pr, b"solidFill") {
        node_span_text(tree, solid)
            .and_then(color_ref_in)
            .map(ChartAreaFillKind::Solid)
    } else if let Some(blip_fill) = direct_child_by_local(tree, sp_pr, b"blipFill") {
        direct_child_by_local(tree, blip_fill, b"blip")
            .and_then(|blip| element_attr_utf8(tree, blip, b"r:embed"))
            .map(|r_id| ChartAreaFillKind::Blip {
                r_id,
                tile: tile_info_of(tree, blip_fill),
            })
    } else {
        None
    };

    let line = direct_child_by_local(tree, sp_pr, b"ln").and_then(|ln| {
        let width_emu = element_attr_utf8(tree, ln, b"w")
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&w| w > 0)
            .unwrap_or(EMU_PER_PX_AT_SCALE_1);
        let color_node = direct_child_by_local(tree, ln, b"solidFill")?;
        let color = node_span_text(tree, color_node).and_then(color_ref_in)?;
        Some(ChartAreaLine { color, width_emu })
    });

    if fill.is_none() && line.is_none() {
        return None;
    }
    Some(ChartAreaFill { fill, line })
}

/// `blip_fill`'s own direct `a:tile` child, its four repeat attributes
/// each independently defaulted the same way [`crate::theme::
/// bg_blip_fill_tile`] defaults a slide background's identical element
/// (ECMA's own per-attribute defaults: `100_000` for an absent/
/// non-positive `sx`/`sy`, `0` for an absent/unparsable `tx`/`ty`).
/// `None` when `blip_fill` has no `a:tile` child at all (the `a:stretch`
/// — or fill-mode-absent — branch of the same `EG_FillModeProperties`
/// choice).
fn tile_info_of(tree: &RawTree, blip_fill: usize) -> Option<BgTileInfo> {
    let tile = direct_child_by_local(tree, blip_fill, b"tile")?;
    let attr_i32 = |name: &[u8]| element_attr_utf8(tree, tile, name).and_then(|s| s.parse::<i32>().ok());
    let attr_i64 = |name: &[u8]| element_attr_utf8(tree, tile, name).and_then(|s| s.parse::<i64>().ok());
    Some(BgTileInfo {
        sx_pct1000: attr_i32(b"sx").filter(|&v| v > 0).unwrap_or(100_000),
        sy_pct1000: attr_i32(b"sy").filter(|&v| v > 0).unwrap_or(100_000),
        tx_emu: attr_i64(b"tx").unwrap_or(0),
        ty_emu: attr_i64(b"ty").unwrap_or(0),
    })
}

/// `node`'s own exact byte span, UTF-8-decoded — used wherever a text-
/// span parser (here, [`crate::theme::color_ref_in`]) needs a specific
/// element's own subtree text rather than a single attribute.
fn node_span_text(tree: &RawTree, node: usize) -> Option<&str> {
    std::str::from_utf8(tree.bytes(tree.node(node).span)).ok()
}

/// `c:chart/c:title/c:tx/c:rich`'s own concatenated `a:p/a:r/a:t` run
/// text (every paragraph joined by a space; ECMA allows a multi-
/// paragraph title, this slice flattens it to one line) and `c:chart/
/// c:autoTitleDeleted@val`. `(None, false)` when `c:title` itself is
/// absent (no explicit text, title not deleted — the caller's own
/// single-series auto-title fallback still applies) or has no `c:tx` at
/// all (the common real-file case — module doc comment item on
/// [`RawChart::explicit_title`]).
fn title_of(tree: &RawTree, chart: usize) -> (Option<String>, bool) {
    let auto_title_deleted = direct_child_by_local(tree, chart, b"autoTitleDeleted")
        .and_then(|n| element_attr_utf8(tree, n, b"val"))
        .as_deref()
        == Some("1");
    let explicit_title = direct_child_by_local(tree, chart, b"title").and_then(|title| {
        let tx = direct_child_by_local(tree, title, b"tx")?;
        let rich = direct_child_by_local(tree, tx, b"rich")?;
        let RawKind::Element { children, .. } = &tree.node(rich).kind else {
            return None;
        };
        let mut parts: Vec<String> = Vec::new();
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
            }
            if !line.is_empty() {
                parts.push(line);
            }
        }
        let joined = parts.join(" ");
        (!joined.is_empty()).then_some(joined)
    });
    (explicit_title, auto_title_deleted)
}

/// The first recognized chart-type direct child of `c:plotArea` (module
/// doc comment item 1) plus that element's own node index (so the caller
/// can walk its `c:ser` children next).
fn find_chart_type_node(tree: &RawTree, plot_area: usize) -> Option<(ChartKind, usize)> {
    let RawKind::Element { children, .. } = &tree.node(plot_area).kind else {
        return None;
    };
    for &child in children {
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
        return Some((kind, child));
    }
    None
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
/// blank/missing point defaulted `0` (this function's own contract,
/// unlike [`num_cache_dense`]'s sparse `Option` — see
/// [`RawChartSeries::values`]'s own doc comment for why). ECMA's
/// `CT_NumDataSource` is a choice: `c:numRef/c:numCache` (a formula
/// reference plus its own cached snapshot — every one of this task's own
/// five single-chart driving fixtures) *or* `c:numLit` directly (an
/// inline literal with no formula at all — confirmed against
/// `oxpt_CU018-Chart-Cached-Data-41.pptx`'s own real chart1.xml, whose
/// every series authors `c:val/c:numLit`, not `c:numRef`). Both share the
/// identical `c:ptCount`/`c:pt[@idx]/c:v` inner shape
/// [`num_cache_dense`] already reads, so this just widens which element
/// it is handed.
fn value_child_dense(tree: &RawTree, ser: usize, child_name: &[u8]) -> Vec<i64> {
    let Some(v) = direct_child_by_local(tree, ser, child_name) else {
        return Vec::new();
    };
    let cache = direct_child_by_local(tree, v, b"numRef")
        .and_then(|nr| direct_child_by_local(tree, nr, b"numCache"))
        .or_else(|| direct_child_by_local(tree, v, b"numLit"));
    cache
        .map(|cache| {
            num_cache_dense(tree, cache)
                .into_iter()
                .map(Option::unwrap_or_default)
                .collect()
        })
        .unwrap_or_default()
}

/// `c:xVal` -> a real numeric series, only when every point is present
/// and parseable (see [`RawChartSeries::x_values`]'s own doc comment for
/// the all-or-nothing rule and its real-fixture rationale). Same
/// `c:numRef/c:numCache` **or** `c:numLit` choice as [`value_child_dense`].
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
/// [`value_child_dense`]'s own doc comment cites — that file's every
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

/// Does any direct `plot_area` child named `axis_tag` (`b"valAx"` or
/// `b"catAx"`) author a direct `c:majorGridlines` child.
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
    use xenon_layout::color::ColorTransformOp;
    use xenon_xml::emit::Anchor;
    use xenon_xml::guard::XmlLimits;

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    // --------------------------------------------------- chart rel id scan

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

    /// A `c:title/c:tx/c:rich` with real run text overrides the caller's
    /// own single-series-name auto-title fallback.
    #[test]
    fn parse_chart_space_reads_an_explicit_title() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Quarterly </a:t></a:r><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.explicit_title.as_deref(), Some("Quarterly Sales"));
        assert!(!chart.auto_title_deleted);
    }

    #[test]
    fn parse_chart_space_reads_auto_title_deleted() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.explicit_title, None);
        assert!(chart.auto_title_deleted);
    }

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

    #[test]
    fn parse_chart_space_reads_radar_style_filled() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:radarChart><c:radarStyle val="filled"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:radarChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert!(chart.radar_filled);
    }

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

    #[test]
    fn parse_chart_space_none_with_a_recognized_type_but_zero_series() {
        let xml = br#"<c:chartSpace><c:chart><c:plotArea><c:barChart><c:barDir val="col"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        assert_eq!(
            parse_chart_space(&RawTree::parse(xml, &XmlLimits::default()).unwrap()),
            None
        );
    }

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
    #[test]
    fn parse_chart_space_reads_scatter_xval_as_inline_literal() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:scatterChart><c:ser><c:idx val="0"/><c:order val="0"/><c:xVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>2.5</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt></c:numLit></c:yVal></c:ser></c:scatterChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.series[0].x_values, Some(vec![1_500_000, 2_500_000]));
        assert_eq!(chart.series[0].values, vec![10_000_000, 20_000_000]);
    }

    #[test]
    fn format_value_micros_trims_trailing_zeros_and_handles_whole_numbers() {
        assert_eq!(format_value_micros(8_200_000), "8.2");
        assert_eq!(format_value_micros(4_000_000), "4");
        assert_eq!(format_value_micros(-1_500_000), "-1.5");
        assert_eq!(format_value_micros(0), "0");
    }

    // ----------------------------------------------- chart-area background

    /// Byte-for-byte `Test_Examples/pptx/poi_chart-texture-bg.pptx`'s own
    /// `c:chartSpace/c:spPr`: `a:blipFill/a:tile` (a repeating texture,
    /// `r:embed="rId3"`, `sx`/`sy` 100%, `tx`/`ty` 0) plus an `a:ln`
    /// border (`w="28575"`, `accent1` scheme color with a `75%` `a:lumMod`
    /// transform).
    #[test]
    fn parse_chart_space_reads_chart_space_blip_fill_tile_and_border() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Category 1</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>4.3</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:blipFill><a:blip r:embed="rId3"/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill><a:ln w="28575"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst/></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("real fixture shape must parse");
        let bg = chart.chart_space_bg.expect("c:spPr authors both a fill and a line");
        assert_eq!(
            bg.fill,
            Some(ChartAreaFillKind::Blip {
                r_id: "rId3".to_string(),
                tile: Some(BgTileInfo {
                    sx_pct1000: 100_000,
                    sy_pct1000: 100_000,
                    tx_emu: 0,
                    ty_emu: 0,
                }),
            })
        );
        let line = bg.line.expect("a:ln is authored");
        assert_eq!(line.width_emu, 28_575);
        assert_eq!(line.color.base, FillColorRef::Scheme("accent1".to_string()));
        assert_eq!(line.color.transforms, vec![ColorTransformOp::LumMod(75_000)]);
        // No `c:plotArea/c:spPr` at all in this trimmed snippet.
        assert_eq!(chart.plot_area_bg, None);
    }

    /// A plain `a:solidFill` chart-area background (no `a:ln`) —
    /// [`ChartAreaFillKind::Solid`]'s own direct-color-reference case,
    /// distinct from the blip/tile case just above.
    #[test]
    fn parse_chart_space_reads_plot_area_solid_fill_with_no_line() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></c:spPr><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        let bg = chart.plot_area_bg.expect("c:plotArea/c:spPr authors a solidFill");
        assert_eq!(
            bg.fill,
            Some(ChartAreaFillKind::Solid(FillRef {
                base: FillColorRef::Srgb(crate::theme::Rgb {
                    r: 0xFF,
                    g: 0x00,
                    b: 0x00
                }),
                transforms: vec![],
            }))
        );
        assert_eq!(bg.line, None);
        assert_eq!(chart.chart_space_bg, None);
    }

    /// `a:noFill` and an absent `c:spPr` both resolve `None` — an explicit
    /// "no fill" declaration is not distinguished from "nothing authored
    /// at all" (module scope note on [`ChartAreaFill`]), since the caller
    /// paints nothing for either.
    #[test]
    fn parse_chart_space_none_for_nofill_and_absent_sppr() {
        let no_fill_xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr></c:chartSpace>"#;
        let tree = RawTree::parse(no_fill_xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.chart_space_bg, None);

        let no_sppr_xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(no_sppr_xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.chart_space_bg, None);
        assert_eq!(chart.plot_area_bg, None);
    }

    /// [`load_chart`] stamps [`RawChart::chart_part_name`] onto whatever
    /// [`parse_chart_space`] returns — a direct [`parse_chart_space`] call
    /// (every other test in this module) leaves it empty, the documented
    /// "never matches a real rel-graph edge" default.
    #[test]
    fn parse_chart_space_leaves_chart_part_name_empty() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>A</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let chart = parse_chart_space(&tree).expect("parses");
        assert_eq!(chart.chart_part_name, "");
    }
}
