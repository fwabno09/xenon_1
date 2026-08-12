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
//! plus that cell's own `strokes`/`fills`/`widths`/`text_runs`/
//! `run_styles`/`text_insets` entries, keyed by a derived per-cell
//! [`ObjectId`]. `crate::render::resolve_slide_scene_with_theme` appends
//! them to the vectors it already builds, so **every** downstream step —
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
//! # Scope — what this module does NOT do
//!
//! Deliberately narrow, and each of these is a real, visible gap, not a
//! rounding error:
//!
//! - **No table styles.** `a:tblPr@tableStyleId` is not dereferenced (this
//!   engine has no `tableStyles.xml` reader at all), so banding
//!   (`@bandRow`/`@bandCol`), first/last row/column emphasis
//!   (`@firstRow`/`@lastRow`/`@firstCol`/`@lastCol`), and every
//!   style-supplied fill/border/text-property is absent. What every cell
//!   gets instead is the built-in **"No Style, Table Grid"** default —
//!   a hairline border in the `tx1` scheme slot on all four sides — which
//!   is exactly correct for a table that names no style (the common case
//!   for tool-generated decks, and what a real PowerPoint PNG export of
//!   this repo's own `gslides_004_table_heavy_3sl.pptx` fixture shows:
//!   1px black rules, no fill), and a documented approximation for one
//!   that does.
//! - **No row growth to fit content.** Row heights come straight from
//!   `a:tr@h`; real PowerPoint treats that as a *minimum* and grows a row
//!   whose text overflows. A cell with more text than its authored height
//!   holds will therefore overlap the row below rather than pushing it
//!   down.
//! - **No vertical anchor.** `a:tcPr@anchor` (`ctr`/`b`) is not read;
//!   every cell's text starts at its own top inset, ECMA's own `t`
//!   default.
//! - **Per-side border properties collapse to one.** A cell paints as a
//!   single stroked rectangle, so `a:lnL`/`a:lnR`/`a:lnT`/`a:lnB` cannot
//!   be honored independently — see [`cell_border`] for the exact,
//!   deliberately conservative collapse rule. `a:lnTlToBr`/`a:lnBlToTr`
//!   (the diagonals) are not read at all.
//! - **Cell fill is direct-`a:solidFill` only.** `a:gradFill`/`a:blipFill`/
//!   `a:pattFill` inside `a:tcPr`, and `a:tcPr@noFill`, all resolve to "no
//!   fill" — the same "absent = no paint, never a fabricated default"
//!   posture [`crate::render::SlideSceneWithFills::fills`] already takes.
//! - **Cell text is `a:r` only.** `a:fld` (slide-number/date fields) and
//!   `a:br` contribute nothing; `a:pPr@algn` and every list/bullet
//!   property are not read (cell text is always left-aligned, unbulleted).
//!   Run properties are read directly off `a:rPr` (`@sz`/`@b`/`@i` and a
//!   direct `a:solidFill` color) with no style-chain resolution.
//! - **Merged cells are skipped, not spanned-over.** `@gridSpan`/`@rowSpan`
//!   *are* honored (the spanning cell gets the full merged box), and the
//!   continuation cells `@hMerge`/`@vMerge` mark are correctly not painted
//!   — but a malformed span that runs off the end of the grid is clamped,
//!   never trusted (REL-REQ-5).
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

use xenon_layout::color::ResolvedColor;
use xenon_layout::scene::{ResolvedScene, ResolvedShape};
use xenon_layout::shape::{RustybuzzShaper, ShapedGlyphEmu, Shaper};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{GraphicFrame, ShapeNode, ShapeTree};
use xenon_raster::backend::TextDecoration;
use xenon_raster::glyph::font_summary;
use xenon_xml::rawtree::{RawKind, RawTree};
use xenon_xml::text::{attr_value, element_text};

use crate::fonts::{FontFamily, CARLITO_REGULAR};
use crate::text::{
    ResolvedRunStyle, ResolvedTextRun, TextInsets, DEFAULT_SZ_CENTIPT, DEFAULT_TEXT_COLOR,
};
use crate::theme::{resolve_scheme_color_name, ClrMap, ColorScheme};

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
const TABLE_GRID_HAIRLINE_EMU: i64 = 9_525;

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
    /// that paints anything: a cell whose own `a:tcPr/a:solidFill`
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
    /// defaulted to its ECMA value.
    pub text_insets: Vec<(ObjectId, TextInsets)>,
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
/// `a:schemeClr` references in cell fills, borders and run colors.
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
) -> SlideTablePaint {
    let mut out = SlideTablePaint::default();
    // The bundled font never varies within a call (Carlito, this crate's
    // own narrow-slice posture -- same as `resolve_slide_text_runs_inner`),
    // so its upem is read once up front rather than once per run.
    let (upem, _glyph_count) = font_summary(CARLITO_REGULAR).unwrap_or((0, 0));
    collect_tables(
        &tree.shapes,
        raw,
        scene,
        part_name,
        clr_map,
        scheme,
        upem,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn collect_tables(
    nodes: &[ShapeNode],
    raw: &RawTree,
    scene: &ResolvedScene,
    part_name: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    upem: u16,
    out: &mut SlideTablePaint,
) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                if gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == TABLE_GRAPHIC_DATA_URI)
                {
                    expand_table_frame(gf, raw, scene, part_name, clr_map, scheme, upem, out);
                }
            }
            ShapeNode::Group(g) => collect_tables(
                &g.children,
                raw,
                scene,
                part_name,
                clr_map,
                scheme,
                upem,
                out,
            ),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// One frame's expansion. Every early return here is a "this table
/// contributes nothing" degrade, never an error the caller has to handle.
#[allow(clippy::too_many_arguments)]
fn expand_table_frame(
    gf: &GraphicFrame,
    raw: &RawTree,
    scene: &ResolvedScene,
    part_name: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    upem: u16,
    out: &mut SlideTablePaint,
) {
    // The frame's own already-resolved geometry: its composed transform
    // (every ancestor group's remap/rotation already folded in) and the
    // local-frame box that transform expects as input. Reusing the scene
    // entry rather than re-reading `gf.xfrm` is what makes a table inside
    // a rotated/nested group land correctly for free.
    let Some(frame) = scene.shapes.iter().find(|s| s.id == gf.id) else {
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
    // Running top edge of each row, relative to the frame's own local
    // origin -- prefix sums, integer EMU throughout (no floats: ARCH's
    // integer-EMU rule; `round_emu` is the one rounding site and no
    // rounding happens here at all).
    let mut row_top = Vec::with_capacity(rows.len() + 1);
    let mut acc: i64 = 0;
    for &(h, _) in &rows {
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

    let frame_key = ObjectId::shape_key(part_name, gf.cnvpr_id);
    let border = table_default_border(clr_map, scheme);
    // Rules are accumulated separately and appended after every cell of
    // *this* table, so a later cell's own fill can never cover an earlier
    // cell's rule (see `SlideTablePaint::shapes`' own doc comment).
    let mut rules: Vec<ResolvedShape> = Vec::new();
    let mut rule_fills: Vec<(ObjectId, ResolvedColor)> = Vec::new();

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
            col = col_end.max(col + 1);
            if w <= 0 || h <= 0 {
                continue;
            }

            let id = cell_object_id(&frame_key, r, col_end.saturating_sub(1));
            out.shapes.push(cell_shape(id, frame, x, y, w, h));

            let tc_pr = first_child_named(raw, tc, b"tcPr");
            out.text_insets.push((id, cell_insets(raw, tc_pr)));
            if let Some(fill) = tc_pr.and_then(|n| cell_fill(raw, n, clr_map, scheme)) {
                out.fills.push((id, fill));
            }
            if let Some((color, width)) = cell_border(raw, tc_pr, clr_map, scheme, border) {
                push_cell_rules(
                    &frame_key,
                    frame,
                    (r, col_end.saturating_sub(1)),
                    (x, y, w, h),
                    color,
                    width,
                    &mut rules,
                    &mut rule_fills,
                );
            }
            collect_cell_text(raw, tc, id, clr_map, scheme, upem, out);
        }
    }
    out.shapes.append(&mut rules);
    out.fills.append(&mut rule_fills);
}

/// Emit one cell's four grid rules as **solid-filled, one-border-width-
/// thick rectangles** centered on the cell's own four edges.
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
/// # Overlap is intentional and idempotent
///
/// Adjacent cells each emit the rule along their shared edge, so interior
/// rules get painted twice. With an opaque fill that is a no-op (unlike a
/// stroke, where two 50%-covered passes composite to 75% and visibly
/// over-darken the interior rules — the second measured bug this design
/// removes). A *translucent* authored border colour would double up; that
/// is a real, disclosed edge case, not an oversight.
#[allow(clippy::too_many_arguments)]
fn push_cell_rules(
    frame_key: &str,
    frame: &ResolvedShape,
    (row, col): (usize, usize),
    (x, y, w, h): (i64, i64, i64, i64),
    color: ResolvedColor,
    border_w: i64,
    rules: &mut Vec<ResolvedShape>,
    fills: &mut Vec<(ObjectId, ResolvedColor)>,
) {
    // Integer-floored halving on purpose -- see this function's own doc
    // comment for why the low edge must land a hair above `edge - 0.5px`
    // rather than exactly on it.
    let half = border_w / 2;
    let sides: [(&str, i64, i64, i64, i64); 4] = [
        // (side tag, x, y, w, h) -- each rule is extended by half a border
        // width past both ends of its own edge, which is what a mitred
        // rectangle stroke would have covered, so the four corners come
        // out solid rather than notched.
        ("t", x - half, y - half, w.saturating_add(border_w), border_w),
        (
            "b",
            x - half,
            y.saturating_add(h) - half,
            w.saturating_add(border_w),
            border_w,
        ),
        ("l", x - half, y - half, border_w, h.saturating_add(border_w)),
        (
            "r",
            x.saturating_add(w) - half,
            y - half,
            border_w,
            h.saturating_add(border_w),
        ),
    ];
    for (tag, rx, ry, rw, rh) in sides {
        if rw <= 0 || rh <= 0 {
            continue;
        }
        let id = rule_object_id(frame_key, row, col, tag);
        rules.push(cell_shape(id, frame, rx, ry, rw, rh));
        fills.push((id, color));
    }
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
fn cell_shape(
    id: ObjectId,
    frame: &ResolvedShape,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
) -> ResolvedShape {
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

/// `(row height EMU, `a:tr` node index)` for each row, in document order.
/// A row with an absent/unparseable/non-positive `@h` is kept with height
/// `0`: ECMA makes `@h` required, but a zero-height row is a legal (if
/// degenerate) authoring, and dropping the row outright would silently
/// shift every later row upward — a content-losing "fix" this project's
/// own standing rules forbid.
fn table_rows(raw: &RawTree, tbl: usize) -> Vec<(i64, usize)> {
    children_named(raw, tbl, b"tr")
        .map(|n| (attr_i64(raw, n, b"h").unwrap_or(0).max(0), n))
        .collect()
}

/// The built-in "No Style, Table Grid" border every cell falls back to:
/// the `tx1` scheme slot through this deck's own clrMap/theme, or opaque
/// black when neither resolves. See this module's own doc comment for why
/// this is a *resolved default* rather than a fabricated one.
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

/// One cell's `(border color, border width EMU)`, or `None` for "paint no
/// border at all".
///
/// **The collapse rule, stated exactly** (this module's own doc comment
/// names it as a real gap): a cell paints as a single stroked rectangle,
/// so ECMA's four independent side lines have to become one. The rule is
/// deliberately conservative in both directions:
///
/// - if **every** authored side line is an explicit `a:noFill`, and at
///   least one side is authored at all, the cell paints no border (an
///   author who switched all four borders off gets no border — never a
///   fabricated grid over their intent);
/// - otherwise, if any side authors a resolvable `a:solidFill`, the
///   **first** such side (document order `lnL`, `lnR`, `lnT`, `lnB`) wins
///   for all four, together with that side's own `a:ln@w` when present;
/// - otherwise (the overwhelmingly common case — an empty or absent
///   `a:tcPr`) the table-grid `default` at [`TABLE_GRID_HAIRLINE_EMU`].
///
/// A cell that authors, say, only a bottom rule therefore gets that rule
/// on all four sides. That is visibly wrong for such a cell and is exactly
/// why it is written down here rather than glossed as "borders supported".
fn cell_border(
    raw: &RawTree,
    tc_pr: Option<usize>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    default: ResolvedColor,
) -> Option<(ResolvedColor, i64)> {
    let Some(tc_pr) = tc_pr else {
        return Some((default, TABLE_GRID_HAIRLINE_EMU));
    };
    let sides: [&[u8]; 4] = [b"lnL", b"lnR", b"lnT", b"lnB"];
    let mut authored = 0usize;
    let mut all_no_fill = true;
    let mut first_solid: Option<(ResolvedColor, i64)> = None;
    for side in sides {
        let Some(ln) = first_child_named(raw, tc_pr, side) else {
            continue;
        };
        authored += 1;
        if let Some(color) = solid_fill_color(raw, ln, clr_map, scheme) {
            all_no_fill = false;
            if first_solid.is_none() {
                let w = attr_i64(raw, ln, b"w")
                    .filter(|&w| w > 0)
                    .unwrap_or(TABLE_GRID_HAIRLINE_EMU);
                first_solid = Some((color, w));
            }
        } else if first_child_named(raw, ln, b"noFill").is_none() {
            // Authored, but neither a resolvable solid fill nor an
            // explicit noFill (e.g. a gradient or pattern line, or a
            // `a:lnRef`-style reference this module does not follow) --
            // not evidence the author wanted *no* border.
            all_no_fill = false;
        }
    }
    if authored > 0 && all_no_fill {
        return None;
    }
    Some(first_solid.unwrap_or((default, TABLE_GRID_HAIRLINE_EMU)))
}

/// One cell's own direct `a:tcPr/a:solidFill` color, or `None`. Every
/// other `EG_FillProperties` choice (`a:gradFill`, `a:blipFill`,
/// `a:pattFill`, `a:grpFill`) and an explicit `a:noFill` all resolve to
/// `None` — "paint no fill", the same absent-means-absent posture the
/// shape fill resolver already takes.
fn cell_fill(
    raw: &RawTree,
    tc_pr: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    solid_fill_color(raw, tc_pr, clr_map, scheme)
}

/// `<parent>/a:solidFill/{a:srgbClr@val | a:schemeClr@val}` -> a concrete
/// color. Deliberately does **not** apply `a:solidFill`'s own child color
/// transforms (`a:lumMod`, `a:alpha`, …): this module's first slice reads
/// the base color only, so a transformed cell color renders at its
/// untransformed base rather than not at all.
fn solid_fill_color(
    raw: &RawTree,
    parent: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let solid = first_child_named(raw, parent, b"solidFill")?;
    if let Some(srgb) = first_child_named(raw, solid, b"srgbClr") {
        if let Some(hex) = attr_str(raw, srgb, b"val") {
            if let Some(c) = parse_srgb_hex(&hex) {
                return Some(c);
            }
        }
    }
    let sch = first_child_named(raw, solid, b"schemeClr")?;
    let name = attr_str(raw, sch, b"val")?;
    let rgb = resolve_scheme_color_name(&name, clr_map, scheme)?;
    Some(ResolvedColor {
        r: rgb.r,
        g: rgb.g,
        b: rgb.b,
        a: 255,
    })
}

/// `"RRGGBB"` -> [`ResolvedColor`]. `None` for any other length or a
/// non-hex digit — never a partially-parsed color.
fn parse_srgb_hex(hex: &str) -> Option<ResolvedColor> {
    if hex.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(ResolvedColor {
        r: u8::try_from((v >> 16) & 0xFF).ok()?,
        g: u8::try_from((v >> 8) & 0xFF).ok()?,
        b: u8::try_from(v & 0xFF).ok()?,
        a: 255,
    })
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
fn collect_cell_text(
    raw: &RawTree,
    tc: usize,
    id: ObjectId,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    upem: u16,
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
            let sz_centipt = r_pr
                .and_then(|n| attr_i64(raw, n, b"sz"))
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(DEFAULT_SZ_CENTIPT);
            let color = r_pr
                .and_then(|n| solid_fill_color(raw, n, clr_map, scheme))
                .unwrap_or(DEFAULT_TEXT_COLOR);
            let bold = r_pr.is_some_and(|n| attr_bool(raw, n, b"b"));
            let italic = r_pr.is_some_and(|n| attr_bool(raw, n, b"i"));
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
                .map(|g| g.to_emu(i64::from(sz_centipt), upem))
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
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
        let scene =
            xenon_layout::scene::resolve_scene(&lifted.tree, 12_192_000, 6_858_000);
        (lifted.tree, raw, scene)
    }

    /// A 2x2 table at a known offset with known column/row sizes.
    fn two_by_two(tc_pr: &str) -> String {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 2"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="100000" y="200000"/><a:ext cx="900000" cy="400000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="400000"/><a:gridCol w="500000"/></a:tblGrid>
<a:tr h="100000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>A</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>B</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc></a:tr>
<a:tr h="300000"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>C</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>D</a:t></a:r></a:p></a:txBody>{tc_pr}</a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        )
    }

    fn resolve(body: &str) -> SlideTablePaint {
        let (tree, raw, scene) = fixture(body);
        resolve_slide_tables(
            &tree,
            &raw,
            &scene,
            PART,
            &ClrMap::default(),
            &ColorScheme::default(),
        )
    }

    /// Cells come first in [`SlideTablePaint::shapes`], rules after, and
    /// there is exactly one `text_insets` entry per painted cell — so the
    /// insets count is the split point between the two halves.
    fn cells_of(paint: &SlideTablePaint) -> &[ResolvedShape] {
        &paint.shapes[..paint.text_insets.len()]
    }

    /// [`cells_of`]'s complement: every grid rule, in emission order
    /// (per cell: top, bottom, left, right).
    fn rules_of(paint: &SlideTablePaint) -> &[ResolvedShape] {
        &paint.shapes[paint.text_insets.len()..]
    }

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
                ((100_000, 200_000), (400_000, 100_000)),
                ((500_000, 200_000), (500_000, 100_000)),
                ((100_000, 300_000), (400_000, 300_000)),
                ((500_000, 300_000), (500_000, 300_000)),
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

    /// The built-in table-grid default: a cell with an empty `a:tcPr` gets
    /// four hairline rules of its own, and no fill.
    #[test]
    fn an_unstyled_cell_gets_the_table_grid_hairline_rules_and_no_fill() {
        let paint = resolve(&two_by_two("<a:tcPr/>"));
        let rules = rules_of(&paint);
        assert_eq!(rules.len(), 16, "four cells x four rules each");
        // Every rule is exactly one border width thick on its own axis,
        // and carries the resolved border color as a *fill* (see
        // `push_cell_rules` for why a fill and not a stroke).
        for rule in rules {
            let (w, h) = rule.local_ext;
            assert!(
                w == TABLE_GRID_HAIRLINE_EMU || h == TABLE_GRID_HAIRLINE_EMU,
                "a rule must be one border width thick: {rule:?}"
            );
            assert_eq!(
                paint
                    .fills
                    .iter()
                    .find(|(id, _)| *id == rule.id)
                    .map(|&(_, c)| c),
                Some(DEFAULT_TEXT_COLOR),
                "no clrMap/theme -> the tx1 fallback, opaque black"
            );
        }
        assert_eq!(
            paint.fills.len(),
            16,
            "this fixture authors no cell fill; only the rules may carry one"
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
        let top = rules_of(&paint)[0];
        assert_eq!(top.local_off, (100_000 - half, 200_000 - half));
        assert_eq!(
            top.local_ext,
            (400_000 + TABLE_GRID_HAIRLINE_EMU, TABLE_GRID_HAIRLINE_EMU)
        );
        let left = rules_of(&paint)[2];
        assert_eq!(left.local_off, (100_000 - half, 200_000 - half));
        assert_eq!(
            left.local_ext,
            (TABLE_GRID_HAIRLINE_EMU, 100_000 + TABLE_GRID_HAIRLINE_EMU)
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
            assert_eq!(
                paint
                    .fills
                    .iter()
                    .find(|(id, _)| *id == cell.id)
                    .map(|&(_, c)| c),
                Some(expected)
            );
        }
        assert_eq!(rules_of(&paint).len(), 16, "rules still painted");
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
        assert_eq!(
            cells_of(&paint).len(),
            4,
            "the cells themselves still exist"
        );
    }

    /// An authored side line's own color and width win over the grid
    /// default (collapsed onto all four sides -- see [`cell_border`]).
    #[test]
    fn an_authored_side_lines_color_and_width_win_over_the_grid_default() {
        let paint = resolve(&two_by_two(
            r#"<a:tcPr><a:lnL w="38100"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnL></a:tcPr>"#,
        ));
        let red = ResolvedColor {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        let rules = rules_of(&paint);
        assert_eq!(rules.len(), 16);
        for rule in rules {
            let (w, h) = rule.local_ext;
            assert!(
                w == 38_100 || h == 38_100,
                "the authored 3pt width must be the rule thickness: {rule:?}"
            );
            assert_eq!(
                paint
                    .fills
                    .iter()
                    .find(|(id, _)| *id == rule.id)
                    .map(|&(_, c)| c),
                Some(red)
            );
        }
    }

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
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="100000"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_GRAPHIC_DATA_URI}"><a:tbl><a:tblGrid><a:gridCol w="400000"/><a:gridCol w="500000"/></a:tblGrid><a:tr h="100000"><a:tc gridSpan="2"><a:txBody><a:bodyPr/><a:p><a:r><a:t>wide</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc hMerge="1"><a:txBody><a:bodyPr/><a:p><a:r><a:t>ghost</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
        );
        let paint = resolve(&body);
        assert_eq!(cells_of(&paint).len(), 1, "only the spanning cell paints");
        assert_eq!(cells_of(&paint)[0].local_ext, (900_000, 100_000));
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
    /// and one with a wildly out-of-range `@gridSpan` must each degrade to
    /// "nothing extra painted" (or a clamped box) rather than panicking.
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
    }
}
