//! DrawingML tables (`p:graphicFrame/a:graphic/a:graphicData/a:tbl`) —
//! the first slice that actually puts one on the canvas.
//!
//! # The gap this closes
//!
//! [`crate::shape_kind::slide_unpaintable_ids`] classifies **every**
//! `p:graphicFrame` as "must never receive a painted fill or stroke", for
//! the reason its own doc comment gives: `CT_GraphicalObjectFrame` has no
//! `p:spPr` at all, so there is no fill/line property the *frame itself*
//! could ever carry. [`crate::render::resolve_slide_render_inputs`] then
//! drops those ids from the scene outright. That reasoning is exactly
//! right about the frame — and exactly wrong about a table's **contents**:
//! `a:tbl`'s own paint comes from `a:tc/a:tcPr` (per-cell fill and border
//! lines) and `a:tc/a:txBody` (per-cell text), none of which lives in a
//! `p:spPr` and none of which the frame-level filter can see. The measured
//! consequence, before this module: a slide whose only content is a table
//! rendered as a completely blank canvas.
//!
//! # The shape of the fix
//!
//! Rather than teach `xenon-raster` a new "table" node kind (a whole new
//! paint parameter threaded through every one of `crate::render`'s
//! already-long entry-point signatures), this module **expands each table
//! into synthetic per-cell rectangles** expressed entirely in the paint
//! vocabulary the pipeline already has: one [`ResolvedShape`] per cell,
//! plus that cell's own `fills`/`text_runs`/`run_styles`/`text_insets`
//! entries, keyed by a derived per-cell [`ObjectId`], and one further
//! filled-rectangle shape per painted grid rule.
//! `crate::render::resolve_slide_scene_with_theme` appends them to the
//! vectors it already builds, so **every** downstream step —
//! `build_glyph_runs`' wrapping/inset/alignment pass, the raster layer's
//! `paint_scene` fill/stroke/glyph loop, the PDF path, all of it — paints
//! table cells with zero changes of its own. The frame itself stays
//! classified unpaintable and stays filtered out, unchanged: a cell is
//! not the frame, it is a new node beside it.
//!
//! This is the same "narrow exception beside the blanket rule, expressed
//! in the existing vocabulary" posture [`crate::shape_kind::slide_ole_object_ids`]
//! already established for SPEC-17's OLE placeholder, one step further:
//! that one kept the *frame* in the scene and routed it to a dedicated
//! raster paint step; this one leaves the frame filtered and adds real
//! child geometry instead, because a table's paint is genuinely per-cell,
//! not per-frame.
//!
//! # Table semantics this module now resolves
//!
//! The first slice of this module rendered every cell with the built-in
//! "No Style, Table Grid" look and one collapsed border. This pass closes
//! the five semantic gaps that slice disclosed:
//!
//! 1. **Table styles.** `a:tblPr@tableStyleId` is dereferenced through
//!    [`crate::table_style`] (a real reader for the `a:tblStyleLst` part,
//!    `ppt/tableStyles.xml`): whole-table fill/border/text, `@firstRow`/
//!    `@lastRow`/`@firstCol`/`@lastCol` emphasis, `@bandRow`/`@bandCol`
//!    banding, and the four corner-cell parts. A table naming **no** style
//!    keeps the built-in table-grid default byte-for-byte
//!    ([`table_default_border`]), which is what a real PowerPoint export
//!    of this repo's own `gslides_004_table_heavy_3sl.pptx` shows.
//! 2. **Per-side borders.** `a:lnL`/`a:lnR`/`a:lnT`/`a:lnB` each resolve
//!    independently ([`cell_borders`]) — a cell authoring only a bottom
//!    rule gets a rule only along its bottom.
//! 3. **Vertical anchor.** `a:tcPr@anchor` (`ctr`/`b`) shifts the cell's
//!    own resolved top inset by the measured leftover height
//!    ([`anchor_extra_top_emu`]), validated against a real PowerPoint
//!    export to the pixel.
//! 4. **Row growth.** `a:tr@h` is honored as PowerPoint honors it — a
//!    *minimum*. A row whose tallest cell needs more than its authored
//!    height grows, pushing every later row down ([`grown_row_heights`]).
//! 5. **Colour transforms.** Every colour this module resolves (cell fill,
//!    border, run colour, and every colour a table style supplies) runs
//!    through the engine's own LR-A2 transform chain, so `a:tint`/
//!    `a:shade`/`a:lumMod`/`a:alpha` all apply.
//!
//! # Scope — what this module still does NOT do
//!
//! Deliberately narrow, and each of these is a real, visible gap, not a
//! rounding error:
//!
//! - **Cell fill is `a:solidFill`, `a:noFill` and *linear* `a:gradFill`.**
//!   `a:blipFill`/`a:pattFill`/`a:grpFill`, and a `a:gradFill` whose
//!   geometry is `a:path` (radial/rectangular/shape) rather than `a:lin`,
//!   all resolve to "no fill" — the same "absent = no paint, never a
//!   fabricated default" posture
//!   [`crate::render::SlideSceneWithFills::fills`] already takes, never an
//!   averaged-out solid stand-in. A table *style*'s own
//!   `a:tcStyle/a:fill` resolves solid and `a:noFill` only (no built-in
//!   PowerPoint table style authors anything else there).
//! - **Diagonals are not read.** `a:lnTlToBr`/`a:lnBlToTr` (`a:tcPr`) and
//!   `a:tl2br`/`a:tr2bl` (a table style's own `a:tcBdr`) contribute
//!   nothing: this module's whole paint vocabulary is axis-aligned filled
//!   rectangles, and a diagonal rule is the one table rule that cannot be
//!   expressed as one.
//! - **Row growth measures the cell text this engine will paint, with the
//!   font it will paint it in** (bundled Carlito, one line advance per
//!   wrapped line — [`line_advance_emu`]), at PowerPoint's own wrap width
//!   (the cell box minus its left/right margins). Two disclosed
//!   consequences: a deck whose real font is metrically different from
//!   Carlito grows by Carlito's metric (measured against a real PowerPoint
//!   export of this project's own styled fixture: 0.4px on a one-line row,
//!   1.8px on a four-line one); and the engine's own paint-time wrap
//!   (`crate::render::wrap_single_run_paragraph`) currently measures
//!   against the **full** shape width, not the inset-reduced one, so a
//!   cell near its wrap boundary can paint fewer lines than the row was
//!   grown for. That wrap-width question is engine-wide, not table-
//!   specific, and is deliberately not changed from here.
//! - **Multi-size paragraphs measure at their first run's size**, the same
//!   "reference size" simplification `crate::render::build_glyph_runs`
//!   already makes for `a:spcBef`/`a:spcAft`/`a:lnSpc`.
//! - **Cell text is `a:r` only.** `a:fld` (slide-number/date fields) and
//!   `a:br` contribute nothing; `a:pPr@algn` and every list/bullet
//!   property are not read (cell text is always left-aligned, unbulleted).
//!   Run properties come from `a:rPr` (`@sz`/`@b`/`@i` and a direct
//!   `a:solidFill`) first and the table style's own `a:tcTxStyle` second;
//!   there is no `a:lstStyle`/`a:tblPr` defRPr chain, and no typeface
//!   resolution at all.
//! - **Merged cells are skipped, not spanned-over.** `@gridSpan`/`@rowSpan`
//!   *are* honored (the spanning cell gets the full merged box), and the
//!   continuation cells `@hMerge`/`@vMerge` mark are correctly not painted
//!   — but a malformed span that runs off the end of the grid is clamped,
//!   never trusted (REL-REQ-5), and a `@rowSpan > 1` cell's own text never
//!   contributes to row growth (its content is not any one row's to grow
//!   for).
//! - **A shared interior edge is emitted exactly once**
//!   ([`RuleAccumulator`]), because two coincident rectangles stopped
//!   being harmless the moment thin shapes started rasterizing at true
//!   sub-pixel coverage: two 50%-covered black quads composite
//!   source-over to 75%. Where two adjacent cells *disagree* about that
//!   edge's colour, the later (lower/right) one wins — which is exactly
//!   what the previous paint-both-in-order behaviour produced, so the
//!   collapse changes how many rectangles exist, never which colour lands.
//!   Two rules at the same edge but different **widths** (a style's 3pt
//!   header underline against the next row's own 1pt inside rule) are
//!   different rectangles and both still paint, wider one first.
//!   PowerPoint's own tie-break for genuinely conflicting colours is not
//!   documented in ECMA and was not reverse-engineered here.
//!
//! # Reading strategy
//!
//! `a:tbl` is not in `xenon-model`'s P0 typed subset — a `p:graphicFrame`
//! keeps its whole `a:graphic` subtree bag-preserved
//! ([`xenon_model::tree::GraphicFrame::unknown`]) — so this module reads
//! the slide part's own already-parsed [`RawTree`] directly, navigating
//! from the frame's own [`xenon_model::tree::GraphicFrame::at`] node
//! index. Same posture as [`crate::theme`]'s own raw-XML readers, and the
//! same "a future typed read path retires this half" scope note.

use std::collections::BTreeMap;

use xenon_layout::color::{ResolvedColor, ResolvedGradientStop};
use xenon_layout::fill::{greedy_fill_lines, measure_segmentation};
use xenon_layout::math::round_emu;
use xenon_layout::scene::{ResolvedScene, ResolvedShape};
use xenon_layout::segment::segment_text;
use xenon_layout::shape::{RustybuzzShaper, ShapedGlyphEmu, Shaper};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{GraphicFrame, ShapeNode, ShapeTree};
use xenon_raster::backend::TextDecoration;
use xenon_raster::glyph::font_summary;
use xenon_xml::rawtree::{RawKind, RawTree};
use xenon_xml::text::{attr_value, element_text};

use crate::fonts::{FontFamily, CARLITO_REGULAR};
use crate::table_style::{
    direct_color_child, read_fill_choice, read_line, CellBorder, TableCellPos, TableCellStyle,
    TableStyle, TableStyleList,
};
use crate::text::{
    ResolvedRunStyle, ResolvedTextRun, TextInsets, DEFAULT_SZ_CENTIPT, DEFAULT_TEXT_COLOR,
};
use crate::theme::{resolve_scheme_color_name, ClrMap, ColorScheme, ResolvedGradient};

/// ECMA-376's own registered `a:graphicData@uri` for a DrawingML table —
/// the one `p:graphicFrame` sub-kind this module expands. Recognized
/// purely from the already-mined [`xenon_model::tree::GraphicRef::uri`]
/// string, exactly as [`crate::shape_kind::OLE_OBJECT_GRAPHIC_DATA_URI`]
/// is for its own sub-kind; a frame naming any other URI (chart, SmartArt,
/// an unrecognized extension) keeps today's "resolved geometry, never
/// painted" behavior completely unchanged.
pub const TABLE_GRAPHIC_DATA_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

/// ECMA-376's own default cell margins (`a:tcPr@marL`/`@marR`/`@marT`/
/// `@marB` when absent): 0.1 inch left/right, 0.05 inch top/bottom. Note
/// these are the *table cell* defaults, numerically identical to
/// [`crate::text::DEFAULT_INSET_L_EMU`]'s `a:bodyPr` family but a
/// different ECMA attribute set on a different element — spelled out here
/// rather than aliased so a future divergence in either default cannot
/// silently move the other.
const DEFAULT_CELL_MAR_L_EMU: i64 = 91_440;
/// See [`DEFAULT_CELL_MAR_L_EMU`].
const DEFAULT_CELL_MAR_R_EMU: i64 = 91_440;
/// See [`DEFAULT_CELL_MAR_L_EMU`].
const DEFAULT_CELL_MAR_T_EMU: i64 = 45_720;
/// See [`DEFAULT_CELL_MAR_L_EMU`].
const DEFAULT_CELL_MAR_B_EMU: i64 = 45_720;

/// The built-in "No Style, Table Grid" border width — ECMA's own hairline
/// rule value (`a:ln@w` absent/0), which
/// [`xenon_layout::math::EMU_PER_PX_AT_SCALE_1`] happens to equal because
/// a hairline *is* one device pixel at scale 1. Named here so the
/// table-grid default reads as a deliberate choice rather than a
/// coincidence of units, and measured against a real PowerPoint export:
/// the reference render of `gslides_004_table_heavy_3sl.pptx` slide1 puts
/// exactly 50%-coverage pixel pairs either side of each authored
/// column boundary — a 1.0px stroke, not the 1.333px a literal 1pt
/// (12700 EMU) border would produce.
pub(crate) const TABLE_GRID_HAIRLINE_EMU: i64 = 9_525;

/// The scheme slot the built-in table-grid border resolves through
/// (`a:schemeClr val="tx1"`), falling back to
/// [`crate::text::DEFAULT_TEXT_COLOR`]'s opaque black when the deck has no
/// resolvable clrMap/theme — same best-effort degrade as every other
/// theme-backed resolver in this crate.
const TABLE_GRID_BORDER_SLOT: &str = "tx1";

/// A cap on how many synthetic shapes one slide's tables may expand into
/// (cells *and* grid rules together — a painted cell contributes up to
/// five), so a pathological deck (a claimed grid of millions of cells)
/// cannot turn into an unbounded scene allocation. REL-REQ-5 / SEC-REQ-1
/// posture: truncate deterministically at a documented ceiling, never
/// panic and never attempt the allocation. Real decks are orders of
/// magnitude under this — a 20x10 table is 200 cells, 1200 shapes.
const MAX_TABLE_SHAPES_PER_SLIDE: usize = 20_000;

/// A ceiling on how far one row may grow past its authored `a:tr@h`
/// (100 inches — over ten slide-heights). REL-REQ-5: a cell holding a
/// megabyte of text in a one-EMU-wide column would otherwise compute a
/// row height that overflows every downstream EMU multiply; clamping the
/// *growth* deterministically keeps a pathological deck rendering (badly,
/// visibly truncated) rather than failing or hanging.
const MAX_ROW_GROWTH_EMU: i64 = 91_440_000;

/// Everything one slide's tables contribute to the render inputs, in the
/// exact per-vector shapes [`crate::render::SlideSceneWithFills`] already
/// carries — so its caller's job is a set of `extend` calls, nothing more.
///
/// Every [`ObjectId`] appearing anywhere in here is a **synthetic** id
/// ([`cell_object_id`]/[`rule_object_id`]), never the owning
/// `p:graphicFrame`'s own id: the frame stays classified unpaintable and
/// stays filtered out of the scene, exactly as before this module existed
/// (see the module doc comment for why that distinction is the whole
/// design).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlideTablePaint {
    /// Every synthetic [`ResolvedShape`] this slide's tables produce,
    /// already in the owning frame's own transform (so a table inside a
    /// rotated or nested group lands correctly with no extra work), **in
    /// paint order**: per table, all of its painted cells in row-major
    /// document order first, then all of its grid rules. Cells before
    /// rules so a cell fill can never cover the rule along its own edge —
    /// the same order PowerPoint paints a table in (fills, then borders).
    pub shapes: Vec<ResolvedShape>,
    /// `(shape id, resolved fill)` for every entry of [`Self::shapes`]
    /// that paints anything: a cell whose own `a:tcPr` fill or table style
    /// resolved a concrete color, and **every** grid rule (a rule *is* a
    /// solid-filled one-pixel-thick rectangle — see [`push_cell_rules`]
    /// for why a fill, not a stroke, is the right primitive here).
    /// Genuinely partial over cells: a cell absent here paints no fill at
    /// all.
    pub fills: Vec<(ObjectId, ResolvedColor)>,
    /// Every cell's own already-shaped text runs, in the same
    /// `(shape_id, paragraph_index, run_index)` document order
    /// [`crate::text::resolve_slide_text_runs`] produces for ordinary
    /// shapes — `crate::render::build_glyph_runs` consumes these
    /// identically, with no table-specific branch of its own.
    pub text_runs: Vec<ResolvedTextRun>,
    /// [`Self::text_runs`]' own 1:1 style sibling, same triple key.
    pub run_styles: Vec<ResolvedRunStyle>,
    /// `(cell id, resolved cell margins as [`TextInsets`])` for every
    /// painted cell — `a:tcPr@marL`/`@marR`/`@marT`/`@marB`, each already
    /// defaulted to its ECMA value, and with `a:tcPr@anchor`'s own
    /// vertical-centering offset already folded into `t`
    /// ([`anchor_extra_top_emu`]).
    pub text_insets: Vec<(ObjectId, TextInsets)>,
    /// `(cell id, resolved linear gradient)` for every cell whose own
    /// `a:tcPr/a:gradFill` resolved ([`cell_gradient`]) — the same table
    /// `crate::theme::resolve_slide_gradient_fills_with_chain` produces
    /// for ordinary shapes, so `crate::render` densifies and threads it
    /// through the identical path. **Disjoint from [`Self::fills`]**: a
    /// cell appearing here never also appears there (ECMA's
    /// `EG_FillProperties` is a choice group, so a cell has one fill or
    /// the other, never both), which keeps the raster layer's own
    /// documented "if a shape is in both, gradients wins" tie-break out of
    /// play entirely.
    pub gradients: Vec<(ObjectId, ResolvedGradient)>,
}

/// The bundled font's own metrics, read once per
/// [`resolve_slide_tables`] call rather than once per run/measure: its
/// `unitsPerEm` (for [`xenon_layout::shape::ShapedGlyph::to_emu`]) and its
/// line advance as Pct1000 of the em (for row growth and vertical
/// anchoring).
#[derive(Debug, Clone, Copy)]
struct CellFontMetrics {
    /// `head.unitsPerEm`; `0` for bytes that fail to parse, which
    /// [`ShapedGlyph::to_emu`] itself already handles without panicking.
    upem: u16,
    /// `(OS/2.usWinAscent + OS/2.usWinDescent) / unitsPerEm` as Pct1000
    /// (100_000 = exactly one em). The Windows-rasterizer metric family —
    /// the same one [`crate::text::shape_line_top_offset_emu`] already
    /// picked, by measurement, for the *first baseline* — and for the
    /// bundled Carlito it is `122_070`, i.e. the familiar 1.22em Calibri-
    /// metric line advance. Falls back to exactly one em (`100_000`) for
    /// unparseable bytes, which reproduces the raster layer's own flat
    /// one-em line stacking.
    line_pct1000: i64,
}

/// Expand every DrawingML table on this slide into paintable per-cell
/// geometry, fills, borders and text.
///
/// `tree` is the slide's own lifted [`ShapeTree`] (walked for
/// `p:graphicFrame` nodes, descending into groups); `raw` is that same
/// part's already-parsed [`RawTree`] (the only place `a:tbl`'s own bytes
/// live — see the module doc comment); `scene` supplies each frame's own
/// already-resolved transform and box; `part_name` seeds the B.4-shaped
/// per-cell identity derivation; `clr_map`/`scheme` resolve
/// `a:schemeClr` references in cell fills, borders and run colors;
/// `styles` is the deck's own already-parsed table-style part
/// ([`crate::table_style::resolve_table_styles`]), `None` for the very
/// common case of a deck that has none.
///
/// Returns an empty [`SlideTablePaint`] — never an error — when the slide
/// has no tables, when a table's `a:tblGrid` is missing or empty, or when
/// any individual read fails: this is a best-effort resolver in the same
/// mold as every other one in this crate, and a malformed table must
/// degrade to "that table paints nothing extra", never to a failed render
/// of the whole slide (REL-REQ-5).
#[must_use]
pub fn resolve_slide_tables(
    tree: &ShapeTree,
    raw: &RawTree,
    scene: &ResolvedScene,
    part_name: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    styles: Option<&TableStyleList>,
) -> SlideTablePaint {
    let mut out = SlideTablePaint::default();
    // The bundled font never varies within a call (Carlito, this crate's
    // own narrow-slice posture -- same as `resolve_slide_text_runs_inner`),
    // so its metrics are read once up front rather than once per run.
    let (upem, _glyph_count) = font_summary(CARLITO_REGULAR).unwrap_or((0, 0));
    let metrics = CellFontMetrics {
        upem,
        line_pct1000: line_advance_ratio_pct1000(CARLITO_REGULAR).unwrap_or(100_000),
    };
    let ctx = TableCtx {
        raw,
        scene,
        part_name,
        clr_map,
        scheme,
        styles,
        metrics,
    };
    collect_tables(&tree.shapes, &ctx, &mut out);
    out
}

/// The invariant half of one [`resolve_slide_tables`] call, bundled so the
/// recursive walk and the per-frame expansion below each take one context
/// argument instead of seven — the same "one context struct, not a
/// too-many-arguments lint suppression" shape `crate::render`'s own
/// resolution helpers use.
struct TableCtx<'a> {
    raw: &'a RawTree,
    scene: &'a ResolvedScene,
    part_name: &'a str,
    clr_map: &'a ClrMap,
    scheme: &'a ColorScheme,
    styles: Option<&'a TableStyleList>,
    metrics: CellFontMetrics,
}

fn collect_tables(nodes: &[ShapeNode], ctx: &TableCtx<'_>, out: &mut SlideTablePaint) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                if gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == TABLE_GRAPHIC_DATA_URI)
                {
                    expand_table_frame(gf, ctx, out);
                }
            }
            ShapeNode::Group(g) => collect_tables(&g.children, ctx, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// `a:tblPr`'s own six emphasis/banding switches, read as ECMA
/// `xsd:boolean` with an all-`false` default (`a:tblPr` absent entirely, or
/// present with none of them).
#[derive(Debug, Clone, Copy, Default)]
struct TableFlags {
    first_row: bool,
    last_row: bool,
    first_col: bool,
    last_col: bool,
    band_row: bool,
    band_col: bool,
}

/// One frame's expansion. Every early return here is a "this table
/// contributes nothing" degrade, never an error the caller has to handle.
fn expand_table_frame(gf: &GraphicFrame, ctx: &TableCtx<'_>, out: &mut SlideTablePaint) {
    let raw = ctx.raw;
    // The frame's own already-resolved geometry: its composed transform
    // (every ancestor group's remap/rotation already folded in) and the
    // local-frame box that transform expects as input. Reusing the scene
    // entry rather than re-reading `gf.xfrm` is what makes a table inside
    // a rotated/nested group land correctly for free.
    let Some(frame) = ctx.scene.shapes.iter().find(|s| s.id == gf.id) else {
        return;
    };
    let Some(tbl) = find_table_node(raw, gf.at.node) else {
        return;
    };

    let col_w = grid_col_widths(raw, tbl);
    if col_w.is_empty() {
        return;
    }
    let rows = table_rows(raw, tbl);
    if rows.is_empty() {
        return;
    }

    let tbl_pr = first_child_named(raw, tbl, b"tblPr");
    let flags = table_flags(raw, tbl_pr);
    // `a:tblPr/a:tableStyleId`'s own text content, dereferenced against
    // the deck's table-style part. A table naming no style, a deck with no
    // such part, or an id no style in it declares all resolve `None` --
    // and `None` is exactly the pre-table-styles behavior: the built-in
    // "No Style, Table Grid" default below.
    let style: Option<&TableStyle> = tbl_pr
        .and_then(|n| first_child_named(raw, n, b"tableStyleId"))
        .and_then(|n| element_text(raw, n).ok())
        .and_then(|id| ctx.styles.and_then(|list| list.style(id.trim())));

    // Row heights *after* growth (PowerPoint reads `a:tr@h` as a minimum,
    // this module's own scope note has the full account), then the running
    // top edge of each row relative to the frame's own local origin --
    // prefix sums, integer EMU throughout (ARCH's integer-EMU rule;
    // `round_emu` is the one rounding site and the only rounding in this
    // whole function happens inside `line_advance_emu`).
    let row_h = grown_row_heights(raw, &rows, &col_w, ctx.metrics);
    let mut row_top = Vec::with_capacity(rows.len() + 1);
    let mut acc: i64 = 0;
    for &h in &row_h {
        row_top.push(acc);
        acc = acc.saturating_add(h);
    }
    row_top.push(acc);
    let mut col_left = Vec::with_capacity(col_w.len() + 1);
    let mut acc: i64 = 0;
    for &w in &col_w {
        col_left.push(acc);
        acc = acc.saturating_add(w);
    }
    col_left.push(acc);

    let frame_key = ObjectId::shape_key(ctx.part_name, gf.cnvpr_id);
    let default_border = CellBorder {
        color: table_default_border(ctx.clr_map, ctx.scheme),
        width_emu: TABLE_GRID_HAIRLINE_EMU,
    };
    // Rules are accumulated separately and appended after every cell of
    // *this* table, so a later cell's own fill can never cover an earlier
    // cell's rule (see `SlideTablePaint::shapes`' own doc comment) -- and
    // de-duplicated by geometry as they go, see `RuleAccumulator`.
    let mut rules = RuleAccumulator::default();

    for (r, &(_, tr)) in rows.iter().enumerate() {
        let mut col = 0usize;
        for tc in children_named(raw, tr, b"tc") {
            if col >= col_w.len() {
                break;
            }
            let grid_span = usize::try_from(attr_u32(raw, tc, b"gridSpan").unwrap_or(1))
                .unwrap_or(1)
                .max(1);
            let row_span = usize::try_from(attr_u32(raw, tc, b"rowSpan").unwrap_or(1))
                .unwrap_or(1)
                .max(1);
            // A continuation cell of an existing horizontal/vertical merge
            // carries no paint of its own -- the spanning cell already
            // covers this box. It still consumes its grid column, so the
            // columns after it stay aligned.
            let merged = attr_bool(raw, tc, b"hMerge") || attr_bool(raw, tc, b"vMerge");
            if merged {
                col += 1;
                continue;
            }
            if out.shapes.len() + rules.len() + 5 > MAX_TABLE_SHAPES_PER_SLIDE {
                break;
            }
            // Clamped, never trusted: a `@gridSpan`/`@rowSpan` running off
            // the end of the authored grid resolves to "as far as the grid
            // actually goes" rather than indexing past it.
            let col_end = (col + grid_span).min(col_w.len());
            let row_end = (r + row_span).min(rows.len());
            let x = col_left[col];
            let y = row_top[r];
            let w = col_left[col_end].saturating_sub(x);
            let h = row_top[row_end].saturating_sub(y);
            let pos = TableCellPos {
                row: r,
                col,
                row_end,
                col_end,
                rows: rows.len(),
                cols: col_w.len(),
                first_row: flags.first_row,
                last_row: flags.last_row,
                first_col: flags.first_col,
                last_col: flags.last_col,
                band_row: flags.band_row,
                band_col: flags.band_col,
            };
            col = col_end.max(col + 1);
            if w <= 0 || h <= 0 {
                continue;
            }

            let cell_style = style.map(|s| s.cell_style(&pos)).unwrap_or_default();
            let id = cell_object_id(&frame_key, r, col_end.saturating_sub(1));
            out.shapes.push(cell_shape(id, frame, x, y, w, h));

            let tc_pr = first_child_named(raw, tc, b"tcPr");
            let mut insets = cell_insets(raw, tc_pr);
            insets.t = insets.t.saturating_add(anchor_extra_top_emu(
                anchor_of(raw, tc_pr),
                h,
                insets,
                cell_text_height_emu(raw, tc, w, insets, ctx.metrics),
            ));
            out.text_insets.push((id, insets));

            match cell_gradient(raw, tc_pr, ctx) {
                Some(grad) => out.gradients.push((id, grad)),
                None => {
                    if let Some(fill) = cell_fill(raw, tc_pr, &cell_style, ctx) {
                        out.fills.push((id, fill));
                    }
                }
            }
            push_cell_rules(
                &frame_key,
                frame,
                (r, col_end.saturating_sub(1)),
                (x, y, w, h),
                cell_borders(raw, tc_pr, &cell_style, style.is_some(), default_border, ctx),
                &mut rules,
            );
            collect_cell_text(raw, tc, id, &cell_style, ctx, out);
        }
    }
    out.shapes.append(&mut rules.shapes);
    out.fills.append(&mut rules.fills);
}

/// One table's grid rules, **de-duplicated by geometry** as they are
/// pushed.
///
/// # The bug this exists to prevent
///
/// Every cell emits the rule along each of its own four edges, so the
/// interior rule between two adjacent cells is authored twice at
/// byte-identical coordinates (the left cell's `r` rule and the right
/// cell's `l` rule; the upper cell's `b` and the lower cell's `t`). While
/// a one-pixel rule was rasterized as one *fully* opaque device column
/// that was harmless — painting an opaque quad twice is idempotent, and
/// [`push_cell_rules`]' own doc comment relied on exactly that.
///
/// It stops being harmless the moment a sub-pixel-accurate rasterizer
/// paints a 1px-wide rule as **two 50%-coverage columns**: two coincident
/// 50% black quads composite source-over to 75%, so the engine paints
/// `(64,64,64)` where PowerPoint paints `(127,127,127)`. Measured
/// directly against this project's own PowerPoint-exported styled fixture
/// — the shared edge between two cells that *both* author a black 1pt
/// rule comes back from PowerPoint as exactly two rows of `(127,127,127)`,
/// i.e. one hairline split 50/50, never a doubled one.
///
/// # The rule
///
/// One rectangle per distinct `(local_off, local_ext)`. When a later cell
/// re-emits an edge an earlier one already claimed, its **colour replaces**
/// the existing entry's rather than being dropped: that keeps the painted
/// result identical to the pre-de-duplication "both painted, later one
/// last, later one wins" behaviour for the rare case where two cells
/// disagree about a shared edge's colour, while emitting the one
/// rectangle PowerPoint itself does. The retained entry keeps the *first*
/// claimant's [`ObjectId`] (ids here are synthetic and carry no meaning
/// beyond being distinct and stable).
///
/// Keyed with a [`BTreeMap`], not a hash map: ARCH-REQ-18's
/// `disallowed-types` bans `std::collections::HashMap` workspace-wide for
/// the determinism reason `xenon_model::index`'s own doc comment records.
#[derive(Debug, Default)]
struct RuleAccumulator {
    shapes: Vec<ResolvedShape>,
    fills: Vec<(ObjectId, ResolvedColor)>,
    /// `(off_x, off_y, ext_w, ext_h)` -> its index in
    /// [`Self::shapes`]/[`Self::fills`]. The transform is not part of the
    /// key: one accumulator only ever holds one table's rules, and every
    /// rule of one table shares that table's frame transform.
    at: BTreeMap<(i64, i64, i64, i64), usize>,
}

impl RuleAccumulator {
    /// How many distinct rectangles this table has produced so far — what
    /// the [`MAX_TABLE_SHAPES_PER_SLIDE`] ceiling counts.
    fn len(&self) -> usize {
        self.shapes.len()
    }

    fn push(&mut self, shape: ResolvedShape, color: ResolvedColor) {
        let key = (
            shape.local_off.0,
            shape.local_off.1,
            shape.local_ext.0,
            shape.local_ext.1,
        );
        match self.at.get(&key) {
            Some(&i) => {
                if let Some(entry) = self.fills.get_mut(i) {
                    entry.1 = color;
                }
            }
            None => {
                self.at.insert(key, self.shapes.len());
                self.fills.push((shape.id, color));
                self.shapes.push(shape);
            }
        }
    }
}

/// `a:tblPr`'s own six switches.
fn table_flags(raw: &RawTree, tbl_pr: Option<usize>) -> TableFlags {
    let read = |name: &[u8]| tbl_pr.is_some_and(|n| attr_bool(raw, n, name));
    TableFlags {
        first_row: read(b"firstRow"),
        last_row: read(b"lastRow"),
        first_col: read(b"firstCol"),
        last_col: read(b"lastCol"),
        band_row: read(b"bandRow"),
        band_col: read(b"bandCol"),
    }
}

/// Every row's own painted height: `max(a:tr@h, what its tallest cell's
/// own text actually needs)`.
///
/// PowerPoint treats `a:tr@h` as a **minimum**, not a size — a row whose
/// text overflows grows and pushes every later row down, which is why the
/// first slice's "use `@h` verbatim" produced text overlapping the row
/// below. Measured against a real PowerPoint export of this project's own
/// styled fixture (three rows authored at 24pt each, one holding four
/// wrapped lines): PowerPoint rendered 28.9pt / 93.8pt / 28.5pt.
///
/// Only cells that occupy exactly one row (`@rowSpan` absent or `1`, and
/// not a `@vMerge` continuation) contribute: a cell spanning three rows
/// has no single row whose height its content should force, and
/// distributing its overflow across the spanned rows is a genuinely
/// different (and much larger) algorithm than this slice implements.
///
/// The growth per row is clamped to [`MAX_ROW_GROWTH_EMU`] (REL-REQ-5).
fn grown_row_heights(
    raw: &RawTree,
    rows: &[(i64, usize)],
    col_w: &[i64],
    metrics: CellFontMetrics,
) -> Vec<i64> {
    let mut out = Vec::with_capacity(rows.len());
    for &(authored, tr) in rows {
        let mut needed = 0i64;
        let mut col = 0usize;
        for tc in children_named(raw, tr, b"tc") {
            if col >= col_w.len() {
                break;
            }
            let grid_span = usize::try_from(attr_u32(raw, tc, b"gridSpan").unwrap_or(1))
                .unwrap_or(1)
                .max(1);
            let col_end = (col + grid_span).min(col_w.len());
            let spans_rows = attr_u32(raw, tc, b"rowSpan").unwrap_or(1) > 1;
            let merged = attr_bool(raw, tc, b"hMerge") || attr_bool(raw, tc, b"vMerge");
            let w: i64 = col_w[col..col_end].iter().copied().sum();
            col = col_end.max(col + 1);
            if spans_rows || merged || w <= 0 {
                continue;
            }
            let tc_pr = first_child_named(raw, tc, b"tcPr");
            let insets = cell_insets(raw, tc_pr);
            let text = cell_text_height_emu(raw, tc, w, insets, metrics);
            if text <= 0 {
                continue;
            }
            needed = needed.max(
                insets
                    .t
                    .saturating_add(insets.b)
                    .saturating_add(text)
                    .min(authored.saturating_add(MAX_ROW_GROWTH_EMU)),
            );
        }
        out.push(authored.max(needed));
    }
    out
}

/// How tall one cell's own text is, in EMU: for each `a:p`, its wrapped
/// line count times that paragraph's own line advance.
///
/// The wrap width is PowerPoint's — the cell box minus its left and right
/// margins — and the line advance is the bundled font's own
/// ([`CellFontMetrics::line_pct1000`]); see this module's own scope note
/// for both disclosed consequences. A cell with no `a:txBody`, or one
/// whose every paragraph is empty, measures `0` (there is nothing to make
/// room for), never a fabricated one-line minimum.
fn cell_text_height_emu(
    raw: &RawTree,
    tc: usize,
    cell_w_emu: i64,
    insets: TextInsets,
    metrics: CellFontMetrics,
) -> i64 {
    let Some(tx_body) = first_child_named(raw, tc, b"txBody") else {
        return 0;
    };
    // A degenerate (zero or negative) content width would make every token
    // its own overflowing line; clamp to one EMU so the count stays the
    // token count rather than becoming meaningless.
    let wrap_w = cell_w_emu
        .saturating_sub(insets.l)
        .saturating_sub(insets.r)
        .max(1);
    let mut total = 0i64;
    for p in children_named(raw, tx_body, b"p") {
        let mut text = String::new();
        let mut sz_centipt = None;
        for r in children_named(raw, p, b"r") {
            if sz_centipt.is_none() {
                sz_centipt = run_sz_centipt(raw, r);
            }
            if let Some(t) = first_child_named(raw, r, b"t") {
                if let Ok(s) = element_text(raw, t) {
                    text.push_str(&s);
                }
            }
        }
        if text.is_empty() {
            continue;
        }
        let sz = sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT);
        let lines = i64::try_from(wrapped_line_count(&text, sz, wrap_w, metrics)).unwrap_or(1);
        total = total.saturating_add(lines.saturating_mul(line_advance_emu(sz, metrics)));
    }
    total
}

/// How many lines one paragraph's text occupies at `wrap_width_emu`,
/// using the **same** three-step itemize/measure/greedy-fill pipeline
/// `crate::render::wrap_single_run_paragraph` uses at paint time
/// ([`segment_text`] -> [`measure_segmentation`] -> [`greedy_fill_lines`]),
/// so a paragraph this counts as N lines is a paragraph the engine really
/// does break into N lines at that width. At least `1` for any non-empty
/// text.
fn wrapped_line_count(
    text: &str,
    sz_centipt: i32,
    wrap_width_emu: i64,
    metrics: CellFontMetrics,
) -> usize {
    let segmentation = segment_text(text, None);
    let tokens = measure_segmentation(text, &segmentation, |s| {
        measure_substring_emu(s, sz_centipt, metrics)
    });
    if tokens.is_empty() {
        return 1;
    }
    greedy_fill_lines(&tokens, wrap_width_emu).len().max(1)
}

/// One substring's own shaped advance, in EMU — the measure closure
/// [`wrapped_line_count`] hands [`measure_segmentation`]. `0` for text the
/// shaper rejects (REL-REQ-5: an unshapeable token contributes no width
/// rather than aborting the measure).
fn measure_substring_emu(s: &str, sz_centipt: i32, metrics: CellFontMetrics) -> i64 {
    RustybuzzShaper
        .shape(CARLITO_REGULAR, s)
        .map_or(0, |shaped| {
            shaped
                .glyphs
                .iter()
                .map(|g| {
                    g.to_emu(i64::from(sz_centipt), metrics.upem)
                        .x_advance
                })
                .fold(0i64, i64::saturating_add)
        })
}

/// One line's own vertical advance in EMU at `sz_centipt`
/// ([`CellFontMetrics::line_pct1000`] of the em).
fn line_advance_emu(sz_centipt: i32, metrics: CellFontMetrics) -> i64 {
    let sz_emu = i64::from(sz_centipt) * 127;
    round_emu(
        i128::from(sz_emu) * i128::from(metrics.line_pct1000),
        100_000,
    )
}

/// `(OS/2.usWinAscent + OS/2.usWinDescent) / head.unitsPerEm` as Pct1000 —
/// see [`CellFontMetrics::line_pct1000`]. `None` for bytes that fail to
/// parse or carry no `OS/2`/`head` table; callers fall back to exactly one
/// em, never panic (REL-REQ-5). The sibling of
/// `crate::text::win_ascent_ratio_pct1000`, deliberately reading the same
/// Windows-rasterizer metric family that function's own doc comment
/// records as the measured match for PowerPoint's first baseline.
fn line_advance_ratio_pct1000(font_bytes: &[u8]) -> Option<i64> {
    use skrifa::raw::TableProvider;
    let font = skrifa::FontRef::new(font_bytes).ok()?;
    let upem = i64::from(font.head().ok()?.units_per_em());
    if upem <= 0 {
        return None;
    }
    let os2 = font.os2().ok()?;
    let advance = i64::from(os2.us_win_ascent()) + i64::from(os2.us_win_descent());
    Some(round_emu(i128::from(advance) * 100_000, i128::from(upem)))
}

/// `a:tcPr@anchor`, narrowed to the three values that change where text
/// sits vertically. `just`/`dist` (which justify *between* lines rather
/// than move the block) and every unrecognized value read as
/// [`CellAnchor::Top`], ECMA's own `t` default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellAnchor {
    Top,
    Center,
    Bottom,
}

fn anchor_of(raw: &RawTree, tc_pr: Option<usize>) -> CellAnchor {
    match tc_pr
        .and_then(|n| attr_str(raw, n, b"anchor"))
        .as_deref()
        .map(str::trim)
    {
        Some("ctr") => CellAnchor::Center,
        Some("b") => CellAnchor::Bottom,
        _ => CellAnchor::Top,
    }
}

/// How much further down a cell's own top inset must start to honor
/// `a:tcPr@anchor`: nothing for `t`, half the leftover height for `ctr`,
/// all of it for `b`.
///
/// **Measured, not assumed.** A real PowerPoint export of this project's
/// own styled-table fixture (a 160px-tall row, 4.8px cell margins, one
/// line of 18pt text, the three cells anchored `t`/`ctr`/`b`) puts the
/// centered cell's ink exactly 61px below the top-anchored one and the
/// bottom-anchored cell's exactly 121px below it. This formula, with the
/// bundled font's own 1.2207em line advance, predicts 60.5px and 121.1px.
///
/// Never negative: a cell whose text is taller than the box it sits in
/// stays top-anchored (PowerPoint overflows downward from the top too),
/// rather than being pushed *up* out of its own cell.
fn anchor_extra_top_emu(
    anchor: CellAnchor,
    cell_h_emu: i64,
    insets: TextInsets,
    text_h_emu: i64,
) -> i64 {
    if matches!(anchor, CellAnchor::Top) || text_h_emu <= 0 {
        return 0;
    }
    let leftover = cell_h_emu
        .saturating_sub(insets.t)
        .saturating_sub(insets.b)
        .saturating_sub(text_h_emu)
        .max(0);
    match anchor {
        CellAnchor::Top => 0,
        CellAnchor::Center => round_emu(i128::from(leftover), 2),
        CellAnchor::Bottom => leftover,
    }
}

/// Emit a cell's grid rules — up to four **solid-filled, one-border-width-
/// thick rectangles** centered on its four edges, each side independently
/// resolved ([`cell_borders`]) and each side independently omitted when it
/// resolves to "no rule".
///
/// # Why a filled rect and not a stroke on the cell rectangle
///
/// This engine resolves every shape's geometry to *integer device pixels*
/// before any paint happens (`xenon_layout::math::emu_to_px_scaled`, with
/// `round_emu` as the single rounding site — RN-INV-2). A stroked
/// rectangle therefore always centers its outline on an already-rounded
/// integer coordinate, so a one-pixel border lands as two half-covered
/// pixel rows/columns (50% grey each), *wherever* the authored edge really
/// was. Real PowerPoint rasterizes the same hairline at its true sub-pixel
/// position, so an edge at, say, 94.49px comes out as one solid black row
/// (row 94) with its neighbours untouched. Measured against this repo's
/// own `gslides_004_table_heavy_3sl.pptx` reference export, painting the
/// grid as strokes was *worse than painting nothing* on that fixture's
/// four horizontal rules: it darkened two rows where PowerPoint darkened
/// one, doubling the differing-pixel count rather than halving it.
///
/// A filled rect is the primitive that survives the rounding, because
/// *both* its edges are rounded consistently. Spanning the half-open
/// range from `edge - w/2` to `edge - w/2 + w` (integer-floored halving,
/// which is what keeps the low edge a hair *above* the exact half-pixel
/// boundary and therefore rounds the way this needs in the knife-edge
/// `frac == 0` case) selects exactly the device pixel the true hairline
/// covers most — the classic "a hairline paints the pixel it
/// predominantly covers" rule, and an exact match for the reference
/// export on every horizontal rule of that fixture.
///
/// The disclosed residual: where an authored edge falls exactly on a
/// device-pixel boundary, PowerPoint splits its hairline 50/50 across the
/// two neighbouring columns and this engine's integer geometry simply
/// cannot express that — one solid pixel is painted instead. That is a
/// property of `emu_to_px_scaled`, not of this function, and it is the
/// single largest remaining pixel difference on the table fixtures.
///
/// # Shared edges are emitted once
///
/// Adjacent cells each *ask* for the rule along their shared edge, so
/// every interior rule is requested twice. [`RuleAccumulator`] collapses
/// the two requests into one rectangle — see its own doc comment for why
/// that matters (two coincident 50%-coverage quads composite to 75%, so
/// a doubled hairline paints `(64,64,64)` where PowerPoint paints
/// `(127,127,127)`), and for what happens when the two cells disagree
/// about the edge's colour.
fn push_cell_rules(
    frame_key: &str,
    frame: &ResolvedShape,
    (row, col): (usize, usize),
    (x, y, w, h): (i64, i64, i64, i64),
    borders: CellBorders,
    rules: &mut RuleAccumulator,
) {
    for (tag, border) in [
        ("t", borders.top),
        ("b", borders.bottom),
        ("l", borders.left),
        ("r", borders.right),
    ] {
        let Some(border) = border else {
            continue;
        };
        let bw = border.width_emu;
        // Integer-floored halving on purpose -- see this function's own doc
        // comment for why the low edge must land a hair above `edge - 0.5px`
        // rather than exactly on it.
        let half = bw / 2;
        // Each rule is extended by half a border width past both ends of
        // its own edge, which is what a mitred rectangle stroke would have
        // covered, so the four corners come out solid rather than notched.
        let (rx, ry, rw, rh) = match tag {
            "t" => (x - half, y - half, w.saturating_add(bw), bw),
            "b" => (
                x - half,
                y.saturating_add(h) - half,
                w.saturating_add(bw),
                bw,
            ),
            "l" => (x - half, y - half, bw, h.saturating_add(bw)),
            _ => (
                x.saturating_add(w) - half,
                y - half,
                bw,
                h.saturating_add(bw),
            ),
        };
        if rw <= 0 || rh <= 0 {
            continue;
        }
        let id = rule_object_id(frame_key, row, col, tag);
        rules.push(cell_shape(id, frame, rx, ry, rw, rh), border.color);
    }
}

/// One cell's four resolved rules. A `None` side paints nothing at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CellBorders {
    left: Option<CellBorder>,
    right: Option<CellBorder>,
    top: Option<CellBorder>,
    bottom: Option<CellBorder>,
}

/// One cell's four border rules, **each side resolved independently**.
///
/// Three tiers, highest first:
///
/// 1. the cell's own `a:tcPr/a:lnL`|`a:lnR`|`a:lnT`|`a:lnB` — a resolvable
///    `a:solidFill` gives that side its colour and its own `a:ln@w`; an
///    explicit `a:noFill` switches that side off; an `a:ln` that is
///    neither (a gradient/pattern line, or an `a:lnRef` this module does
///    not follow) is *not* evidence the author wanted no border, so it
///    falls through;
/// 2. the table style's own effective rule for that side
///    ([`crate::table_style::TableStyle::cell_style`], which has already
///    made the outer-side-vs-`a:insideH`/`a:insideV` pick for this cell's
///    grid position);
/// 3. only when the table names **no** style at all: the built-in
///    "No Style, Table Grid" hairline. A table that *does* name a style
///    which says nothing about a side gets no rule there — that is what
///    "No Style, No Grid" means, and fabricating a grid over it would be
///    the same bug the first slice's own collapse rule had.
///
/// This replaces that first slice's "first authored side wins for all
/// four" collapse, whose own doc comment called it visibly wrong for a
/// cell authoring only a bottom rule.
fn cell_borders(
    raw: &RawTree,
    tc_pr: Option<usize>,
    style: &TableCellStyle,
    has_style: bool,
    default_border: CellBorder,
    ctx: &TableCtx<'_>,
) -> CellBorders {
    let fallback = |styled: Option<Option<CellBorder>>| -> Option<CellBorder> {
        match styled {
            Some(v) => v,
            None if has_style => None,
            None => Some(default_border),
        }
    };
    let side = |tag: &[u8], styled: Option<Option<CellBorder>>| -> Option<CellBorder> {
        match direct_side_line(raw, tc_pr, tag, ctx) {
            Some(v) => v,
            None => fallback(styled),
        }
    };
    CellBorders {
        left: side(b"lnL", style.left),
        right: side(b"lnR", style.right),
        top: side(b"lnT", style.top),
        bottom: side(b"lnB", style.bottom),
    }
}

/// One directly-authored `a:tcPr/a:ln{L,R,T,B}`: `Some(Some(b))` for a
/// resolvable solid line, `Some(None)` for an explicit `a:noFill`, and
/// `None` both for "absent" and for "present but unresolvable" — the two
/// cases that must fall through to the style/default tier (see
/// [`cell_borders`]).
fn direct_side_line(
    raw: &RawTree,
    tc_pr: Option<usize>,
    tag: &[u8],
    ctx: &TableCtx<'_>,
) -> Option<Option<CellBorder>> {
    let ln = first_child_named(raw, tc_pr?, tag)?;
    if let Some(border) = read_line(raw, ln, ctx.clr_map, ctx.scheme) {
        return Some(Some(border));
    }
    first_child_named(raw, ln, b"noFill").map(|_| None)
}

/// One cell's own **solid** fill: its direct `a:tcPr` fill choice if it
/// authors one at all, otherwise the table style's own. `None` means
/// "paint no solid fill", which covers a genuinely absent fill, an
/// authored `a:noFill` at either tier, and every non-solid choice.
///
/// The "authors one at all" test is deliberately *presence* of any
/// `EG_FillProperties` child, not "resolved to a colour"
/// ([`has_any_direct_fill`]): a cell authoring `a:gradFill` (or a
/// `a:blipFill` this slice cannot paint) has fully determined its own
/// fill, and must not silently inherit the table style's solid colour
/// underneath. Same posture as `crate::theme::shape_has_any_direct_fill`
/// for the shape-level `p:spPr`/`p:style` pair.
fn cell_fill(
    raw: &RawTree,
    tc_pr: Option<usize>,
    style: &TableCellStyle,
    ctx: &TableCtx<'_>,
) -> Option<ResolvedColor> {
    match tc_pr {
        Some(n) if has_any_direct_fill(raw, n) => {
            read_fill_choice(raw, n, ctx.clr_map, ctx.scheme).flatten()
        }
        _ => style.fill.flatten(),
    }
}

/// Whether `a:tcPr` authors any `EG_FillProperties` choice at all — see
/// [`cell_fill`] for why presence, not resolvability, is the question.
fn has_any_direct_fill(raw: &RawTree, tc_pr: usize) -> bool {
    [
        b"noFill".as_slice(),
        b"solidFill",
        b"gradFill",
        b"blipFill",
        b"pattFill",
        b"grpFill",
    ]
    .iter()
    .any(|name| first_child_named(raw, tc_pr, name).is_some())
}

/// One cell's own `a:tcPr/a:gradFill`, resolved to the same
/// [`ResolvedGradient`] shape `crate::theme` produces for an ordinary
/// shape's gradient — so `crate::render` densifies it through the exact
/// same path, with no table-specific branch.
///
/// `None` (paint no gradient; [`cell_fill`] then decides what solid, if
/// any, applies) when the cell authors no `a:gradFill`, when fewer than
/// two of its `a:gs` stops resolve a colour (a one-stop "gradient" is not
/// one, and [`xenon_layout::color::densify_gradient_stops`] documents two
/// as its own caller invariant), or when the fill's geometry is `a:path`
/// (radial/rectangular/shape) rather than `a:lin` — this engine's
/// gradient primitive is linear-only, and rendering a radial gradient as
/// a linear one would be a fabrication, not an approximation.
///
/// Stops are sorted by `@pos` with a **stable** sort, which is exactly
/// SPEC-05's own "stops sorted by pos (ties: document order)" rule.
fn cell_gradient(
    raw: &RawTree,
    tc_pr: Option<usize>,
    ctx: &TableCtx<'_>,
) -> Option<ResolvedGradient> {
    let grad = first_child_named(raw, tc_pr?, b"gradFill")?;
    if first_child_named(raw, grad, b"path").is_some() {
        return None;
    }
    let gs_lst = first_child_named(raw, grad, b"gsLst")?;
    let mut stops: Vec<ResolvedGradientStop> = children_named(raw, gs_lst, b"gs")
        .filter_map(|gs| {
            let pos = attr_i64(raw, gs, b"pos").unwrap_or(0).clamp(0, 100_000);
            Some(ResolvedGradientStop {
                pos: u32::try_from(pos).ok()?,
                color: direct_color_child(raw, gs, ctx.clr_map, ctx.scheme)?,
            })
        })
        .collect();
    if stops.len() < 2 {
        return None;
    }
    stops.sort_by_key(|s| s.pos);
    // `a:lin@ang` is 60000ths of a degree clockwise from 3 o'clock;
    // absent (a `a:gradFill` with neither `a:lin` nor `a:path`, which
    // ECMA allows) is 0. Normalized into one turn so a pathological
    // authored angle cannot reach the raster layer's own trig as an
    // out-of-range value.
    let angle_60000ths = first_child_named(raw, grad, b"lin")
        .and_then(|lin| attr_i64(raw, lin, b"ang"))
        .unwrap_or(0)
        .rem_euclid(21_600_000);
    Some(ResolvedGradient {
        stops,
        angle_60000ths,
    })
}

/// The synthetic per-cell identity: the owning frame's own B.4 shape key
/// (`part#cNvPr:id`) plus this cell's own grid position. Deterministic and
/// collision-free against every real shape id on the slide (no real
/// `p:cNvPr`-derived key ever carries the `#tbl:` infix), and stable
/// across renders of the same bytes — the same property SPEC-01 §5's own
/// derivation gives every other id in the pipeline.
fn cell_object_id(frame_key: &str, row: usize, col: usize) -> ObjectId {
    ObjectId::from_key(&format!("{frame_key}#tbl:r{row}c{col}"))
}

/// [`cell_object_id`]'s sibling for one of a cell's four grid rules
/// ([`push_cell_rules`]) — the cell's own key plus a side tag (`t`/`b`/
/// `l`/`r`), so a rule can never collide with its own cell or with any
/// other cell's rule.
fn rule_object_id(frame_key: &str, row: usize, col: usize, side: &str) -> ObjectId {
    ObjectId::from_key(&format!("{frame_key}#tbl:r{row}c{col}:{side}"))
}

/// One cell's box, expressed in the owning frame's own local coordinate
/// frame so the frame's already-composed
/// [`xenon_layout::affine::Affine2Fx`] carries it into slide space
/// unchanged. `rot_60kdeg`/`flip_h`/`flip_v` are the frame's
/// own values repeated verbatim: they are *provenance* fields (the
/// rotation is already folded into `transform`, see [`ResolvedShape`]'s
/// own doc comment), so copying them keeps a cell's recorded provenance
/// honest rather than claiming an unrotated cell inside a rotated table.
fn cell_shape(id: ObjectId, frame: &ResolvedShape, x: i64, y: i64, w: i64, h: i64) -> ResolvedShape {
    ResolvedShape {
        id,
        transform: frame.transform,
        local_off: (
            frame.local_off.0.saturating_add(x),
            frame.local_off.1.saturating_add(y),
        ),
        local_ext: (w, h),
        rot_60kdeg: frame.rot_60kdeg,
        flip_h: frame.flip_h,
        flip_v: frame.flip_v,
    }
}

/// `p:graphicFrame` -> `a:graphic` -> `a:graphicData` -> `a:tbl`, by local
/// (prefix-stripped) element name at each step. `None` if any link is
/// missing — a frame whose `@uri` claims to be a table but whose payload
/// is absent or differently shaped paints nothing, rather than being
/// guessed at.
fn find_table_node(raw: &RawTree, frame_node: usize) -> Option<usize> {
    let graphic = first_child_named(raw, frame_node, b"graphic")?;
    let data = first_child_named(raw, graphic, b"graphicData")?;
    first_child_named(raw, data, b"tbl")
}

/// `a:tblGrid/a:gridCol@w`, in document order. A column with an absent or
/// unparseable `@w`, or a non-positive one, is dropped — never defaulted
/// to a fabricated width, and never left as a zero-width column that would
/// stack two vertical rules on the same pixel.
fn grid_col_widths(raw: &RawTree, tbl: usize) -> Vec<i64> {
    let Some(grid) = first_child_named(raw, tbl, b"tblGrid") else {
        return Vec::new();
    };
    children_named(raw, grid, b"gridCol")
        .filter_map(|n| attr_i64(raw, n, b"w").filter(|&w| w > 0))
        .collect()
}

/// `(authored row height EMU, `a:tr` node index)` for each row, in
/// document order — the *minimum* each row will be laid out at
/// ([`grown_row_heights`] turns these into painted heights). A row with an
/// absent/unparseable/non-positive `@h` is kept with height `0`: ECMA
/// makes `@h` required, but a zero-height row is a legal (if degenerate)
/// authoring, and dropping the row outright would silently shift every
/// later row upward — a content-losing "fix" this project's own standing
/// rules forbid.
fn table_rows(raw: &RawTree, tbl: usize) -> Vec<(i64, usize)> {
    children_named(raw, tbl, b"tr")
        .map(|n| (attr_i64(raw, n, b"h").unwrap_or(0).max(0), n))
        .collect()
}

/// The built-in "No Style, Table Grid" border every cell of a **style-less**
/// table falls back to: the `tx1` scheme slot through this deck's own
/// clrMap/theme, or opaque black when neither resolves. See this module's
/// own doc comment for why this is a *resolved default* rather than a
/// fabricated one, and [`cell_borders`] for the exact tier it sits in.
fn table_default_border(clr_map: &ClrMap, scheme: &ColorScheme) -> ResolvedColor {
    resolve_scheme_color_name(TABLE_GRID_BORDER_SLOT, clr_map, scheme).map_or(
        DEFAULT_TEXT_COLOR,
        |rgb| ResolvedColor {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
            a: 255,
        },
    )
}

/// `a:tcPr@marL`/`@marR`/`@marT`/`@marB`, each defaulted to its ECMA
/// value, projected onto the [`TextInsets`] shape
/// `crate::render::build_glyph_runs` already consumes. A negative authored
/// margin is clamped to `0` (REL-REQ-5: a negative inset would place text
/// outside its own cell and, worse, make the content box wider than the
/// cell for the wrapping pass).
fn cell_insets(raw: &RawTree, tc_pr: Option<usize>) -> TextInsets {
    let read = |name: &[u8], default: i64| -> i64 {
        tc_pr
            .and_then(|n| attr_i64(raw, n, name))
            .unwrap_or(default)
            .max(0)
    };
    TextInsets {
        l: read(b"marL", DEFAULT_CELL_MAR_L_EMU),
        t: read(b"marT", DEFAULT_CELL_MAR_T_EMU),
        r: read(b"marR", DEFAULT_CELL_MAR_R_EMU),
        b: read(b"marB", DEFAULT_CELL_MAR_B_EMU),
        // No title-placeholder concept inside a table cell, so the
        // first-baseline ascent scale is the plain 100% every non-title
        // shape uses (see `TextInsets::line_spacing_pct1000`).
        line_spacing_pct1000: 100_000,
    }
}

/// One `a:r`'s own directly-authored `a:rPr@sz`, or `None`.
fn run_sz_centipt(raw: &RawTree, r: usize) -> Option<i32> {
    first_child_named(raw, r, b"rPr")
        .and_then(|n| attr_i64(raw, n, b"sz"))
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
}

/// One cell's `a:txBody/a:p/a:r` text, shaped and pushed onto `out` as
/// [`ResolvedTextRun`]/[`ResolvedRunStyle`] pairs keyed by this cell's own
/// synthetic id — deliberately the *same* two vectors ordinary shapes
/// populate, so `crate::render::build_glyph_runs` needs no table branch.
///
/// `paragraph_index` is the real document index within the cell's own
/// `a:txBody` (an empty paragraph still consumes its index, so a blank
/// line inside a cell still occupies a line), and `run_index` is dense per
/// paragraph over the `a:r` children specifically — matching
/// [`crate::text::ResolvedTextRun`]'s own documented indexing contract as
/// closely as this narrower reader can (it skips `a:fld`/`a:br`, which is
/// this module's own disclosed scope note, not a difference in the
/// indexing rule).
///
/// Colour and weight resolve in two tiers: the run's own `a:rPr` first,
/// then the table style's own `a:tcTxStyle` for whatever the run does not
/// author. That order is why `a:rPr@b` is read as an `Option<bool>`
/// ([`attr_on_off`]) rather than a bare `bool` — an absent `@b` has to
/// mean "inherit the style's", not "not bold".
fn collect_cell_text(
    raw: &RawTree,
    tc: usize,
    id: ObjectId,
    style: &TableCellStyle,
    ctx: &TableCtx<'_>,
    out: &mut SlideTablePaint,
) {
    let Some(tx_body) = first_child_named(raw, tc, b"txBody") else {
        return;
    };
    for (paragraph_index, p) in children_named(raw, tx_body, b"p").enumerate() {
        let Ok(paragraph_index) = u32::try_from(paragraph_index) else {
            return;
        };
        for (run_index, r) in children_named(raw, p, b"r").enumerate() {
            let Ok(run_index) = u32::try_from(run_index) else {
                break;
            };
            let Some(t) = first_child_named(raw, r, b"t") else {
                continue;
            };
            let Ok(text) = element_text(raw, t) else {
                continue;
            };
            let r_pr = first_child_named(raw, r, b"rPr");
            let sz_centipt = run_sz_centipt(raw, r).unwrap_or(DEFAULT_SZ_CENTIPT);
            let color = r_pr
                .and_then(|n| solid_fill_color(raw, n, ctx))
                .or(style.text_color)
                .unwrap_or(DEFAULT_TEXT_COLOR);
            let bold = r_pr
                .and_then(|n| attr_on_off(raw, n, b"b"))
                .or(style.bold)
                .unwrap_or(false);
            let italic = r_pr
                .and_then(|n| attr_on_off(raw, n, b"i"))
                .or(style.italic)
                .unwrap_or(false);
            // Real, bundled font bytes always parse; `else { continue }`
            // here is REL-REQ-5 discipline, not an expected path -- the
            // same posture `resolve_shape_text_runs` takes at its own
            // shaping call.
            let Some(shaped) = RustybuzzShaper.shape(CARLITO_REGULAR, &text) else {
                continue;
            };
            let glyphs_emu: Vec<ShapedGlyphEmu> = shaped
                .glyphs
                .iter()
                .map(|g| g.to_emu(i64::from(sz_centipt), ctx.metrics.upem))
                .collect();
            out.text_runs.push(ResolvedTextRun {
                shape_id: id,
                paragraph_index,
                run_index,
                text,
                sz_centipt,
                color,
                glyphs_emu,
            });
            out.run_styles.push(ResolvedRunStyle {
                shape_id: id,
                paragraph_index,
                run_index,
                bold,
                italic,
                underline: TextDecoration::None,
                strike: TextDecoration::None,
                baseline_shift_pct1000: 0,
                // No `a:rPr/a:latin` read and no theme-slot dereference in
                // this slice: every cell run resolves the engine's own
                // bundled default family, the same terminal fallback
                // `ResolvedRunStyle::family`'s own doc comment describes
                // for a run with neither an authored typeface nor a theme
                // font scheme.
                typeface: None,
                family: FontFamily::Carlito,
            });
        }
    }
}

/// `<parent>/a:solidFill/{a:srgbClr | a:schemeClr | a:sysClr | a:prstClr}`
/// -> a concrete color, **with** its LR-A2 transform chain applied
/// ([`crate::table_style::direct_color_child`], the same
/// `apply_color_transforms` path every other colour in this engine takes).
/// `None` for an explicit `a:noFill` and for every other
/// `EG_FillProperties` choice.
fn solid_fill_color(raw: &RawTree, parent: usize, ctx: &TableCtx<'_>) -> Option<ResolvedColor> {
    let solid = first_child_named(raw, parent, b"solidFill")?;
    direct_color_child(raw, solid, ctx.clr_map, ctx.scheme)
}

// ---------------------------------------------------------------------
// RawTree navigation helpers.
//
// Local-name matching (prefix stripped) throughout, the same posture
// `crate::theme`'s own `direct_child_by_local_name` takes and for the
// same reason: a deck is free to bind the DrawingML namespace to any
// prefix it likes, and the `a:` in every doc comment here is convention,
// not a guarantee about the bytes.
// ---------------------------------------------------------------------

/// The local (prefix-stripped) element name of `node`, or `None` if it is
/// not an element.
fn local_name(raw: &RawTree, node: usize) -> Option<&[u8]> {
    let RawKind::Element { name, .. } = &raw.node(node).kind else {
        return None;
    };
    Some(match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name.as_slice(),
    })
}

/// Every direct element child of `parent` whose local name is `local`, in
/// document order.
fn children_named<'a>(
    raw: &'a RawTree,
    parent: usize,
    local: &'a [u8],
) -> impl Iterator<Item = usize> + 'a {
    let children: &'a [usize] = match &raw.node(parent).kind {
        RawKind::Element { children, .. } => children,
        _ => &[],
    };
    children
        .iter()
        .copied()
        .filter(move |&c| local_name(raw, c) == Some(local))
}

/// The first direct element child of `parent` whose local name is `local`.
fn first_child_named(raw: &RawTree, parent: usize, local: &[u8]) -> Option<usize> {
    children_named(raw, parent, local).next()
}

/// One attribute's decoded value, matched by local (prefix-stripped) name.
fn attr_str(raw: &RawTree, node: usize, local: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &raw.node(node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| {
            let name = match a.name.iter().rposition(|&b| b == b':') {
                Some(colon) => &a.name[colon + 1..],
                None => a.name.as_slice(),
            };
            name == local
        })
        .and_then(|a| attr_value(&a.value_raw).ok())
}

/// [`attr_str`], parsed as EMU. `None` on absence or any parse failure —
/// callers each decide their own default, so a malformed value never
/// silently becomes a different number here.
fn attr_i64(raw: &RawTree, node: usize, local: &[u8]) -> Option<i64> {
    attr_str(raw, node, local)?.trim().parse::<i64>().ok()
}

/// [`attr_str`], parsed as a non-negative count.
fn attr_u32(raw: &RawTree, node: usize, local: &[u8]) -> Option<u32> {
    attr_str(raw, node, local)?.trim().parse::<u32>().ok()
}

/// [`attr_str`], read as an ECMA `xsd:boolean` (`"1"`/`"true"` are true;
/// `"0"`/`"false"`, absence, and anything unrecognized are false).
fn attr_bool(raw: &RawTree, node: usize, local: &[u8]) -> bool {
    matches!(
        attr_str(raw, node, local).as_deref().map(str::trim),
        Some("1" | "true")
    )
}

/// [`attr_bool`]'s three-state sibling: `None` for an absent (or
/// unrecognized) value, so a caller can tell "the author said nothing" —
/// and should inherit — from "the author said off". Needed the moment
/// table styles can supply a weight a run does not author.
fn attr_on_off(raw: &RawTree, node: usize, local: &[u8]) -> Option<bool> {
    match attr_str(raw, node, local).as_deref().map(str::trim) {
        Some("1" | "true" | "on") => Some(true),
        Some("0" | "false" | "off") => Some(false),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::table_style::read_table_style_list;
    use xenon_model::lift::lift_part;
    use xenon_xml::guard::XmlLimits;

    const PART: &str = "/ppt/slides/slide1.xml";

    /// Wrap `body` (a `p:spTree` payload) in a minimal but namespace-legal
    /// `p:sld`, parse it, lift it, and resolve its scene — the exact same
    /// three inputs `resolve_slide_tables` receives in production.
    fn fixture(body: &str) -> (ShapeTree, RawTree, ResolvedScene) {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{body}</p:spTree></p:cSld></p:sld>"#
        );
        let raw = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let lifted = lift_part(&raw, PART, &mut diags)
            .expect("lifts")
            .expect("shape-bearing");
        let scene = xenon_layout::scene::resolve_scene(&lifted.tree, 12_192_000, 6_858_000);
        (lifted.tree, raw, scene)
    }

    /// A 2x2 table at a known offset with known column/row sizes. Rows are
    /// authored **tall** (100k/300k EMU against a single 18pt line's own
    /// ~279k EMU) so `grown_row_heights` leaves them exactly as authored —
    /// every geometry assertion below is about layout, not about growth,
    /// which has its own tests.
    fn two_by_two(tc_pr: &str) -> String {
        two_by_two_with("", tc_pr)
    }

    fn two_by_two_with(tbl_pr: &str, tc_pr: &str) -> String {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 2"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="100000" y="200000"/><a:ext cx="900000" cy="400000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl>{tbl_pr}<a:tblGrid><a:gridCol w="400000"/><a:gridCol w="500000"/></a:tblGrid>
<a:tr h="400000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>A</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>B</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc></a:tr>
<a:tr h="600000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>C</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>D</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        )
    }

    fn resolve(body: &str) -> SlideTablePaint {
        resolve_with_styles(body, None)
    }

    fn resolve_with_styles(body: &str, styles: Option<&TableStyleList>) -> SlideTablePaint {
        let (tree, raw, scene) = fixture(body);
        resolve_slide_tables(
            &tree,
            &raw,
            &scene,
            PART,
            &ClrMap::default(),
            &ColorScheme::default(),
            styles,
        )
    }

    /// Cells come first in [`SlideTablePaint::shapes`], rules after, and
    /// there is exactly one `text_insets` entry per painted cell — so the
    /// insets count is the split point between the two halves.
    fn cells_of(paint: &SlideTablePaint) -> &[ResolvedShape] {
        &paint.shapes[..paint.text_insets.len()]
    }

    /// [`cells_of`]'s complement: every grid rule, in emission order
    /// (per cell: top, bottom, left, right — minus any side that resolved
    /// to no rule at all).
    fn rules_of(paint: &SlideTablePaint) -> &[ResolvedShape] {
        &paint.shapes[paint.text_insets.len()..]
    }

    fn fill_of(paint: &SlideTablePaint, id: ObjectId) -> Option<ResolvedColor> {
        paint
            .fills
            .iter()
            .find(|(i, _)| *i == id)
            .map(|&(_, c)| c)
    }

    /// Every rule whose id ends in `:{side}` — the side tag
    /// [`rule_object_id`] stamps, recovered by rebuilding the id.
    fn rule_for(
        paint: &SlideTablePaint,
        row: usize,
        col: usize,
        side: &str,
    ) -> Option<ResolvedShape> {
        let key = ObjectId::shape_key(PART, 2);
        let id = rule_object_id(&key, row, col, side);
        rules_of(paint).iter().copied().find(|s| s.id == id)
    }

    // -----------------------------------------------------------------
    // Layout / identity (unchanged behavior this pass must not regress)
    // -----------------------------------------------------------------

    /// STRUCTURE, not just presence: every one of the four cells must get
    /// its own distinct box at its own distinct grid position, with the
    /// authored `a:gridCol@w`/`a:tr@h` prefix sums applied on top of the
    /// frame's own `a:off` -- a bug that gave every cell the frame's whole
    /// box, or that summed the columns in the wrong order, would still
    /// pass a test that only checked "four cells came back".
    #[test]
    fn every_cell_gets_its_own_box_at_its_own_grid_position() {
        let paint = resolve(&two_by_two("<a:tcPr/>"));
        let boxes: Vec<((i64, i64), (i64, i64))> = cells_of(&paint)
            .iter()
            .map(|c| (c.local_off, c.local_ext))
            .collect();
        assert_eq!(
            boxes,
            vec![
                ((100_000, 200_000), (400_000, 400_000)),
                ((500_000, 200_000), (500_000, 400_000)),
                ((100_000, 600_000), (400_000, 600_000)),
                ((500_000, 600_000), (500_000, 600_000)),
            ],
            "row-major document order, each cell at frame_off + \
             (sum of preceding col widths, sum of preceding row heights)"
        );
        let ids: Vec<ObjectId> = paint.shapes.iter().map(|c| c.id).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            ids.len(),
            "every cell and rule id must be distinct"
        );
    }

    /// The built-in table-grid default: a cell with an empty `a:tcPr` in a
    /// table naming no style gets four hairline rules of its own, and no
    /// fill — but the interior ones are shared, so a 2x2 grid produces
    /// **12** rectangles (3 column edges x 2 rows + 3 row edges x 2
    /// columns), not the 16 that four independent cells would ask for.
    #[test]
    fn an_unstyled_cell_gets_the_table_grid_hairline_rules_and_no_fill() {
        let paint = resolve(&two_by_two("<a:tcPr/>"));
        let rules = rules_of(&paint);
        assert_eq!(rules.len(), 12, "3 vertical x 2 + 3 horizontal x 2");
        for rule in rules {
            let (w, h) = rule.local_ext;
            assert!(
                w == TABLE_GRID_HAIRLINE_EMU || h == TABLE_GRID_HAIRLINE_EMU,
                "a rule must be one border width thick: {rule:?}"
            );
            assert_eq!(
                fill_of(&paint, rule.id),
                Some(DEFAULT_TEXT_COLOR),
                "no clrMap/theme -> the tx1 fallback, opaque black"
            );
        }
        assert_eq!(
            paint.fills.len(),
            12,
            "this fixture authors no cell fill; only the rules may carry one"
        );
    }

    /// THE de-duplication property, stated as geometry rather than as a
    /// count: **no two rule rectangles may share a box**. Two coincident
    /// rules were harmless while a hairline rasterized as one fully opaque
    /// device column, and stopped being harmless the moment thin shapes
    /// started painting at true sub-pixel coverage — two 50% black quads
    /// composite source-over to 75%, i.e. `(64,64,64)` where a real
    /// PowerPoint export of this project's own styled fixture puts
    /// `(127,127,127)` on that exact shared edge.
    #[test]
    fn no_two_grid_rules_ever_occupy_the_same_box() {
        for tc_pr in [
            "<a:tcPr/>",
            r#"<a:tcPr><a:lnL w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnL></a:tcPr>"#,
            r#"<a:tcPr><a:solidFill><a:srgbClr val="1A2B3C"/></a:solidFill></a:tcPr>"#,
        ] {
            let paint = resolve(&two_by_two(tc_pr));
            let mut boxes: Vec<((i64, i64), (i64, i64))> = rules_of(&paint)
                .iter()
                .map(|r| (r.local_off, r.local_ext))
                .collect();
            let total = boxes.len();
            boxes.sort();
            boxes.dedup();
            assert_eq!(
                boxes.len(),
                total,
                "coincident rule rectangles emitted for {tc_pr}"
            );
        }
    }

    /// When two adjacent cells disagree about their shared edge's colour,
    /// the single de-duplicated rectangle takes the **later** (lower/
    /// right) cell's colour — byte-for-byte the result the pre-de-
    /// duplication "paint both, later one last" behaviour produced, so
    /// collapsing the pair changes the pixel count, never the pixel.
    #[test]
    fn a_shared_edge_two_cells_disagree_about_takes_the_later_cells_colour() {
        // Left cell: a red right rule. Right cell: a blue left rule. Same
        // width, so the two land on byte-identical boxes.
        let body = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="800000" cy="400000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="400000"/><a:gridCol w="400000"/></a:tblGrid><a:tr h="400000">
<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>L</a:t></a:r></a:p></a:txBody><a:tcPr><a:lnR w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnR></a:tcPr></a:tc>
<a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>R</a:t></a:r></a:p></a:txBody><a:tcPr><a:lnL w="12700"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:lnL></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&body);
        let shared: Vec<ResolvedColor> = rules_of(&paint)
            .iter()
            .filter(|r| r.local_off.0 == 400_000 - 12_700 / 2 && r.local_ext.0 == 12_700)
            .filter_map(|r| fill_of(&paint, r.id))
            .collect();
        assert_eq!(
            shared,
            vec![ResolvedColor {
                r: 0,
                g: 0,
                b: 255,
                a: 255
            }],
            "exactly one rectangle on the shared edge, carrying the right \
             cell's own blue"
        );
    }

    /// A rule sits centered on its own cell edge -- `[edge - w/2, edge -
    /// w/2 + w)` -- extended half a border width past each end so the
    /// corners come out solid. Pinned numerically because this exact
    /// half-open span is what makes a hairline land on the same device
    /// pixel PowerPoint darkens (see [`push_cell_rules`]).
    #[test]
    fn a_rule_is_centered_on_its_own_cell_edge_and_mitred_at_both_ends() {
        let paint = resolve(&two_by_two("<a:tcPr/>"));
        let half = TABLE_GRID_HAIRLINE_EMU / 2;
        let top = rule_for(&paint, 0, 0, "t").expect("top rule");
        assert_eq!(top.local_off, (100_000 - half, 200_000 - half));
        assert_eq!(
            top.local_ext,
            (400_000 + TABLE_GRID_HAIRLINE_EMU, TABLE_GRID_HAIRLINE_EMU)
        );
        let left = rule_for(&paint, 0, 0, "l").expect("left rule");
        assert_eq!(left.local_off, (100_000 - half, 200_000 - half));
        assert_eq!(
            left.local_ext,
            (TABLE_GRID_HAIRLINE_EMU, 400_000 + TABLE_GRID_HAIRLINE_EMU)
        );
    }

    /// A direct `a:tcPr/a:solidFill/a:srgbClr` resolves onto the cell
    /// itself; the rules stay the grid default (a fill is not a border).
    #[test]
    fn a_direct_srgb_cell_fill_resolves() {
        let paint = resolve(&two_by_two(
            r#"<a:tcPr><a:solidFill><a:srgbClr val="1A2B3C"/></a:solidFill></a:tcPr>"#,
        ));
        let expected = ResolvedColor {
            r: 0x1A,
            g: 0x2B,
            b: 0x3C,
            a: 255,
        };
        for cell in cells_of(&paint) {
            assert_eq!(fill_of(&paint, cell.id), Some(expected));
        }
        assert_eq!(rules_of(&paint).len(), 12, "rules still painted");
    }

    /// All four sides explicitly `a:noFill` -> no rules at all (the author
    /// switched them off; a fabricated grid over that intent would be
    /// worse than the pre-this-module blank).
    #[test]
    fn all_four_sides_no_fill_suppresses_the_border_entirely() {
        let paint = resolve(&two_by_two(
            "<a:tcPr><a:lnL><a:noFill/></a:lnL><a:lnR><a:noFill/></a:lnR>\
             <a:lnT><a:noFill/></a:lnT><a:lnB><a:noFill/></a:lnB></a:tcPr>",
        ));
        assert!(
            rules_of(&paint).is_empty() && paint.fills.is_empty(),
            "no cell may paint a border when every authored side is noFill"
        );
        assert_eq!(cells_of(&paint).len(), 4, "the cells themselves still exist");
    }

    // -----------------------------------------------------------------
    // Gap 2: per-side borders
    // -----------------------------------------------------------------

    /// THE per-side regression this pass exists to fix: a cell authoring
    /// **only** `a:lnB` must paint that rule on its bottom edge and the
    /// plain grid hairline on its other three. The previous slice's
    /// documented collapse rule ("the first authored side wins for all
    /// four") painted the authored 3pt red on every side — which is what
    /// the width/colour assertions below would catch.
    #[test]
    fn a_cell_authoring_only_a_bottom_rule_gets_it_only_on_its_bottom() {
        let paint = resolve(&two_by_two(
            r#"<a:tcPr><a:lnB w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnB></a:tcPr>"#,
        ));
        let red = ResolvedColor {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let bottom = rule_for(&paint, 0, 0, "b").expect("bottom rule");
        assert_eq!(bottom.local_ext.1, 38_100, "the authored 3pt width");
        assert_eq!(fill_of(&paint, bottom.id), Some(red));
        for side in ["t", "l", "r"] {
            let rule = rule_for(&paint, 0, 0, side).expect("side rule");
            let thickness = if side == "t" {
                rule.local_ext.1
            } else {
                rule.local_ext.0
            };
            assert_eq!(
                thickness, TABLE_GRID_HAIRLINE_EMU,
                "{side} must stay the grid hairline, not inherit lnB's 3pt"
            );
            assert_eq!(
                fill_of(&paint, rule.id),
                Some(DEFAULT_TEXT_COLOR),
                "{side} must stay black, not inherit lnB's red"
            );
        }
    }

    /// The four sides are genuinely independent, not "one authored side
    /// plus three defaults": a cell authoring three *different* sides gets
    /// three different colours, and its `a:noFill` side gets no rule.
    /// Deliberately a **1x1** table, so every edge is exterior and no
    /// neighbouring cell can claim a shared edge (which
    /// [`RuleAccumulator`] would then de-duplicate onto the later cell's
    /// own colour, muddying what this test is about).
    #[test]
    fn each_authored_side_keeps_its_own_colour_and_a_no_fill_side_paints_nothing() {
        let body = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="400000" cy="400000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="400000"/></a:tblGrid><a:tr h="400000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>A</a:t></a:r></a:p></a:txBody><a:tcPr><a:lnL><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnL><a:lnT><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:lnT><a:lnR><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:lnR><a:lnB><a:noFill/></a:lnB></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&body);
        let c = |r, g, b| Some(ResolvedColor { r, g, b, a: 255 });
        let side_fill = |side| rule_for(&paint, 0, 0, side).and_then(|s| fill_of(&paint, s.id));
        assert_eq!(side_fill("l"), c(255, 0, 0));
        assert_eq!(side_fill("t"), c(0, 255, 0));
        assert_eq!(side_fill("r"), c(0, 0, 255));
        assert_eq!(
            rule_for(&paint, 0, 0, "b"),
            None,
            "the noFill side must emit no rule shape at all"
        );
        assert_eq!(rules_of(&paint).len(), 3, "one cell x three painted sides");
    }

    // -----------------------------------------------------------------
    // Gap 3: vertical anchor
    // -----------------------------------------------------------------

    /// `a:tcPr@anchor` shifts the cell's own top inset by the leftover
    /// height — half for `ctr`, all of it for `b`, nothing for the default
    /// `t`. Pinned against the exact arithmetic (`leftover = h - tIns -
    /// bIns - one line advance`) rather than "ctr is bigger than t", so a
    /// sign error or an off-by-a-whole-line cannot pass.
    #[test]
    fn anchor_ctr_and_b_shift_the_cells_own_top_inset_by_the_measured_leftover() {
        let top_of = |tc_pr: &str| -> i64 {
            let paint = resolve(&two_by_two(tc_pr));
            paint.text_insets[0].1.t
        };
        let plain = top_of("<a:tcPr/>");
        assert_eq!(plain, DEFAULT_CELL_MAR_T_EMU, "t is ECMA's own default");

        // Row 0 is 400_000 EMU tall; one 18pt line advances 1.2207em =
        // round(1800 * 127 * 122_070 / 100_000) = 279_052 EMU, where
        // 122_070 is Carlito's own (usWinAscent + usWinDescent) /
        // unitsPerEm = 2500/2048 as Pct1000.
        let leftover = 400_000 - DEFAULT_CELL_MAR_T_EMU - DEFAULT_CELL_MAR_B_EMU - 279_052;
        assert!(leftover > 0, "the fixture row must have room to centre in");
        assert_eq!(
            top_of(r#"<a:tcPr anchor="ctr"/>"#),
            DEFAULT_CELL_MAR_T_EMU + leftover / 2
        );
        assert_eq!(
            top_of(r#"<a:tcPr anchor="b"/>"#),
            DEFAULT_CELL_MAR_T_EMU + leftover
        );
        assert_eq!(
            top_of(r#"<a:tcPr anchor="just"/>"#),
            plain,
            "an anchor value this slice does not implement must degrade to \
             ECMA's own `t`, never to a partial shift"
        );
    }

    /// A cell whose text is taller than its own box stays top-anchored
    /// rather than being pushed upward out of the cell (REL-REQ-5's
    /// "never fabricate an out-of-range result", and what PowerPoint
    /// itself does).
    #[test]
    fn a_cell_too_short_for_its_own_text_never_anchors_upward() {
        let body = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="400000" cy="10000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="400000"/></a:tblGrid><a:tr h="10000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>tall</a:t></a:r></a:p></a:txBody><a:tcPr anchor="ctr"/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&body);
        assert_eq!(paint.text_insets[0].1.t, DEFAULT_CELL_MAR_T_EMU);
    }

    // -----------------------------------------------------------------
    // Gap 4: row growth
    // -----------------------------------------------------------------

    /// `a:tr@h` is a MINIMUM: a row whose cell text wraps to four lines is
    /// laid out four lines tall, and every later row moves down by exactly
    /// that growth. The previous slice used `@h` verbatim, so this row's
    /// own text overlapped the row below it.
    #[test]
    fn an_overflowing_row_grows_past_its_authored_height_and_pushes_later_rows_down() {
        let long = "this cell holds far more text than its authored row height can possibly contain and must grow";
        let body = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="3175000" cy="914400"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="3175000"/></a:tblGrid>
<a:tr h="304800"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>short</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr>
<a:tr h="304800"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>{long}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr>
<a:tr h="304800"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>after</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&body);
        let cells = cells_of(&paint);
        assert_eq!(cells.len(), 3);
        let line = 279_052i64; // one 18pt line advance, see the anchor test
        let margins = DEFAULT_CELL_MAR_T_EMU + DEFAULT_CELL_MAR_B_EMU;
        // Row 0 holds one line, which already needs more than the authored
        // 304800 EMU (one line + margins = 370491), so it grows a little;
        // row 1 holds four and grows a lot.
        assert_eq!(cells[0].local_ext.1, margins + line);
        assert_eq!(
            cells[1].local_ext.1,
            margins + 4 * line,
            "the overflowing row must be exactly four line advances tall"
        );
        assert_eq!(cells[2].local_ext.1, margins + line);
        assert_eq!(
            cells[1].local_off.1,
            margins + line,
            "row 1 starts where row 0 now ends"
        );
        assert_eq!(
            cells[2].local_off.1,
            2 * margins + 5 * line,
            "row 2 is pushed down by the whole of row 1's growth"
        );
    }

    /// A row whose authored `@h` already exceeds what its text needs keeps
    /// that authored height exactly — growth is one-directional, and this
    /// is what keeps the unstyled `gslides_004_table_heavy_3sl.pptx`
    /// fixture (three 1466667-EMU rows of one short line each) rendering
    /// byte-for-byte as it did before this pass.
    #[test]
    fn a_row_taller_than_its_own_text_is_never_shrunk() {
        let paint = resolve(&two_by_two("<a:tcPr/>"));
        assert_eq!(cells_of(&paint)[0].local_ext.1, 400_000);
        assert_eq!(cells_of(&paint)[2].local_ext.1, 600_000);
    }

    // -----------------------------------------------------------------
    // Gap 1: table styles
    // -----------------------------------------------------------------

    /// A byte-for-byte excerpt of a real PowerPoint-written
    /// `ppt/tableStyles.xml` (see `crate::table_style`'s own tests) —
    /// enough of "Medium Style 2 - Accent 1" to drive a header row, a
    /// banded body row and the white grid.
    const STYLES_XML: &str = r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"><a:tblStyle styleId="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" styleName="Medium Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:srgbClr val="000000"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="12700"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:left><a:right><a:ln w="12700"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:right><a:top><a:ln w="12700"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:top><a:bottom><a:ln w="12700"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:bottom><a:insideH><a:ln w="12700"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:insideH><a:insideV><a:ln w="12700"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:insideV></a:tcBdr><a:fill><a:solidFill><a:srgbClr val="E7EAED"/></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:srgbClr val="CCD2D8"/></a:solidFill></a:fill></a:tcStyle></a:band1H><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:srgbClr val="FFFFFF"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:srgbClr val="156082"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#;

    const MEDIUM_2_ID: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

    fn styles() -> TableStyleList {
        let tree = RawTree::parse(STYLES_XML.as_bytes(), &XmlLimits::default()).expect("parses");
        read_table_style_list(&tree, &ClrMap::default(), &ColorScheme::default()).expect("reads")
    }

    /// The whole point of gap 1: a table naming a style paints that
    /// style's fills, borders and text weight instead of the black grid.
    /// Every assertion here is a value the previous slice got *wrong*,
    /// not merely absent.
    #[test]
    fn a_table_naming_a_style_paints_that_styles_fills_borders_and_bold_header() {
        let styles = styles();
        let body = two_by_two_with(
            &format!(
                r#"<a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{MEDIUM_2_ID}</a:tableStyleId></a:tblPr>"#
            ),
            "<a:tcPr/>",
        );
        let paint = resolve_with_styles(&body, Some(&styles));
        let c = |r, g, b| Some(ResolvedColor { r, g, b, a: 255 });
        let cells = cells_of(&paint);
        assert_eq!(cells.len(), 4);
        assert_eq!(fill_of(&paint, cells[0].id), c(0x15, 0x60, 0x82), "header");
        assert_eq!(fill_of(&paint, cells[1].id), c(0x15, 0x60, 0x82), "header");
        assert_eq!(
            fill_of(&paint, cells[2].id),
            c(0xCC, 0xD2, 0xD8),
            "row 1 is the first *body* row -> band1H"
        );
        // White grid, not black: every rule carries the style's own lt1.
        for rule in rules_of(&paint) {
            assert_eq!(fill_of(&paint, rule.id), c(0xFF, 0xFF, 0xFF));
        }
        // The header's own bottom rule is the style's 3pt one, the rest
        // are its 1pt one -- the region rule `crate::table_style` pins.
        assert_eq!(
            rule_for(&paint, 0, 0, "b").map(|s| s.local_ext.1),
            Some(38_100)
        );
        assert_eq!(
            rule_for(&paint, 0, 0, "t").map(|s| s.local_ext.1),
            Some(12_700)
        );
        // Header text: the style's white + bold; body text: its black,
        // unbolded.
        assert_eq!(paint.text_runs[0].color, ResolvedColor {
            r: 255,
            g: 255,
            b: 255,
            a: 255
        });
        assert!(paint.run_styles[0].bold, "firstRow authors b=\"on\"");
        assert_eq!(paint.text_runs[2].color, DEFAULT_TEXT_COLOR);
        assert!(!paint.run_styles[2].bold);
    }

    /// A run's own `a:rPr` still beats the style — the style is a
    /// *fallback* tier, not an override.
    #[test]
    fn a_runs_own_colour_and_weight_beat_the_styles() {
        let styles = styles();
        let tbl_pr = format!(
            r#"<a:tblPr firstRow="1"><a:tableStyleId>{MEDIUM_2_ID}</a:tableStyleId></a:tblPr>"#
        );
        let body = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="400000" cy="400000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl>{tbl_pr}<a:tblGrid><a:gridCol w="400000"/></a:tblGrid><a:tr h="400000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:rPr b="0"><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:rPr><a:t>own</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve_with_styles(&body, Some(&styles));
        assert_eq!(
            paint.text_runs[0].color,
            ResolvedColor {
                r: 0x11,
                g: 0x22,
                b: 0x33,
                a: 255
            }
        );
        assert!(
            !paint.run_styles[0].bold,
            "an explicit b=\"0\" must beat the style's own b=\"on\""
        );
    }

    /// A table naming a style id that the deck's own style part does not
    /// declare (or a deck with no style part at all) degrades to exactly
    /// the pre-table-styles render: the built-in black table grid. This is
    /// the property that keeps `gslides_004_table_heavy_3sl.pptx` — which
    /// names no style and ships no `tableStyles.xml` — pixel-identical.
    #[test]
    fn an_unknown_style_id_degrades_to_the_built_in_table_grid() {
        let styles = styles();
        let body = two_by_two_with(
            r#"<a:tblPr firstRow="1"><a:tableStyleId>{NOT-A-REAL-STYLE}</a:tableStyleId></a:tblPr>"#,
            "<a:tcPr/>",
        );
        let with_part = resolve_with_styles(&body, Some(&styles));
        let without_part = resolve_with_styles(&body, None);
        assert_eq!(with_part, without_part);
        assert_eq!(rules_of(&with_part).len(), 12);
        for rule in rules_of(&with_part) {
            assert_eq!(fill_of(&with_part, rule.id), Some(DEFAULT_TEXT_COLOR));
        }
    }

    /// A cell's own directly-authored properties still beat the style's,
    /// side by side: an authored fill and an authored `a:lnT` override
    /// exactly those two things and nothing else.
    #[test]
    fn a_cells_own_fill_and_side_line_beat_the_styles() {
        let styles = styles();
        let body = two_by_two_with(
            &format!(r#"<a:tblPr><a:tableStyleId>{MEDIUM_2_ID}</a:tableStyleId></a:tblPr>"#),
            r#"<a:tcPr><a:solidFill><a:srgbClr val="123456"/></a:solidFill><a:lnT w="19050"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnT></a:tcPr>"#,
        );
        let paint = resolve_with_styles(&body, Some(&styles));
        let c = |r, g, b| Some(ResolvedColor { r, g, b, a: 255 });
        assert_eq!(fill_of(&paint, cells_of(&paint)[0].id), c(0x12, 0x34, 0x56));
        let top = rule_for(&paint, 0, 0, "t").expect("top");
        assert_eq!((top.local_ext.1, fill_of(&paint, top.id)), (19_050, c(255, 0, 0)));
        let left = rule_for(&paint, 0, 0, "l").expect("left");
        assert_eq!(
            (left.local_ext.0, fill_of(&paint, left.id)),
            (12_700, c(255, 255, 255)),
            "the untouched sides stay the style's own white 1pt rule"
        );
    }

    // -----------------------------------------------------------------
    // Gap 5: colour transforms
    // -----------------------------------------------------------------

    /// A cell fill's own LR-A2 transform chain applies — the first slice
    /// read the base colour and dropped every transform, so a tinted or
    /// half-transparent cell painted at full strength. `a:alpha` also
    /// proves the alpha channel survives into `fills`.
    #[test]
    fn a_cell_fills_own_colour_transforms_apply() {
        let paint = resolve(&two_by_two(
            r#"<a:tcPr><a:solidFill><a:srgbClr val="FF0000"><a:alpha val="50000"/></a:srgbClr></a:solidFill></a:tcPr>"#,
        ));
        let fill = fill_of(&paint, cells_of(&paint)[0].id).expect("fill");
        assert_eq!((fill.r, fill.g, fill.b), (255, 0, 0));
        assert!(
            (126..=129).contains(&fill.a),
            "50% alpha must survive onto the resolved fill, got {}",
            fill.a
        );
    }

    /// A cell's own `a:gradFill` resolves into the gradient table rather
    /// than the solid one, sorted by `@pos` and carrying `a:lin@ang` —
    /// byte-for-byte the `a:gradFill` PowerPoint itself writes for a
    /// two-colour vertical cell gradient. And it must be **absent** from
    /// `fills`, since a shape in both would leave the raster layer's own
    /// tie-break deciding.
    #[test]
    fn a_cell_grad_fill_resolves_into_the_gradient_table_and_not_the_solid_one() {
        let paint = resolve(&two_by_two(
            r#"<a:tcPr><a:gradFill flip="none" rotWithShape="1"><a:gsLst><a:gs pos="100000"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="0"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="1"/><a:tileRect/></a:gradFill></a:tcPr>"#,
        ));
        assert_eq!(paint.gradients.len(), 4, "one per cell");
        let (id, grad) = &paint.gradients[0];
        assert_eq!(*id, cells_of(&paint)[0].id);
        assert_eq!(grad.angle_60000ths, 5_400_000, "90 degrees, top to bottom");
        assert_eq!(
            grad.stops.iter().map(|s| s.pos).collect::<Vec<_>>(),
            vec![0, 100_000],
            "stops sort by pos even when authored out of order"
        );
        assert_eq!((grad.stops[0].color.r, grad.stops[0].color.b), (0, 255));
        assert_eq!((grad.stops[1].color.r, grad.stops[1].color.b), (255, 0));
        assert!(
            paint.fills.iter().all(|(fid, _)| fid != id),
            "a gradient cell must not also carry a solid fill"
        );
    }

    /// A `a:gradFill` this slice cannot paint (a radial `a:path` gradient,
    /// or a degenerate one-stop list) still counts as the cell having
    /// authored its own fill — it must NOT silently fall through to the
    /// table style's solid colour underneath.
    #[test]
    fn an_unpaintable_grad_fill_still_suppresses_the_styles_solid_fill() {
        let styles = styles();
        for grad in [
            r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="0000FF"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFF00"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000"/></a:path></a:gradFill>"#,
            r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        ] {
            let body = two_by_two_with(
                &format!(r#"<a:tblPr><a:tableStyleId>{MEDIUM_2_ID}</a:tableStyleId></a:tblPr>"#),
                &format!("<a:tcPr>{grad}</a:tcPr>"),
            );
            let paint = resolve_with_styles(&body, Some(&styles));
            assert!(paint.gradients.is_empty(), "not a paintable gradient");
            assert!(
                paint
                    .fills
                    .iter()
                    .all(|(id, _)| !cells_of(&paint).iter().any(|c| c.id == *id)),
                "no cell may inherit the style's solid fill under its own gradFill"
            );
        }
    }

    /// An explicit `a:tcPr/a:noFill` must beat the table style's own solid
    /// fill — the tri-state that `Option<Option<_>>` exists for.
    #[test]
    fn an_explicit_cell_no_fill_beats_the_styles_solid_fill() {
        let styles = styles();
        let body = two_by_two_with(
            &format!(r#"<a:tblPr><a:tableStyleId>{MEDIUM_2_ID}</a:tableStyleId></a:tblPr>"#),
            "<a:tcPr><a:noFill/></a:tcPr>",
        );
        let paint = resolve_with_styles(&body, Some(&styles));
        for cell in cells_of(&paint) {
            assert_eq!(fill_of(&paint, cell.id), None);
        }
    }

    // -----------------------------------------------------------------
    // Unchanged behavior + REL-REQ-5
    // -----------------------------------------------------------------

    /// Each cell's own text lands on that cell's own id, at its own dense
    /// `(paragraph_index, run_index)` -- and the four texts stay distinct
    /// (an "every cell got the first cell's text" overwrite bug is exactly
    /// what this pins).
    #[test]
    fn each_cells_own_text_lands_on_that_cells_own_id() {
        let paint = resolve(&two_by_two("<a:tcPr/>"));
        assert_eq!(paint.text_runs.len(), 4);
        assert_eq!(paint.run_styles.len(), 4);
        let texts: Vec<&str> = paint.text_runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["A", "B", "C", "D"]);
        for (cell, run) in cells_of(&paint).iter().zip(&paint.text_runs) {
            assert_eq!(run.shape_id, cell.id);
            assert_eq!((run.paragraph_index, run.run_index), (0, 0));
            assert_eq!(run.sz_centipt, DEFAULT_SZ_CENTIPT);
            assert!(!run.glyphs_emu.is_empty(), "the run must actually shape");
        }
        for (id, insets) in &paint.text_insets {
            assert!(cells_of(&paint).iter().any(|c| c.id == *id));
            assert_eq!(insets.l, DEFAULT_CELL_MAR_L_EMU);
            assert_eq!(insets.t, DEFAULT_CELL_MAR_T_EMU);
        }
    }

    /// `@gridSpan`/`@rowSpan` widen the spanning cell; the `@hMerge`/
    /// `@vMerge` continuation cells paint nothing of their own.
    #[test]
    fn grid_span_widens_the_spanning_cell_and_h_merge_continuations_paint_nothing() {
        let body = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="400000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="400000"/><a:gridCol w="500000"/></a:tblGrid><a:tr h="400000"><a:tc gridSpan="2"><a:txBody><a:bodyPr/><a:p><a:r><a:t>wide</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc hMerge="1"><a:txBody><a:bodyPr/><a:p><a:r><a:t>ghost</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&body);
        assert_eq!(cells_of(&paint).len(), 1, "only the spanning cell paints");
        assert_eq!(cells_of(&paint)[0].local_ext, (900_000, 400_000));
        let texts: Vec<&str> = paint.text_runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(
            texts,
            vec!["wide"],
            "the hMerge continuation's own text must not paint"
        );
    }

    /// A `p:graphicFrame` whose `@uri` is some *other* graphic type is
    /// untouched — this module widens nothing beyond the table URI.
    #[test]
    fn a_non_table_graphic_frame_contributes_nothing() {
        let body = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1000" cy="1000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><a:tbl><a:tblGrid><a:gridCol w="1000"/></a:tblGrid><a:tr h="1000"><a:tc><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#;
        assert_eq!(resolve(body), SlideTablePaint::default());
    }

    /// REL-REQ-5, adversarial input: a table whose `a:graphicData` claims
    /// the table URI but holds no `a:tbl`, one with an empty `a:tblGrid`,
    /// one with a wildly out-of-range `@gridSpan`, and one whose only cell
    /// is a one-EMU-wide column holding a long word (the degenerate wrap
    /// width row growth has to survive) must each degrade rather than
    /// panicking.
    #[test]
    fn malformed_tables_degrade_without_panicking() {
        let no_tbl = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"/></a:graphic></p:graphicFrame>"#
        );
        assert_eq!(resolve(&no_tbl), SlideTablePaint::default());

        let empty_grid = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid/><a:tr h="10"><a:tc><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        assert_eq!(resolve(&empty_grid), SlideTablePaint::default());

        let huge_span = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1000" cy="1000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="1000"/></a:tblGrid><a:tr h="1000"><a:tc gridSpan="4294967295" rowSpan="4294967295"><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&huge_span);
        assert_eq!(cells_of(&paint).len(), 1);
        assert_eq!(
            cells_of(&paint)[0].local_ext,
            (1000, 1000),
            "an out-of-range span clamps to the authored grid, never past it"
        );

        let hairline_column = format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="1"/></a:tblGrid><a:tr h="1"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Supercalifragilisticexpialidocious and more words besides</a:t></a:r></a:p></a:txBody><a:tcPr anchor="ctr"/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&hairline_column);
        assert_eq!(cells_of(&paint).len(), 1);
        assert!(
            cells_of(&paint)[0].local_ext.1 > 1,
            "the row must have grown for its own content, not stayed at 1 EMU"
        );
    }
}
