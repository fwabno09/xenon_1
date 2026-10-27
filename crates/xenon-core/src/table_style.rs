//! `ppt/tableStyles.xml` (`a:tblStyleLst`) — table cell **fill** resolution
//! for `a:tbl` cells (ECMA-376's `CT_TableStyleList`/`CT_TableStyle`/
//! `CT_TableStyleCellStyle`/`CT_TableCellStyle`, §20.1.4.2.20 and
//! neighbors). [`crate::table`]'s own module doc comment has always listed
//! `a:tblPr@firstRow`/`@bandRow`/`a:tableStyleId` and the `tblStyleLst`
//! part itself as "explicitly not read" — this module is that follow-up:
//! parse the part, resolve which of a style's thirteen named "parts"
//! (`a:wholeTbl`/`a:band1H`/`a:band2H`/`a:band1V`/`a:band2V`/`a:firstRow`/
//! `a:lastRow`/`a:firstCol`/`a:lastCol`/`a:nwCell`/`a:neCell`/`a:swCell`/
//! `a:seCell`) apply to a given cell, and layer their `a:tcStyle/a:fill`
//! choices into one effective color.
//!
//! **Scope, stated plainly (mirrors [`crate::table`]'s own posture)**:
//! only `a:tcStyle/a:fill`'s `a:solidFill`/`a:noFill` choices resolve —
//! `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`, wherever authored
//! (table style part or a cell's own direct `a:tcPr/a:fill`), are
//! recognized as *present* but degrade to "this layer has no fill
//! opinion" (falls through to whatever the next-lower layer already
//! resolved), never a wrong solid guess. `a:tcTxStyle` (per-part text
//! color/bold/font) is not read at all — out of this slice's scope per
//! the task that motivated it.
//!
//! **The layering rule** (ECMA does not spell out a priority order in the
//! schema itself; this is the same "most specific wins, banding below
//! first/last, corners above everything" convention real renderers use —
//! see the doc comment on [`resolve_cell_fill`] for the exact, documented
//! order this module applies): `wholeTbl` is the base every cell starts
//! from; column banding, then row banding, then `firstCol`/`lastCol`,
//! then `firstRow`/`lastRow`, then the four corner cells layer on top in
//! that order, each only when its own `a:tblPr` flag is set **and** the
//! cell is actually in that position — a layer with no fill opinion of
//! its own (no `a:tcStyle` at all, a `a:tcStyle` with no `a:fill` child,
//! or an unsupported fill kind) leaves the color already accumulated from
//! lower layers untouched, it never resets to "no fill." A cell's own
//! direct `a:tcPr/a:fill` ([`crate::table::DirectFill`]) — read in
//! [`crate::table`], not here — outranks every one of these layers
//! (ECMA's ordinary "explicit beats inherited" rule, the same pattern
//! this engine already applies for shape fills, line colors, and every
//! other placeholder-chain-eligible property).
//!
//! **`a:tableStyleId` resolution** ([`TableStyleList::style_for`]): a
//! table references its style by GUID (`a:tblPr/a:tableStyleId`'s own
//! text content); `a:tblStyleLst@def` is the list's own documented
//! fallback default. This module treats `def` as the resolution target
//! both when `a:tableStyleId` is absent entirely and when it names an id
//! the list doesn't contain — ECMA does not spell out the "absent"
//! case explicitly, but `def`'s own stated purpose ("the default table
//! style for this list") reads naturally as covering exactly that case
//! too, and it is the only reading that lets a `a:tblPr` with no
//! `a:tableStyleId` at all still resolve *some* style, matching real
//! PowerPoint's own visible behavior (an inserted table is never
//! unstyled). Recorded here as a documented judgement call, not an ECMA
//! quotation.
//!
//! **An entry can also resolve to "not in the list at all," on purpose**
//! ([`read_table_style_entry`]/[`tc_tx_style_uses_unsupported_font_choice`]'s
//! own doc comments have the full account): a `a:tblStyle` whose
//! `a:tcTxStyle` uses the schema-legal-but-corpus-rare `a:font` choice
//! (rather than `a:fontRef`) anywhere in it — the exact construct real
//! Apache POI's own bug 68703 throws on, and the exact construct the one
//! fixture that bug's own regression test comes from turns out to be the
//! only corpus file that uses — is never inserted into
//! [`TableStyleList::entries`], so [`TableStyleList::style_for`] resolves
//! it exactly like an absent/unknown id (falls to `def`; `None` if `def`
//! is that same excluded entry, or names nothing else). A confirmed real
//! PowerPoint render of that exact fixture shows none of that table's
//! cells painted with any of its style's colors, including parts
//! (`wholeTbl`'s own fill) this module already parses without any issue
//! of its own — evidence that whatever real PowerPoint does with this
//! specific construct discards the whole entry, not just the offending
//! part.
//!
//! **Solid-fill color resolution** reuses this crate's existing
//! `schemeClr`/`srgbClr`/`sysClr`/`prstClr` + LR-A2 transform-chain
//! machinery ([`crate::theme::resolve_scheme_color_name`] +
//! [`xenon_layout::color::apply_color_transforms`]) — the same functions
//! every shape fill already resolves through, applied here to a
//! structurally-parsed [`RawTree`] node (this part's own root element)
//! rather than a raw `UnknownBag` byte span, since `ppt/tableStyles.xml`
//! is a real top-level part this engine already parses in full via
//! [`xenon_model::package::Part::xml`] (the same posture
//! [`crate::theme::read_color_scheme`] already has for `ppt/theme/
//! theme1.xml`) — unlike `p:spPr`'s untyped fill choices, which only ever
//! arrive as a raw byte span ([`crate::theme::color_ref_in`]'s own
//! text-scanning reason for existing at all).

use xenon_layout::color::{apply_color_transforms, ColorTransformOp, ResolvedColor};
use xenon_model::package::Package;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::theme::{
    color_transform_ops_from_children, parse_hex_rgb, preset_color_rgb, resolve_scheme_color_name,
    ClrMap, ColorScheme, FillColorRef, FillRef,
};

/// One table-style "part"'s own resolved fill opinion — [`None`] means
/// this part authors no `a:tcStyle/a:fill` choice this module resolves at
/// all (absent `a:tcStyle`, absent `a:fill`, or a fill kind out of scope,
/// see the module doc comment): [`resolve_cell_fill`] leaves whatever
/// lower layer already resolved untouched when it hits `None` here,
/// rather than clearing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellFillChoice {
    /// `a:tcStyle/a:fill/a:solidFill` — a real color to resolve.
    Solid(FillRef),
    /// `a:tcStyle/a:fill/a:noFill` — an explicit "clear whatever the
    /// lower layer resolved" instruction, distinct from "this layer has
    /// no opinion" (`None`, above).
    NoFill,
    /// `a:tcStyle/a:fillRef` (or a `a:tcBdr` edge's `a:lnRef`) —
    /// `CT_StyleMatrixReference`: a **1-based index** into one of the
    /// theme's own `a:fmtScheme` lists plus the color that substitutes
    /// for `a:schemeClr val="phClr"` inside the indexed entry. This is a
    /// sibling *choice* of `a:fill`/`a:ln`, not a variation on it — a
    /// part authors one or the other, never both.
    MatrixRef {
        /// Which `a:fmtScheme` list `idx` indexes into.
        matrix: StyleMatrix,
        /// `@idx`, verbatim: ECMA numbers these from 1, and reserves `0`
        /// for "no fill"/"no line" — [`resolve_style_matrix_ref`] maps
        /// `0` to [`None`] (no color) rather than to a list entry.
        idx: u32,
        /// The reference's own `EG_ColorChoice` child — the `phClr`
        /// substitute. `None` when the reference authors no color at all
        /// (legal; the indexed entry then has nothing to substitute and
        /// this module resolves nothing rather than guessing).
        color: Option<FillRef>,
    },
}

/// Which of the theme's two `a:fmtScheme` style-matrix lists a
/// [`CellFillChoice::MatrixRef`] indexes into — `a:fillRef` names the
/// fill list, a `a:tcBdr` edge's `a:lnRef` the line list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleMatrix {
    /// `a:themeElements/a:fmtScheme/a:fillStyleLst`.
    Fill,
    /// `a:themeElements/a:fmtScheme/a:lnStyleLst`.
    Line,
}

/// The theme's own `a:fmtScheme` style matrix, reduced to exactly what a
/// table style's `a:fillRef`/`a:lnRef` can index into.
///
/// **Deliberately narrow, in the same "recognized but not resolved"
/// posture this module already takes for fills**: a `a:fillStyleLst`
/// entry that is not a plain `a:solidFill` (the Office themes' entries 2
/// and 3 are `a:gradFill`s) is stored as [`None`] — "this index resolves
/// to no color I can paint", which leaves the referencing layer with no
/// opinion rather than a wrong solid guess. Same for a `a:lnStyleLst`
/// `a:ln` whose fill is a gradient.
///
/// [`Default`] (both lists empty) is the honest degrade for a package
/// with no theme part at all: every index misses, so every `a:fillRef`/
/// `a:lnRef` layer expresses no opinion, exactly as before this type
/// existed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleMatrixLists {
    /// `a:fillStyleLst`'s entries in document order (index 0 here is
    /// ECMA's `idx="1"`).
    fills: Vec<Option<FillRef>>,
    /// `a:lnStyleLst`'s entries in document order, each the `a:ln`'s own
    /// solid-fill color plus its `@w` in EMU.
    lines: Vec<Option<(FillRef, i64)>>,
}

/// One `a:tblStyle` child part (`a:wholeTbl`, `a:band1H`, …) — this
/// slice's narrow scope is just its fill choice; `a:tcTxStyle`/`a:tcBdr`
/// are not read (out of scope, see module doc comment).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TableStylePart {
    fill: Option<CellFillChoice>,
    /// `a:tcStyle/a:tcBdr`'s own six edges, indexed by
    /// [`BorderEdge`]. `None` = this part expresses no opinion about that
    /// edge and leaves whatever a lower layer resolved alone (the same
    /// "no opinion" vs "explicit clear" distinction [`CellFillChoice`]
    /// already draws for fills).
    bdr: [Option<BorderChoice>; BORDER_EDGES],
    /// `a:tcTxStyle` — this part's own opinion about cell *text*.
    tx: TableStyleTextStyle,
}

/// One part's `a:tcTxStyle`: the cell-text color/weight/slant a table
/// style contributes, under a run's own directly-authored `a:rPr` and
/// above nothing (a cell with no run-level opinion takes this one).
///
/// **Scope**: `@b`/`@i` (`ST_OnOffStyleType`, whose third value `def`
/// means "no opinion" and so parses to [`None`], not `false`) and the
/// element's own direct `EG_ColorChoice` child. `a:fontRef`'s themed
/// *typeface* index is deliberately not read — this engine selects the
/// face elsewhere, and `a:fontRef`'s own nested color is the fallback
/// color for the font reference, not the cell text color, so reading it
/// here would paint the wrong thing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TableStyleTextStyle {
    /// The direct color choice, if this part authors one.
    color: Option<FillRef>,
    /// `@b`: `Some(true)` for `on`, `Some(false)` for `off`, `None` for
    /// `def`/absent.
    bold: Option<bool>,
    /// `@i`, same tri-state.
    italic: Option<bool>,
}

/// One part's `a:tcTxStyle` -> [`TableStyleTextStyle`]. `a:tcTxStyle` is
/// a direct child of the named part (`a:wholeTbl`/`a:firstRow`/…),
/// sibling of `a:tcStyle` — not nested inside it.
///
/// **The colour is read only when it is a `a:schemeClr`**; a literal
/// `a:srgbClr`/`a:sysClr`/`a:prstClr` there is recognized and left
/// unapplied. That is narrower than the schema, and it is a stand-in for
/// a mechanism this engine does not implement, stated plainly rather
/// than dressed up as the rule itself:
///
/// PowerPoint ships its own definitions of the ~74 **built-in** table
/// styles and appears to use them in preference to whatever a file's own
/// `a:tblStyle` body says for those GUIDs.
/// `poi_table-with-different-font-colors.pptx` is the proof: its
/// `ppt/tableStyles.xml` entry for `{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}`
/// ("Medium Style 2 - Accent 1", a built-in id) has been hand-edited to
/// author `firstRow` text as `FFFF00`, `lastRow` as `0000FF`, `band2H`
/// as `00FFFF` and `wholeTbl` as `777777` — and real PowerPoint's own
/// export of that slide paints the header **white**, the body **black**,
/// and the last row **white**: exactly the stock definition's own
/// `lt1`/`dk1`, none of the file's four colours. Meanwhile
/// `poi_table-with-theme.pptx` references `{69012ECD-…}` ("Light Style 2
/// - Accent 1", also built-in) whose file body *does* match stock, and
/// PowerPoint paints its `firstRow` `a:schemeClr val="bg1"` white — so
/// `a:tcTxStyle` colour is genuinely applied, it is only this file's
/// substituted values that are not.
///
/// Implementing the real rule needs the built-in style table, which is a
/// ticket of its own. Every stock definition expresses its text colour as
/// a scheme reference and never as a literal, so "scheme only" separates
/// the two fixtures exactly, on every pixel measured, without inventing a
/// table of colours. It is a proxy: a file that substitutes one *scheme*
/// colour for another inside a built-in style would still be followed
/// here, and would still be wrong. No corpus file does.
fn read_tc_tx_style(tree: &RawTree, part_node: usize) -> TableStyleTextStyle {
    let mut out = TableStyleTextStyle::default();
    let Some(node) = direct_child_by_local_name(tree, part_node, b"tcTxStyle") else {
        return out;
    };
    if let RawKind::Element { attrs, .. } = &tree.node(node).kind {
        out.bold = attr_str(attrs, b"b").and_then(on_off_style);
        out.italic = attr_str(attrs, b"i").and_then(on_off_style);
    }
    // **Scheme references only** -- see this function's own doc comment
    // above for the two fixtures that draw this line and for the
    // mechanism it stands in for.
    out.color = fill_ref_from_solid_fill_node(tree, node)
        .filter(|c| matches!(c.base, FillColorRef::Scheme(_)));
    out
}

/// `ST_OnOffStyleType`: `on`/`off`/`def`. Unlike a plain `xsd:boolean`
/// this has a real third state — `def` means "inherit", which is
/// [`None`] here, never `false`.
fn on_off_style(v: &str) -> Option<bool> {
    match v {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    }
}

/// One cell's resolved text styling from its table style — the
/// [`resolve_cell_fill`] sibling for `a:tcTxStyle`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResolvedCellTextStyle {
    /// The style's text color, or `None` when no applicable part
    /// authored one (the caller keeps its own default — never a
    /// fabricated color).
    pub color: Option<ResolvedColor>,
    /// The style's `@b`, tri-state.
    pub bold: Option<bool>,
    /// The style's `@i`, tri-state.
    pub italic: Option<bool>,
}

/// The six `a:tcBdr` edges, in the order this module indexes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderEdge {
    /// `a:tcBdr/a:left`.
    Left,
    /// `a:tcBdr/a:right`.
    Right,
    /// `a:tcBdr/a:top`.
    Top,
    /// `a:tcBdr/a:bottom`.
    Bottom,
    /// `a:tcBdr/a:insideH` — the horizontal rule *between* rows.
    InsideH,
    /// `a:tcBdr/a:insideV` — the vertical rule *between* columns.
    InsideV,
}

/// How many variants [`BorderEdge`] has — ECMA fixes this set.
const BORDER_EDGES: usize = 6;

impl BorderEdge {
    fn index(self) -> usize {
        match self {
            BorderEdge::Left => 0,
            BorderEdge::Right => 1,
            BorderEdge::Top => 2,
            BorderEdge::Bottom => 3,
            BorderEdge::InsideH => 4,
            BorderEdge::InsideV => 5,
        }
    }

    fn from_local(name: &[u8]) -> Option<Self> {
        match name {
            b"left" => Some(BorderEdge::Left),
            b"right" => Some(BorderEdge::Right),
            b"top" => Some(BorderEdge::Top),
            b"bottom" => Some(BorderEdge::Bottom),
            b"insideH" => Some(BorderEdge::InsideH),
            b"insideV" => Some(BorderEdge::InsideV),
            // a:tl2br / a:tr2bl -- the diagonals. Recognized as real
            // `a:tcBdr` children, deliberately not modeled: this engine
            // draws no cell diagonals, and mapping one onto an edge would
            // paint a line ECMA never asked for.
            _ => None,
        }
    }
}

/// One resolved `a:tcBdr` edge: the `a:ln`'s own color choice and its
/// `@w` in EMU.
///
/// `a:ln` with `a:noFill` is carried as [`CellFillChoice::NoFill`], which
/// means "this edge is explicitly *not* drawn" — distinct from a part
/// having no opinion at all, exactly as for fills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorderChoice {
    /// The `a:ln`'s own `EG_FillProperties` choice.
    pub fill: CellFillChoice,
    /// `a:ln@w` in EMU; ECMA's default when the attribute is absent is a
    /// hairline, carried here as `0` and left for the caller to floor.
    pub width_emu: i64,
}

/// One `a:tblStyle`'s thirteen named parts (ECMA's own fixed set — a
/// table style has exactly these child elements, each optional).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStyleEntry {
    whole_tbl: TableStylePart,
    band1_h: TableStylePart,
    band2_h: TableStylePart,
    band1_v: TableStylePart,
    band2_v: TableStylePart,
    first_row: TableStylePart,
    last_row: TableStylePart,
    first_col: TableStylePart,
    last_col: TableStylePart,
    nw_cell: TableStylePart,
    ne_cell: TableStylePart,
    sw_cell: TableStylePart,
    se_cell: TableStylePart,
}

/// `ppt/tableStyles.xml`'s own `a:tblStyleLst`, parsed
/// ([`read_table_style_list`]/[`read_table_style_list_for_presentation`]):
/// every named `a:tblStyle` entry, plus the list's own `@def` fallback id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStyleList {
    def_style_id: Option<String>,
    entries: Vec<(String, TableStyleEntry)>,
}

impl TableStyleList {
    /// Resolve `style_id` (`a:tblPr/a:tableStyleId`'s own text content,
    /// already decoded) to its `a:tblStyle` entry: an exact `styleId`
    /// match if the list has one, else [`Self::def_style_id`]'s own entry.
    ///
    /// **A table that names no style at all resolves no style**, rather
    /// than falling back to `def`. That is a correction, made against
    /// pixels rather than reasoning: `poi_table-with-no-theme.pptx`
    /// authors `<a:tblPr firstRow="1" bandRow="1"/>` with no
    /// `a:tableStyleId` child, and its `ppt/tableStyles.xml` names
    /// "Medium Style 2 - Accent 1" as `@def`. Real PowerPoint's own
    /// export of that slide paints **no** cell fill of any kind — plain
    /// white cells behind a thin black grid, not that style's accent1
    /// header and tinted banding. The earlier reading here ("absent and
    /// unknown both fall back to def", argued from `def`'s stated
    /// purpose) painted the header blue and the body light blue, and was
    /// the single largest error on that fixture.
    ///
    /// `@def`'s real job is the one its name describes: the style an
    /// application gives a table it is *creating*. A table already in the
    /// file has either chosen a style or chosen none.
    ///
    /// An id that IS authored but names nothing in the list still falls
    /// to `def` — unchanged, and untested either way by this corpus, so
    /// left as it was rather than changed on no evidence.
    #[must_use]
    pub fn style_for(&self, style_id: Option<&str>) -> Option<&TableStyleEntry> {
        let id = style_id?;
        self.entries
            .iter()
            .find(|(sid, _)| sid == id)
            .or_else(|| {
                let def = self.def_style_id.as_deref()?;
                self.entries.iter().find(|(sid, _)| sid == def)
            })
            .map(|(_, entry)| entry)
    }
}

/// This cell's own resolved row/col classification, the exact inputs
/// [`resolve_cell_fill`]'s layering needs — bundled into one `Copy`
/// struct rather than seven positional arguments (clippy's
/// `too_many_arguments` threshold, and every field reads clearly named at
/// each call site).
#[derive(Debug, Clone, Copy)]
pub struct CellPosition {
    /// 0-based row index within the table.
    pub row_idx: usize,
    /// 0-based column index within the table.
    pub col_idx: usize,
    /// Total row count (for "is this the last row" — `row_idx + 1 ==
    /// row_count`).
    pub row_count: usize,
    /// Total column count (for "is this the last column").
    pub col_count: usize,
    /// `a:tblPr@firstRow`.
    pub first_row_flag: bool,
    /// `a:tblPr@lastRow`.
    pub last_row_flag: bool,
    /// `a:tblPr@firstCol`.
    pub first_col_flag: bool,
    /// `a:tblPr@lastCol`.
    pub last_col_flag: bool,
    /// `a:tblPr@bandRow`.
    pub band_row_flag: bool,
    /// `a:tblPr@bandCol`.
    pub band_col_flag: bool,
}

/// Resolve one cell's own effective fill color: [`crate::table::
/// DirectFill`]'s direct override if the cell authors one, else the
/// layered `a:tblStyle` result (module doc comment has the full
/// precedence account). `None` when nothing resolves at all — no style,
/// an explicit `a:noFill` at the winning layer, an unresolvable
/// `schemeClr`, or every applicable layer recognized-but-unsupported —
/// REL-REQ-5, never a fabricated color.
///
/// **Layering order, applied here** (lowest to highest — later
/// overwrites `current` only when that layer itself has an opinion,
/// [`CellFillChoice`]'s own doc comment): `wholeTbl` → column banding
/// (`band1V`/`band2V`, if `bandCol`) → row banding (`band1H`/`band2H`, if
/// `bandRow`) → `firstCol` → `lastCol` → `firstRow` → `lastRow` → the
/// matching corner cell (`nwCell`/`neCell`/`swCell`/`seCell`, whichever
/// combination of first/last row+col this cell actually sits at). Band
/// selection excludes the header/footer row or leading/trailing column
/// its own `first*`/`last*` flag claims (a table with `firstRow="1"`
/// starts counting banded data rows from row index 1, not 0) — the exact
/// "odd/even data row" numbering `ppt/tableStyles.xml` fixtures'
/// `band1H`/`band2H` doc comments describe; row/col 0 under an active
/// `first*` flag skips banding entirely since `firstRow`/`firstCol`
/// overrides it a few layers up regardless of which band it would have
/// picked.
#[must_use]
pub fn resolve_cell_fill(
    style: Option<&TableStyleEntry>,
    direct: Option<&CellFillChoice>,
    pos: CellPosition,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> Option<ResolvedColor> {
    if let Some(direct) = direct {
        return resolve_cell_fill_choice(direct, clr_map, scheme, matrix);
    }
    let style = style?;

    let is_first_row = pos.first_row_flag && pos.row_idx == 0;
    let is_last_row = pos.last_row_flag && pos.row_idx + 1 == pos.row_count;
    let is_first_col = pos.first_col_flag && pos.col_idx == 0;
    let is_last_col = pos.last_col_flag && pos.col_idx + 1 == pos.col_count;

    let mut current: Option<&CellFillChoice> = style.whole_tbl.fill.as_ref();

    if pos.band_col_flag {
        let header_offset = usize::from(pos.first_col_flag);
        if let Some(adjusted) = pos.col_idx.checked_sub(header_offset) {
            let band = if adjusted % 2 == 0 {
                &style.band1_v
            } else {
                &style.band2_v
            };
            if band.fill.is_some() {
                current = band.fill.as_ref();
            }
        }
    }
    if pos.band_row_flag {
        let header_offset = usize::from(pos.first_row_flag);
        if let Some(adjusted) = pos.row_idx.checked_sub(header_offset) {
            let band = if adjusted % 2 == 0 {
                &style.band1_h
            } else {
                &style.band2_h
            };
            if band.fill.is_some() {
                current = band.fill.as_ref();
            }
        }
    }
    if is_first_col && style.first_col.fill.is_some() {
        current = style.first_col.fill.as_ref();
    }
    if is_last_col && style.last_col.fill.is_some() {
        current = style.last_col.fill.as_ref();
    }
    if is_first_row && style.first_row.fill.is_some() {
        current = style.first_row.fill.as_ref();
    }
    if is_last_row && style.last_row.fill.is_some() {
        current = style.last_row.fill.as_ref();
    }
    // Corner cells, most specific, applied last -- a degenerate table
    // small enough to match more than one corner simultaneously (e.g. a
    // real 1x1 table with every flag set) resolves this fixed nw/ne/sw/se
    // tie-break order (last match wins); no real-world fixture in this
    // corpus has ever exercised that corner of the corner case.
    if is_first_row && is_first_col && style.nw_cell.fill.is_some() {
        current = style.nw_cell.fill.as_ref();
    }
    if is_first_row && is_last_col && style.ne_cell.fill.is_some() {
        current = style.ne_cell.fill.as_ref();
    }
    if is_last_row && is_first_col && style.sw_cell.fill.is_some() {
        current = style.sw_cell.fill.as_ref();
    }
    if is_last_row && is_last_col && style.se_cell.fill.is_some() {
        current = style.se_cell.fill.as_ref();
    }

    current.and_then(|choice| resolve_cell_fill_choice(choice, clr_map, scheme, matrix))
}

fn resolve_cell_fill_choice(
    choice: &CellFillChoice,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> Option<ResolvedColor> {
    match choice {
        CellFillChoice::NoFill => None,
        CellFillChoice::Solid(fill_ref) => {
            let rgb = match &fill_ref.base {
                FillColorRef::Srgb(rgb) => *rgb,
                FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
            };
            Some(apply_color_transforms(
                (rgb.r, rgb.g, rgb.b),
                &fill_ref.transforms,
            ))
        }
        CellFillChoice::MatrixRef {
            matrix: which,
            idx,
            color,
        } => resolve_style_matrix_ref(*which, *idx, color.as_ref(), matrix, clr_map, scheme),
    }
}

/// Resolve one already-parsed [`FillRef`] — a base color plus its LR-A2
/// transform chain — through this slide's own clrMap/scheme. Exposed for
/// callers that hold a `FillRef` from outside this module (a table-cell
/// run's own `a:rPr/a:solidFill`, [`crate::table::RawTableRun::color`])
/// and want it resolved through the same path a table style's own colors
/// take, `phClr` style-matrix indirection included.
#[must_use]
pub fn resolve_fill_ref(
    fill: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> Option<ResolvedColor> {
    resolve_cell_fill_choice(&CellFillChoice::Solid(fill.clone()), clr_map, scheme, matrix)
}

/// The table-style parts that apply to the cell at `pos`, lowest layer
/// first — the single source of truth for the layering order
/// [`resolve_cell_fill`]'s own doc comment describes, so a style's
/// fills, borders and text can never disagree about which part won.
fn applicable_parts(style: &TableStyleEntry, pos: CellPosition) -> Vec<&TableStylePart> {
    let is_first_row = pos.first_row_flag && pos.row_idx == 0;
    let is_last_row = pos.last_row_flag && pos.row_idx + 1 == pos.row_count;
    let is_first_col = pos.first_col_flag && pos.col_idx == 0;
    let is_last_col = pos.last_col_flag && pos.col_idx + 1 == pos.col_count;

    let mut parts = vec![&style.whole_tbl];
    if pos.band_col_flag {
        if let Some(adjusted) = pos.col_idx.checked_sub(usize::from(pos.first_col_flag)) {
            parts.push(if adjusted % 2 == 0 {
                &style.band1_v
            } else {
                &style.band2_v
            });
        }
    }
    if pos.band_row_flag {
        if let Some(adjusted) = pos.row_idx.checked_sub(usize::from(pos.first_row_flag)) {
            parts.push(if adjusted % 2 == 0 {
                &style.band1_h
            } else {
                &style.band2_h
            });
        }
    }
    for (applies, part) in [
        (is_first_col, &style.first_col),
        (is_last_col, &style.last_col),
        (is_first_row, &style.first_row),
        (is_last_row, &style.last_row),
        (is_first_row && is_first_col, &style.nw_cell),
        (is_first_row && is_last_col, &style.ne_cell),
        (is_last_row && is_first_col, &style.sw_cell),
        (is_last_row && is_last_col, &style.se_cell),
    ] {
        if applies {
            parts.push(part);
        }
    }
    parts
}

/// The [`resolve_cell_fill`] sibling for `a:tcTxStyle`: one cell's own
/// style-derived text color and bold/italic, layered through the same
/// parts in the same order ([`applicable_parts`]).
///
/// **Each field layers independently.** A part that authors
/// `<a:tcTxStyle b="on"/>` and nothing else — the exact shape every
/// Office style's `firstCol`/`lastCol` uses — expresses an opinion about
/// weight only, and must leave `a:wholeTbl`'s own text color standing
/// rather than clearing it. Folding the element as a unit would drop
/// that color; folding field by field does not.
#[must_use]
pub fn resolve_cell_text_style(
    style: Option<&TableStyleEntry>,
    pos: CellPosition,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> ResolvedCellTextStyle {
    let mut out = ResolvedCellTextStyle::default();
    let Some(style) = style else {
        return out;
    };
    for part in applicable_parts(style, pos) {
        if let Some(c) = part.tx.color.as_ref() {
            // An unresolvable color leaves the lower layer's standing --
            // "could not resolve" is not "no color" (REL-REQ-5).
            if let Some(resolved) =
                resolve_cell_fill_choice(&CellFillChoice::Solid(c.clone()), clr_map, scheme, matrix)
            {
                out.color = Some(resolved);
            }
        }
        if part.tx.bold.is_some() {
            out.bold = part.tx.bold;
        }
        if part.tx.italic.is_some() {
            out.italic = part.tx.italic;
        }
    }
    out
}

/// Locate and parse `ppt/tableStyles.xml` (or wherever the package's own
/// rels actually put it — never hardcoded, same "navigate the rel graph"
/// posture as every other part lookup in this crate): the officeDocument
/// part's (`ppt/presentation.xml`, ordinarily) own relationship whose
/// `Type` URI ends `/tableStyles`. `None` when the officeDocument rel
/// itself can't be resolved, the presentation part has no `tableStyles`
/// relationship at all (legal — a deck with no tables never gets one),
/// the target doesn't navigate (dangling/external), or the part fails to
/// parse — a missing/malformed table-styles part degrades every table on
/// the slide to "no table-style-derived fill resolves," never an error
/// (same best-effort posture [`crate::theme::read_theme_for_master`]
/// already has for a missing/malformed theme part).
#[must_use]
pub fn read_table_style_list_for_presentation(
    package: &Package,
    xml_limits: &XmlLimits,
) -> Option<TableStyleList> {
    let office_doc = package.rel_graph().office_document()?;
    let presentation_name = office_doc.navigable_target()?;
    let table_styles_name = package
        .rel_graph()
        .edges_from(presentation_name)
        .into_iter()
        .find(|e| e.type_uri.ends_with("/tableStyles"))
        .and_then(|e| e.navigable_target())?;
    let part = package.part(table_styles_name)?;
    let tree = part.xml(xml_limits).ok()?;
    read_table_style_list(tree)
}

/// Parse an already-opened `ppt/tableStyles.xml` tree
/// ([`read_table_style_list_for_presentation`]'s own callable core, split
/// out so a unit test can hand it a hand-built [`RawTree`] directly
/// without a whole [`Package`]). `None` only when the part's own root
/// element is not `a:tblStyleLst` at all (defensive — every real
/// `tableStyles` part this engine will ever be pointed at by a
/// `/tableStyles` relationship has this root by construction); a
/// `tblStyleLst` with zero `a:tblStyle` children still resolves to
/// `Some` (an empty, always-`None`-resolving list, not a special case).
#[must_use]
pub fn read_table_style_list(tree: &RawTree) -> Option<TableStyleList> {
    let root = tree.root_index();
    let RawKind::Element {
        name,
        attrs,
        children,
        ..
    } = &tree.node(root).kind
    else {
        return None;
    };
    if local_tag(name) != b"tblStyleLst" {
        return None;
    }
    let def_style_id = attrs
        .iter()
        .find(|a| a.name.as_slice() == b"def")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .map(String::from);

    let mut entries = Vec::new();
    for &child in children {
        let RawKind::Element {
            name: cname,
            attrs: cattrs,
            ..
        } = &tree.node(child).kind
        else {
            continue;
        };
        if local_tag(cname) != b"tblStyle" {
            continue;
        }
        let Some(style_id) = cattrs
            .iter()
            .find(|a| a.name.as_slice() == b"styleId")
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        else {
            continue;
        };
        // `None` here means `tc_tx_style_uses_unsupported_font_choice`
        // flagged this entry (see `read_table_style_entry`'s own doc
        // comment for the full evidence trail) -- skip it exactly as if
        // this `a:tblStyle` were never authored at all, so `style_for`'s
        // existing "unknown id falls back to def" path (itself unchanged)
        // is the only place that has to reason about "what happens when
        // an id doesn't resolve."
        if let Some(entry) = read_table_style_entry(tree, child) {
            entries.push((style_id.to_string(), entry));
        }
    }
    Some(TableStyleList {
        def_style_id,
        entries,
    })
}

/// One `a:tblStyle`'s direct children -> [`TableStyleEntry`]'s thirteen
/// named slots. `None` when [`tc_tx_style_uses_unsupported_font_choice`]
/// flags *any* part of this entry — see that function's own doc comment
/// for the full evidence trail; the short version is that this specific
/// construct is the one real, corpus-confirmed case (so far) where real
/// PowerPoint provably does not apply an otherwise perfectly resolvable
/// `a:tblStyle` entry at all, not even parts of it this module already
/// parses correctly, so [`read_table_style_list`] drops the whole entry
/// rather than returning a partially-trustworthy one.
fn read_table_style_entry(tree: &RawTree, tbl_style_node: usize) -> Option<TableStyleEntry> {
    let mut entry = TableStyleEntry::default();
    let RawKind::Element { children, .. } = &tree.node(tbl_style_node).kind else {
        return Some(entry);
    };
    let mut has_unsupported_font_choice = false;
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        if tc_tx_style_uses_unsupported_font_choice(tree, child) {
            has_unsupported_font_choice = true;
        }
        let part = read_table_style_part(tree, child);
        match local_tag(name) {
            b"wholeTbl" => entry.whole_tbl = part,
            b"band1H" => entry.band1_h = part,
            b"band2H" => entry.band2_h = part,
            b"band1V" => entry.band1_v = part,
            b"band2V" => entry.band2_v = part,
            b"firstRow" => entry.first_row = part,
            b"lastRow" => entry.last_row = part,
            b"firstCol" => entry.first_col = part,
            b"lastCol" => entry.last_col = part,
            b"nwCell" => entry.nw_cell = part,
            b"neCell" => entry.ne_cell = part,
            b"swCell" => entry.sw_cell = part,
            b"seCell" => entry.se_cell = part,
            _ => {} // unrecognized/future part name (e.g. a:tcTxStyle
                     // lives one level up, never here) -- ignored, never a
                     // panic (REL-REQ-5).
        }
    }
    if has_unsupported_font_choice {
        None
    } else {
        Some(entry)
    }
}

/// Does this named part's own `a:tcTxStyle` (a `a:wholeTbl`/`a:firstRow`/…
/// direct child, sibling of `a:tcStyle`) use the `EG_ThemeableFontStyles`
/// **`font`** choice (`<a:font>`, `CT_FontCollection` -- the same element
/// `p:defaultTextStyle`/`a:lvl1pPr/a:defRPr` use for their own font sets)
/// instead of the far more common **`fontRef`** choice (`<a:fontRef
/// idx="…">`, `CT_FontReference`, themed-font-index plus a nested color
/// choice)? Both are legal alternatives of the same schema choice group —
/// this is not a malformed file, and this module does not treat it as one.
///
/// It is, however, the exact construct real Apache POI's own bug 68703
/// ("IllegalArgumentException: Unexpected color choice
/// CTFontCollectionImpl when reading font color for a table cell",
/// confirmed from the bug's own report text and its fix commits) is filed
/// against: POI's independent, from-scratch OOXML reader throws trying to
/// resolve a table cell's font color through it, on this exact file.
/// `Test_Examples/pptx/poi_bug68703.pptx`'s own `ppt/tableStyles.xml` —
/// the fixture that bug's own regression test (`bug68703.pptx`) is
/// bundled from — is the only file in this engine's real-world corpus
/// that uses the `font` choice here at all (checked, byte-for-byte,
/// against `poi_table-with-theme`/`poi_table-with-different-font-colors`/
/// `poi_table-with-no-theme`/`poi_highlight-test-case`/
/// `python-pptx_test_slides`/`lo_oox_table-shadow`'s own `ppt/
/// tableStyles.xml` — every one of those uses `fontRef`). And real
/// PowerPoint's own rendering of that exact slide (a real PowerPoint 16.0
/// slide-1 PNG export, pixel-sampled directly at the table's own device
/// coordinates) shows **none** of this table's cells painted with any of
/// its style's colors — not just the malformed parts' own text color, but
/// `wholeTbl`'s own perfectly well-formed `a:tcStyle/a:fill` (`E8ECF4`)
/// too, on cells the malformed parts never touch (confirmed by sampling:
/// the header row is pure `(255,255,255)`, not `E8ECF4`'s
/// `(232,236,244)`, and the slide master's own background picture
/// continues with zero discontinuity straight across every cell and grid
/// line, both signatures of a fully transparent cell, not an opaque style
/// fill of any color) — so whatever real PowerPoint's own reader does
/// when it meets this construct discards the *whole* `a:tblStyle` entry,
/// not just the one malformed part. [`read_table_style_entry`] mirrors
/// that at the coarsest grain that matches the evidence: an entry with
/// this construct anywhere in it is dropped entirely, never inserted into
/// [`TableStyleList::entries`] — which lets the *existing*, already-tested
/// "absent/unknown id falls back to `def`" path in
/// [`TableStyleList::style_for`] handle the rest with no new
/// special-casing there at all. In this fixture `def` itself names the
/// same (now-excluded) entry, so the table resolves to no style at all,
/// matching what was actually measured.
fn tc_tx_style_uses_unsupported_font_choice(tree: &RawTree, part_node: usize) -> bool {
    let Some(tc_tx_style) = direct_child_by_local_name(tree, part_node, b"tcTxStyle") else {
        return false;
    };
    direct_child_by_local_name(tree, tc_tx_style, b"font").is_some()
}

/// One named part (`a:wholeTbl`, …) -> its own `a:tcStyle/a:fill` choice,
/// if any.
fn read_table_style_part(tree: &RawTree, part_node: usize) -> TableStylePart {
    let mut result = TableStylePart::default();
    let Some(tc_style) = direct_child_by_local_name(tree, part_node, b"tcStyle") else {
        return result;
    };
    result.bdr = read_tc_bdr(tree, tc_style);
    result.tx = read_tc_tx_style(tree, part_node);
    let Some(fill_node) = direct_child_by_local_name(tree, tc_style, b"fill") else {
        // `CT_TableCellStyle`'s fill is a *choice*: `a:fill` (an inline
        // `EG_FillProperties`) or `a:fillRef` (a style-matrix reference).
        // A part that took the second alternative used to read as "no
        // fill opinion at all", which silently dropped every themed
        // table style's own header/banding fills.
        if let Some(ref_node) = direct_child_by_local_name(tree, tc_style, b"fillRef") {
            result.fill = Some(matrix_ref_from_node(tree, ref_node, StyleMatrix::Fill));
        }
        return result;
    };
    let RawKind::Element { children, .. } = &tree.node(fill_node).kind else {
        return result;
    };
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        result.fill = match local_tag(name) {
            b"solidFill" => fill_ref_from_solid_fill_node(tree, child).map(CellFillChoice::Solid),
            b"noFill" => Some(CellFillChoice::NoFill),
            // gradFill/blipFill/pattFill/grpFill -- recognized EG_FillProperties
            // choice, not a solid color this module resolves (module doc
            // comment's own disclosed scope): leave `result.fill` at `None`,
            // same as if no fill child were authored at all.
            _ => None,
        };
        break; // EG_FillProperties is a choice group -- exactly one child
    }
    result
}

/// Read one part's `a:tcStyle/a:tcBdr` into the six-edge table.
///
/// An `a:tcBdr` that is absent, self-closing, or empty yields all-`None`
/// — "no opinion", not "no border" — which is what lets a band part
/// carrying `<a:tcBdr/>` leave `a:wholeTbl`'s edges standing.
fn read_tc_bdr(tree: &RawTree, tc_style: usize) -> [Option<BorderChoice>; BORDER_EDGES] {
    let mut out: [Option<BorderChoice>; BORDER_EDGES] = Default::default();
    let Some(bdr) = direct_child_by_local_name(tree, tc_style, b"tcBdr") else {
        return out;
    };
    let RawKind::Element { children, .. } = &tree.node(bdr).kind else {
        return out;
    };
    for &edge_node in children {
        let RawKind::Element { name, .. } = &tree.node(edge_node).kind else {
            continue;
        };
        let Some(edge) = BorderEdge::from_local(local_tag(name)) else {
            continue;
        };
        // Each edge wraps exactly one `a:ln` or one `a:lnRef` --
        // `CT_ThemeableLineStyle`'s two alternatives. The `a:lnRef` one
        // is a style-matrix reference resolved against the theme's own
        // `a:lnStyleLst` ([`resolve_style_matrix_ref`]); its width comes
        // from the indexed entry's own `a:ln@w`, since the reference
        // itself carries no `@w`.
        let Some(ln) = direct_child_by_local_name(tree, edge_node, b"ln") else {
            if let Some(ref_node) = direct_child_by_local_name(tree, edge_node, b"lnRef") {
                out[edge.index()] = Some(BorderChoice {
                    fill: matrix_ref_from_node(tree, ref_node, StyleMatrix::Line),
                    // `a:lnRef` carries no `@w` of its own; the width is
                    // the indexed `a:lnStyleLst` entry's, which this
                    // parser has no theme handle to read. `0` here means
                    // "ask the matrix" -- `resolve_cell_border` swaps in
                    // [`style_matrix_line_width`].
                    width_emu: 0,
                });
            }
            continue;
        };
        let width_emu = match &tree.node(ln).kind {
            RawKind::Element { attrs, .. } => attr_str(attrs, b"w")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0),
            _ => 0,
        };
        let RawKind::Element { children, .. } = &tree.node(ln).kind else {
            continue;
        };
        for &child in children {
            let RawKind::Element { name, .. } = &tree.node(child).kind else {
                continue;
            };
            let fill = match local_tag(name) {
                b"solidFill" => {
                    fill_ref_from_solid_fill_node(tree, child).map(CellFillChoice::Solid)
                }
                b"noFill" => Some(CellFillChoice::NoFill),
                // gradFill/pattFill on a line: recognized, not resolved --
                // same disclosed posture as this module's fill scope.
                _ => None,
            };
            if let Some(fill) = fill {
                out[edge.index()] = Some(BorderChoice { fill, width_emu });
            }
            break;
        }
    }
    out
}

/// [`resolve_cell_fill`]'s border sibling: the effective `a:tcBdr` edge
/// for the cell at `pos`, layered through the same thirteen parts in the
/// same documented order ([`applicable_parts`]).
///
/// Returns the resolved color and the line width in EMU, or `None` when
/// no layer expresses an opinion **or** the winning layer says
/// [`CellFillChoice::NoFill`] (an edge explicitly not drawn). A caller
/// that must tell those two apart -- one means "use your own fallback",
/// the other means "paint nothing" -- wants
/// [`resolve_cell_border_opinion`] instead.
///
/// A `direct` argument is deliberately absent: a cell's own
/// `a:tcPr/a:lnL`…`a:lnB` outranks every one of these layers and is not
/// modeled yet, so the caller must establish that no cell authors one
/// before trusting this — see `crate::render`'s own guard.
#[must_use]
pub fn resolve_cell_border(
    style: Option<&TableStyleEntry>,
    pos: CellPosition,
    edge: BorderEdge,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> Option<(ResolvedColor, i64)> {
    resolve_cell_border_opinion(style, pos, edge, clr_map, scheme, matrix).flatten()
}

/// [`resolve_cell_border`] with the two `None` cases kept apart:
///
/// * outer `None` — **no layer expressed an opinion** about this edge.
///   The style is silent, so the caller's own fallback still applies.
/// * `Some(None)` — a layer said [`CellFillChoice::NoFill`]: this edge
///   is explicitly not drawn, and a fallback would be wrong.
/// * `Some(Some((color, width)))` — draw it.
///
/// Collapsing the first two (as the older single-`Option` shape forced)
/// silently erased every border on a table whose style expresses its
/// edges through `a:lnRef`, since an unparsed reference read as "no
/// opinion" and then as "draw nothing".
///
/// A layer whose opinion is a color that fails to resolve (an
/// unresolvable `schemeClr`, an unsupported fill kind) reports as *no
/// opinion*, not as "draw nothing" — REL-REQ-5's "degrade, never
/// fabricate" applied in the direction that keeps a line visible rather
/// than deleting one the file asked for.
#[must_use]
pub fn resolve_cell_border_opinion(
    style: Option<&TableStyleEntry>,
    pos: CellPosition,
    edge: BorderEdge,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> Option<Option<(ResolvedColor, i64)>> {
    let style = style?;
    let i = edge.index();
    let mut current: Option<&BorderChoice> = None;
    for part in applicable_parts(style, pos) {
        if let Some(b) = part.bdr[i].as_ref() {
            current = Some(b);
        }
    }
    let chosen = current?;
    if chosen.fill == CellFillChoice::NoFill {
        return Some(None); // explicitly not drawn
    }
    let color = resolve_cell_fill_choice(&chosen.fill, clr_map, scheme, matrix)?;
    let width_emu = match (chosen.width_emu, &chosen.fill) {
        // `a:lnRef` carries no `@w`; the indexed `a:lnStyleLst` entry does.
        (0, CellFillChoice::MatrixRef { matrix: StyleMatrix::Line, idx, .. }) => {
            style_matrix_line_width(*idx, matrix)
        }
        (w, _) => w,
    };
    Some(Some((color, width_emu)))
}

/// One border edge's opinion, [`resolve_cell_border_opinion`]'s own return shape: `None` -- the style is silent, `Some(None)` -- explicitly not
/// drawn, `Some(Some((colour, width in EMU)))` -- a line.
pub type EdgeOpinion = Option<Option<(ResolvedColor, i64)>>;

/// The separators a table style's PART-level borders draw on a grid line two cells share: the line under the header row (`a:firstRow`'s own
/// `a:bottom`), above the total row (`a:lastRow`'s `a:top`), right of the first column (`a:firstCol`'s `a:right`) and left of the last (`a:lastCol`'s
/// `a:left`). Each is `None` unless the part has an opinion that DIFFERS from what an interior cell would draw there, so a style whose edges all agree
/// is the uniform grid it always was.
///
/// `Medium Style 2 - Accent 1`, the default table style of PowerPoint, draws every line `lt1` at 1 pt (12700 EMU) except these two: `a:firstRow` and
/// `a:lastRow` author a 3 pt (38100 EMU) white line, 4 px of pure white in PowerPoint's export, under the header and over a total row.
/// `poi_present1.pptx` is a one-row table in that style: its blue ends at `y = 183.75` where a 1 pt line would leave it at 184.9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PartSeparators {
    /// The line below the first row, when `a:tblPr@firstRow` is set.
    pub first_row_bottom: EdgeOpinion,
    /// The line above the last row, when `a:tblPr@lastRow` is set (and there are two rows).
    pub last_row_top: EdgeOpinion,
    /// The line to the right of the first column, when `a:tblPr@firstCol` is set.
    pub first_col_right: EdgeOpinion,
    /// The line to the left of the last column, when `a:tblPr@lastCol` is set (and there are two columns).
    pub last_col_left: EdgeOpinion,
}

/// [`PartSeparators`] of `style` for a table whose flags and size are those of `table` (its `row_idx` and `col_idx` are not read).
///
/// The part-level lines are evaluated at the cell that owns them, the first row's bottom at row 0 with only the first-row part applying, and so on,
/// and compared with what an unflagged interior cell draws on `insideH` / `insideV` (what the grid uses everywhere else).
#[must_use]
pub fn part_separators(
    style: Option<&TableStyleEntry>,
    table: CellPosition,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    matrix: &StyleMatrixLists,
) -> PartSeparators {
    let interior = CellPosition {
        row_idx: 0,
        col_idx: 0,
        first_row_flag: false,
        last_row_flag: false,
        first_col_flag: false,
        last_col_flag: false,
        ..table
    };
    let opinion = |pos: CellPosition, edge: BorderEdge| {
        resolve_cell_border_opinion(style, pos, edge, clr_map, scheme, matrix)
    };
    let plain_h = opinion(interior, BorderEdge::InsideH);
    let plain_v = opinion(interior, BorderEdge::InsideV);
    let differing = |part: EdgeOpinion, plain: EdgeOpinion| {
        if part.is_some() && part != plain {
            part
        } else {
            None
        }
    };
    let mut out = PartSeparators::default();
    if table.first_row_flag && table.row_count >= 1 {
        let pos = CellPosition {
            first_row_flag: true,
            ..interior
        };
        out.first_row_bottom = differing(opinion(pos, BorderEdge::Bottom), plain_h);
    }
    if table.last_row_flag && table.row_count >= 2 {
        let pos = CellPosition {
            row_idx: table.row_count - 1,
            last_row_flag: true,
            ..interior
        };
        out.last_row_top = differing(opinion(pos, BorderEdge::Top), plain_h);
    }
    if table.first_col_flag && table.col_count >= 1 {
        let pos = CellPosition {
            first_col_flag: true,
            ..interior
        };
        out.first_col_right = differing(opinion(pos, BorderEdge::Right), plain_v);
    }
    if table.last_col_flag && table.col_count >= 2 {
        let pos = CellPosition {
            col_idx: table.col_count - 1,
            last_col_flag: true,
            ..interior
        };
        out.last_col_left = differing(opinion(pos, BorderEdge::Left), plain_v);
    }
    out
}

/// [`crate::theme::color_ref_in`]'s structural sibling: the same
/// `EG_ColorChoice` grammar (`a:schemeClr`/`a:srgbClr`/`a:sysClr`/
/// `a:prstClr`, base color plus its own ordered LR-A2 transform-op
/// children), read by walking an already-parsed [`RawTree`] node's
/// children directly instead of re-scanning raw text — `ppt/
/// tableStyles.xml` is parsed as a real [`RawTree`] (unlike `p:spPr`'s
/// fill choices, which only ever survive as an `UnknownBag` byte span),
/// so a structural walk is both available and more precise here, the
/// same tradeoff [`crate::theme::color_transform_ops_from_children`]'s
/// own doc comment already explains for its three theme-tree callers.
fn fill_ref_from_solid_fill_node(tree: &RawTree, solid_fill_node: usize) -> Option<FillRef> {
    let RawKind::Element { children, .. } = &tree.node(solid_fill_node).kind else {
        return None;
    };
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &tree.node(child).kind else {
            continue;
        };
        let base = match local_tag(name) {
            b"schemeClr" => attr_str(attrs, b"val").map(|v| FillColorRef::Scheme(v.to_string())),
            b"srgbClr" => attr_str(attrs, b"val")
                .and_then(parse_hex_rgb)
                .map(FillColorRef::Srgb),
            b"sysClr" => attr_str(attrs, b"lastClr")
                .and_then(parse_hex_rgb)
                .map(FillColorRef::Srgb),
            b"prstClr" => attr_str(attrs, b"val")
                .and_then(preset_color_rgb)
                .map(FillColorRef::Srgb),
            _ => None,
        };
        let Some(base) = base else {
            continue; // not a recognized color-choice element; keep looking
        };
        let transforms = color_transform_ops_from_children(tree, child);
        return Some(FillRef { base, transforms });
    }
    None
}

/// Read the theme part's own `a:themeElements/a:fmtScheme` style matrix
/// into the two lists a table style's `a:fillRef`/`a:lnRef` index into.
///
/// Best-effort in the same posture as every other reader here: a theme
/// with no `a:fmtScheme` at all, or one whose lists hold only fill kinds
/// this module does not resolve, yields an all-miss
/// [`StyleMatrixLists`] rather than an error — every reference into it
/// then expresses no opinion, and the referencing layer falls through to
/// whatever a lower layer already resolved.
#[must_use]
pub fn read_style_matrix(theme_tree: &RawTree) -> StyleMatrixLists {
    let mut out = StyleMatrixLists::default();
    let root = theme_tree.root_index();
    let Some(elements) = direct_child_by_local_name(theme_tree, root, b"themeElements") else {
        return out;
    };
    let Some(fmt) = direct_child_by_local_name(theme_tree, elements, b"fmtScheme") else {
        return out;
    };
    if let Some(lst) = direct_child_by_local_name(theme_tree, fmt, b"fillStyleLst") {
        if let RawKind::Element { children, .. } = &theme_tree.node(lst).kind {
            for &entry in children {
                let RawKind::Element { name, .. } = &theme_tree.node(entry).kind else {
                    continue;
                };
                out.fills.push(match local_tag(name) {
                    b"solidFill" => fill_ref_from_solid_fill_node(theme_tree, entry),
                    // a:gradFill / a:blipFill / a:pattFill: a real entry
                    // that occupies its own index (so later indices stay
                    // correctly numbered) but resolves to no solid color.
                    _ => None,
                });
            }
        }
    }
    if let Some(lst) = direct_child_by_local_name(theme_tree, fmt, b"lnStyleLst") {
        if let RawKind::Element { children, .. } = &theme_tree.node(lst).kind {
            for &entry in children {
                let RawKind::Element { name, attrs, .. } = &theme_tree.node(entry).kind else {
                    continue;
                };
                if local_tag(name) != b"ln" {
                    out.lines.push(None);
                    continue;
                }
                let w = attr_str(attrs, b"w")
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0);
                let color = direct_child_by_local_name(theme_tree, entry, b"solidFill")
                    .and_then(|sf| fill_ref_from_solid_fill_node(theme_tree, sf));
                out.lines.push(color.map(|c| (c, w)));
            }
        }
    }
    out
}

/// Resolve one [`CellFillChoice::MatrixRef`] against the theme's own
/// style matrix: look up `idx` (1-based, `0` reserved for "none"), then
/// substitute the reference's own color wherever the indexed entry
/// authored `a:schemeClr val="phClr"`.
///
/// **Transform composition**: the referencing color's own transform ops
/// run first, then the indexed theme entry's — the reference supplies
/// the color, the matrix entry supplies the styling applied *to* it.
/// (Every Office theme's `idx="1"` fill and line entry is a bare
/// `<a:schemeClr val="phClr"/>` with no transforms at all, so on the
/// corpus this composition is the identity; it is written out because
/// the custom themes that do carry transforms there would otherwise
/// silently lose them.)
///
/// `None` — no color at all — for `idx="0"`, an index past the end of
/// the list, an entry this module does not resolve
/// ([`StyleMatrixLists`]'s own doc comment), a reference with no color
/// child, or an unresolvable `schemeClr`. Never a fabricated color.
fn resolve_style_matrix_ref(
    matrix: StyleMatrix,
    idx: u32,
    color: Option<&FillRef>,
    lists: &StyleMatrixLists,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let slot = usize::try_from(idx.checked_sub(1)?).ok()?;
    let (entry_color, _w) = match matrix {
        StyleMatrix::Fill => (lists.fills.get(slot)?.as_ref()?, 0i64),
        StyleMatrix::Line => {
            let (c, w) = lists.lines.get(slot)?.as_ref()?;
            (c, *w)
        }
    };
    // `phClr` is the placeholder the theme entry authored for "whatever
    // color the reference supplies"; anything else there is a literal
    // the entry chose for itself and the reference does not override.
    let effective = match &entry_color.base {
        FillColorRef::Scheme(n) if n == "phClr" => {
            let color = color?;
            let mut transforms = color.transforms.clone();
            transforms.extend(entry_color.transforms.iter().cloned());
            FillRef {
                base: color.base.clone(),
                transforms,
            }
        }
        _ => entry_color.clone(),
    };
    let rgb = match &effective.base {
        FillColorRef::Srgb(rgb) => *rgb,
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
    };
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &effective.transforms,
    ))
}

/// The `a:ln@w` (EMU) the indexed line-matrix entry declares, for a
/// `a:lnRef` edge that carries no width of its own.
fn style_matrix_line_width(idx: u32, lists: &StyleMatrixLists) -> i64 {
    idx.checked_sub(1)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|slot| lists.lines.get(slot))
        .and_then(|e| e.as_ref())
        .map_or(0, |(_c, w)| *w)
}

/// One `a:fillRef`/`a:lnRef` element -> its [`CellFillChoice::MatrixRef`].
fn matrix_ref_from_node(tree: &RawTree, node: usize, matrix: StyleMatrix) -> CellFillChoice {
    let idx = match &tree.node(node).kind {
        RawKind::Element { attrs, .. } => attr_str(attrs, b"idx")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0),
        _ => 0,
    };
    CellFillChoice::MatrixRef {
        matrix,
        idx,
        // `a:fillRef`/`a:lnRef` hold their color choice as a direct
        // child, the same `EG_ColorChoice` grammar a `a:solidFill` wraps
        // -- so the same reader applies unchanged.
        color: fill_ref_from_solid_fill_node(tree, node),
    }
}

fn attr_str<'a>(attrs: &'a [xenon_xml::rawtree::RawAttr], name: &[u8]) -> Option<&'a str> {
    attrs
        .iter()
        .find(|a| a.name.as_slice() == name)
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
}

fn direct_child_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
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

// ---------------------------------------------------------------------------
// PowerPoint's own built-in table styles
// ---------------------------------------------------------------------------

/// `{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}` — the GUID PowerPoint's UI
/// labels "Medium Style 2 - Accent 1", and the one built-in this corpus
/// actually exercises through an authored-but-undefined `a:tableStyleId`.
const MEDIUM_STYLE_2_ACCENT_1: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

/// A built-in table style's definition, or [`None`] for a GUID this
/// engine has no *measured* definition for.
///
/// **Why this function has to exist at all.** A `.pptx` may name a table
/// style by GUID and never define it: `poi_customGeo.pptx` slide 30
/// authors `<a:tableStyleId>{5C22544A-…}</a:tableStyleId>` while its whole
/// `ppt/tableStyles.xml` is the 182-byte stub
/// `<a:tblStyleLst def="{5C22544A-…}"/>` — a `def` attribute and not one
/// `a:tblStyle` child. ECMA-376 does not define these GUIDs' appearance;
/// they are *application* defaults that PowerPoint ships internally. With
/// nothing to resolve, every cell fell through to no fill at all (plain
/// white cells, dark header text), which is what made that slide the
/// single worst in the measured corpus.
///
/// **Why the values below are theme references and not literal RGB.** The
/// same GUID appears in decks with different themes, so a literal colour
/// would be right on one deck and wrong on the next. Every entry here is a
/// `a:schemeClr` reference plus a transform, resolved per deck through the
/// same [`resolve_cell_fill`] path a file-authored style uses.
///
/// **How it was derived — measurement, not a copied table.** Sampled
/// directly from real PowerPoint COM exports, and cross-checked on two
/// decks whose `accent1` differs, which is what proves the values track
/// the theme rather than one deck's palette:
///
///   * `poi_table-with-different-font-colors.pptx` (`accent1` = `156082`)
///     — slide 1 sets `firstRow`/`lastRow`/`bandRow` over four rows and
///     slide 2 sets `firstCol`/`lastCol`/`bandCol` over four columns, so
///     between them the two slides exercise every part this style paints.
///     Rows/columns measured, outermost inward: `accent1` exactly,
///     `accent1` + `tint 40%`, `accent1` + `tint 20%`, `accent1` exactly.
///   * `poi_customGeo.pptx` slide 30 (`accent1` = `4F81BD`) — header band
///     `accent1` exactly (79, 129, 189), its one data row
///     (208, 216, 232) = `accent1` + `tint 40%`.
///
/// Every one of those samples reproduces to **0/255 per channel** under
/// `xenon_layout::color`'s own linear-light `Tint` arm, on both themes.
/// (That arm's own doc comment records the same finding reached
/// independently from a table-style band fixture, which is a second
/// confirmation of the space these tints are computed in.)
///
/// Middle band (`band2H`/`band2V`) deliberately authors **no** fill: the
/// measured `tint 20%` there is `wholeTbl` showing through, so encoding it
/// twice would only make the two disagree later.
///
/// **Borders** are `lt1` throughout at 12700 EMU (1 pt) — every grid line
/// on both fixtures is white, either pure white where a rule is wide
/// enough to own a pixel or an exact 50/50 blend of white and the cell
/// fill where 1 pt straddles two (`poi_customGeo` slide 30's column rules
/// land at rgb(167, 192, 222), the precise midpoint of `accent1` and
/// white). PowerPoint also draws the `firstRow`/`lastRow` separator at
/// 38100 EMU (3 pt) — measured, 4 px of pure white; the grid painter
/// takes it from the part ([`part_separators`]) and the entry below
/// carries it.
///
/// **Unknown GUIDs return [`None`] on purpose.** A wrong fill is worse
/// than no fill, because no fill at least reads as "unstyled". The other
/// built-in GUIDs this corpus references (`{2D5ABB26-…}`,
/// `{5940675A-…}`, `{80500D46-…}`, `{69012ECD-…}`) are all *defined* in
/// their own files, so they never reach this function; none is guessed at
/// here.
#[must_use]
pub fn builtin_table_style(style_id: &str) -> Option<TableStyleEntry> {
    match style_id {
        MEDIUM_STYLE_2_ACCENT_1 => Some(medium_style_2_accent_1()),
        _ => None,
    }
}

/// [`builtin_table_style`]'s own resolution wrapper, so a caller does not
/// have to spell the order itself.
///
/// **A built-in GUID takes PowerPoint's own definition, not the file's.**
/// Real PowerPoint uses its own definition of a built-in table style even over a file that redefines the GUID
/// (see [`read_tc_tx_style`]'s doc comment): `poi_table-with-different-font-colors.pptx` carries a hand-edited
/// `{5C22544A-...}` that authors `FFFF00` for `firstRow` text, `0000FF` for `lastRow` and `777777` for `wholeTbl`, and
/// PowerPoint's own export paints the header and the last row WHITE and the body black, the stock `lt1` / `dk1`. The built-in
/// table is measured on that very deck (and on `poi_customGeo` slide 30), the header and last-row 3 pt separators included,
/// so it is now what that GUID resolves to; before, the file's body won and its literal colours were dropped by a proxy
/// (`read_tc_tx_style`'s "scheme colours only") that left the header text black. A GUID with no built-in entry is the
/// file's, as before.
///
/// [`Cow`] rather than a reference because a built-in is synthesized on
/// demand and owns itself, while a file-authored entry is borrowed from
/// the parsed list exactly as before.
#[must_use]
pub fn resolve_table_style<'a>(
    list: Option<&'a TableStyleList>,
    style_id: Option<&str>,
) -> Option<std::borrow::Cow<'a, TableStyleEntry>> {
    // Only an *authored* id may reach the built-in table. A table that
    // names no style at all resolves no style, `def` included --
    // `TableStyleList::style_for`'s own doc comment has the fixture that
    // pinned that down, and routing `None` here would undo it.
    if let Some(builtin) = style_id.and_then(builtin_table_style) {
        return Some(std::borrow::Cow::Owned(builtin));
    }
    list.and_then(|l| l.style_for(style_id))
        .map(std::borrow::Cow::Borrowed)
}

/// A `a:schemeClr val="<name>"` fill, optionally under one `a:tint`.
fn scheme_fill(name: &str, tint_pct: Option<i64>) -> CellFillChoice {
    CellFillChoice::Solid(scheme_ref(name, tint_pct))
}

fn scheme_ref(name: &str, tint_pct: Option<i64>) -> FillRef {
    FillRef {
        base: FillColorRef::Scheme(name.to_string()),
        transforms: tint_pct.map(ColorTransformOp::Tint).into_iter().collect(),
    }
}

/// The same `lt1` hairline on all six edges — see [`builtin_table_style`]'s
/// doc comment for the pixels this came from.
fn white_grid() -> [Option<BorderChoice>; BORDER_EDGES] {
    let mut edges: [Option<BorderChoice>; BORDER_EDGES] = Default::default();
    for edge in [
        BorderEdge::Left,
        BorderEdge::Right,
        BorderEdge::Top,
        BorderEdge::Bottom,
        BorderEdge::InsideH,
        BorderEdge::InsideV,
    ] {
        edges[edge.index()] = Some(BorderChoice {
            fill: scheme_fill("lt1", None),
            width_emu: 12_700,
        });
    }
    edges
}

/// `part` with its `edge` redrawn `lt1` at `width_emu`.
fn with_edge(mut part: TableStylePart, edge: BorderEdge, width_emu: i64) -> TableStylePart {
    part.bdr[edge.index()] = Some(BorderChoice {
        fill: scheme_fill("lt1", None),
        width_emu,
    });
    part
}

/// An `accent1`-filled part: white bold text over the flat accent, the
/// treatment measured on `firstRow`/`lastRow`/`firstCol`/`lastCol`.
fn accent_part() -> TableStylePart {
    TableStylePart {
        fill: Some(scheme_fill("accent1", None)),
        bdr: white_grid(),
        tx: TableStyleTextStyle {
            color: Some(scheme_ref("lt1", None)),
            bold: Some(true),
            italic: None,
        },
    }
}

fn medium_style_2_accent_1() -> TableStyleEntry {
    // `tint 40%` bands, no border or text opinion of their own.
    let band = TableStylePart {
        fill: Some(scheme_fill("accent1", Some(40_000))),
        ..TableStylePart::default()
    };
    TableStyleEntry {
        whole_tbl: TableStylePart {
            fill: Some(scheme_fill("accent1", Some(20_000))),
            bdr: white_grid(),
            tx: TableStyleTextStyle {
                color: Some(scheme_ref("dk1", None)),
                bold: None,
                italic: None,
            },
        },
        band1_h: band.clone(),
        // `band2H`/`band2V` author nothing: `wholeTbl`'s own tint 20% is
        // what PowerPoint paints there.
        band2_h: TableStylePart::default(),
        band1_v: band,
        band2_v: TableStylePart::default(),
        // the header's bottom and a total row's top are 3 pt (38100 EMU) lines, 4 px of pure white in PowerPoint's export
        first_row: with_edge(accent_part(), BorderEdge::Bottom, 38_100),
        last_row: with_edge(accent_part(), BorderEdge::Top, 38_100),
        first_col: accent_part(),
        last_col: accent_part(),
        // The four corner parts are left empty: nothing in this corpus
        // puts a cell where two flagged edges meet under this style, so
        // there is no measurement to base them on, and "no opinion" lets
        // the row/column parts above decide rather than inventing a
        // corner treatment.
        nw_cell: TableStylePart::default(),
        ne_cell: TableStylePart::default(),
        sw_cell: TableStylePart::default(),
        se_cell: TableStylePart::default(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::color::ColorTransformOp;
    use xenon_xml::guard::XmlLimits;

    /// Byte-for-byte this task's own real fixture
    /// (`Test_Examples/pptx/python-pptx_test_slides.pptx`'s `ppt/
    /// tableStyles.xml`, confirmed by extracting the real package) —
    /// "Medium Style 2 - Accent 1": `wholeTbl` tint 20000 over accent1,
    /// `band1H` tint 40000 over accent1, `band2H` no fill of its own,
    /// `firstRow`/`lastRow`/`firstCol`/`lastCol` all plain accent1 (no
    /// tint), `band1V`/`band2V` mirror `band1H` (tint 40000)/absent, no
    /// corner cells authored at all.
    fn real_fixture_table_styles_xml() -> Vec<u8> {
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"><a:tblStyle styleId="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" styleName="Medium Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:left></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="20000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1H><a:band2H><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2H><a:band1V><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1V><a:band2V><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2V><a:lastCol><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastCol><a:firstCol><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstCol><a:lastRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:top><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:top></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastRow><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#.to_vec()
    }

    fn real_fixture_style() -> TableStyleEntry {
        let tree = RawTree::parse(&real_fixture_table_styles_xml(), &XmlLimits::default())
            .expect("real fixture parses");
        let list = read_table_style_list(&tree).expect("real fixture is a tblStyleLst");
        list.style_for(Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"))
            .expect("styleId present")
            .clone()
    }

    #[test]
    fn read_table_style_list_reads_the_real_fixtures_def_and_style_id() {
        let tree = RawTree::parse(&real_fixture_table_styles_xml(), &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        assert_eq!(
            list.def_style_id.as_deref(),
            Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}")
        );
        assert!(list
            .style_for(Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"))
            .is_some());
    }

    #[test]
    fn style_for_falls_back_to_def_only_for_an_unknown_id_never_an_absent_one() {
        let tree = RawTree::parse(&real_fixture_table_styles_xml(), &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let def_entry = list
            .style_for(Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"))
            .unwrap();

        // No a:tableStyleId authored at all: no style, not `def` --
        // see `style_for`'s own doc comment for the fixture that pins it.
        assert_eq!(list.style_for(None), None);
        // An id that isn't in the list.
        assert_eq!(
            list.style_for(Some("{00000000-0000-0000-0000-000000000000}")),
            Some(def_entry)
        );
    }

    #[test]
    fn read_table_style_list_none_when_root_is_not_tbl_style_lst() {
        let xml = br#"<a:notTblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).unwrap();
        assert!(read_table_style_list(&tree).is_none());
    }

    // ---------------------------------------- unsupported `a:font` choice
    // (`tc_tx_style_uses_unsupported_font_choice` / `read_table_style_entry`'s
    // own doc comments have the full evidence trail: real Apache POI bug
    // 68703, and a real PowerPoint 16.0 render of the exact fixture below
    // showing none of this style's colors applied anywhere, not even
    // `wholeTbl`'s own well-formed `a:tcStyle/a:fill`).

    /// Byte-for-byte `Test_Examples/pptx/poi_bug68703.pptx`'s own `ppt/
    /// tableStyles.xml` (confirmed by extracting the real package): one
    /// `a:tblStyle` ("Table_0", also the list's own `@def`) whose
    /// `wholeTbl`/`lastCol`/`firstCol`/`lastRow`/`firstRow` parts each pair
    /// a well-formed `a:tcStyle/a:fill` with a `a:tcTxStyle` that uses
    /// `<a:font>` (not `<a:fontRef>`) -- `band1H`/`band2H`/`band1V`/
    /// `band2V`/`seCell`/`swCell`/`neCell`/`nwCell` all carry an empty,
    /// opinion-free `<a:tcTxStyle/>`.
    fn real_fixture_bug68703_table_styles_xml() -> Vec<u8> {
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{80500D46-97BE-4507-B105-7B12F621EFCF}"><a:tblStyle styleId="{80500D46-97BE-4507-B105-7B12F621EFCF}" styleName="Table_0"><a:wholeTbl><a:tcTxStyle b="off" i="off"><a:font><a:latin typeface="Calibri"/><a:ea typeface="Calibri"/><a:cs typeface="Calibri"/></a:font><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="12700" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:left><a:right><a:ln w="12700" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:right><a:top><a:ln w="12700" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:top><a:bottom><a:ln w="12700" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:bottom><a:insideH><a:ln w="12700" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:insideH><a:insideV><a:ln w="12700" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:insideV></a:tcBdr><a:fill><a:solidFill><a:srgbClr val="E8ECF4"/></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcTxStyle/><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:srgbClr val="CFD7E7"/></a:solidFill></a:fill></a:tcStyle></a:band1H><a:band2H><a:tcTxStyle/><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2H><a:band1V><a:tcTxStyle/><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:srgbClr val="CFD7E7"/></a:solidFill></a:fill></a:tcStyle></a:band1V><a:band2V><a:tcTxStyle/><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2V><a:lastCol><a:tcTxStyle b="on" i="off"><a:font><a:latin typeface="Calibri"/><a:ea typeface="Calibri"/><a:cs typeface="Calibri"/></a:font><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastCol><a:firstCol><a:tcTxStyle b="on" i="off"><a:font><a:latin typeface="Calibri"/><a:ea typeface="Calibri"/><a:cs typeface="Calibri"/></a:font><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstCol><a:lastRow><a:tcTxStyle b="on" i="off"><a:font><a:latin typeface="Calibri"/><a:ea typeface="Calibri"/><a:cs typeface="Calibri"/></a:font><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:top><a:ln w="38100" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:top></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastRow><a:seCell><a:tcTxStyle/><a:tcStyle><a:tcBdr/></a:tcStyle></a:seCell><a:swCell><a:tcTxStyle/><a:tcStyle><a:tcBdr/></a:tcStyle></a:swCell><a:firstRow><a:tcTxStyle b="on" i="off"><a:font><a:latin typeface="Calibri"/><a:ea typeface="Calibri"/><a:cs typeface="Calibri"/></a:font><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100" cap="flat" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:prstDash val="solid"/><a:round/><a:headEnd type="none" w="sm" len="sm"/><a:tailEnd type="none" w="sm" len="sm"/></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow><a:neCell><a:tcTxStyle/><a:tcStyle><a:tcBdr/></a:tcStyle></a:neCell><a:nwCell><a:tcTxStyle/><a:tcStyle><a:tcBdr/></a:tcStyle></a:nwCell></a:tblStyle></a:tblStyleLst>"#.to_vec()
    }

    #[test]
    fn tc_tx_style_uses_unsupported_font_choice_true_for_the_real_bug68703_first_row_part() {
        let tree =
            RawTree::parse(&real_fixture_bug68703_table_styles_xml(), &XmlLimits::default())
                .unwrap();
        // Walk to the one <a:tblStyle>'s <a:firstRow> child directly.
        let root = tree.root_index();
        let tbl_style = direct_child_by_local_name(&tree, root, b"tblStyle").unwrap();
        let first_row = direct_child_by_local_name(&tree, tbl_style, b"firstRow").unwrap();
        assert!(tc_tx_style_uses_unsupported_font_choice(&tree, first_row));
    }

    #[test]
    fn tc_tx_style_uses_unsupported_font_choice_false_for_the_real_bug68703_band1_h_part() {
        // band1H's own <a:tcTxStyle/> is empty (no <a:font> child at all) --
        // must not false-positive just because the *entry* elsewhere does.
        let tree =
            RawTree::parse(&real_fixture_bug68703_table_styles_xml(), &XmlLimits::default())
                .unwrap();
        let root = tree.root_index();
        let tbl_style = direct_child_by_local_name(&tree, root, b"tblStyle").unwrap();
        let band1_h = direct_child_by_local_name(&tree, tbl_style, b"band1H").unwrap();
        assert!(!tc_tx_style_uses_unsupported_font_choice(&tree, band1_h));
    }

    #[test]
    fn tc_tx_style_uses_unsupported_font_choice_false_for_the_good_fixtures_whole_tbl_part() {
        // The pre-existing python-pptx_test_slides fixture uses <a:fontRef>
        // throughout -- must never be flagged.
        let tree = RawTree::parse(&real_fixture_table_styles_xml(), &XmlLimits::default()).unwrap();
        let root = tree.root_index();
        let tbl_style = direct_child_by_local_name(&tree, root, b"tblStyle").unwrap();
        let whole_tbl = direct_child_by_local_name(&tree, tbl_style, b"wholeTbl").unwrap();
        assert!(!tc_tx_style_uses_unsupported_font_choice(&tree, whole_tbl));
    }

    #[test]
    fn read_table_style_list_excludes_the_real_bug68703_entry_entirely() {
        let tree =
            RawTree::parse(&real_fixture_bug68703_table_styles_xml(), &XmlLimits::default())
                .unwrap();
        let list = read_table_style_list(&tree).expect("root is a tblStyleLst");
        // The list's own `@def` is preserved (parsed structurally, not
        // conditioned on the entry surviving)...
        assert_eq!(
            list.def_style_id.as_deref(),
            Some("{80500D46-97BE-4507-B105-7B12F621EFCF}")
        );
        // ...but the one entry itself never made it into `entries`, so
        // neither an exact-id lookup nor the `def` fallback resolve it.
        assert!(list
            .style_for(Some("{80500D46-97BE-4507-B105-7B12F621EFCF}"))
            .is_none());
        assert!(list.style_for(None).is_none());
    }

    #[test]
    fn resolve_cell_fill_resolves_none_everywhere_for_the_real_bug68703_fixture() {
        // End-to-end: even the header cell (firstRow=true, firstCol=true,
        // the exact position that used to resolve accent1) must resolve to
        // no fill at all, matching a real PowerPoint 16.0 render of this
        // exact fixture (pixel-sampled: the header row is pure
        // (255,255,255), not this style's own wholeTbl E8ECF4, let alone
        // firstRow's accent1).
        let tree =
            RawTree::parse(&real_fixture_bug68703_table_styles_xml(), &XmlLimits::default())
                .unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let style = list.style_for(Some("{80500D46-97BE-4507-B105-7B12F621EFCF}"));
        assert!(style.is_none());

        let (clr_map, scheme) = accent1_scheme();
        let header_pos = CellPosition {
            row_idx: 0,
            col_idx: 0,
            row_count: 11,
            col_count: 2,
            first_row_flag: true,
            last_row_flag: false,
            first_col_flag: true,
            last_col_flag: false,
            band_row_flag: true,
            band_col_flag: false,
        };
        assert_eq!(
            resolve_cell_fill(
                style,
                None,
                header_pos,
                &clr_map,
                &scheme,
                &StyleMatrixLists::default(),
            ),
            None
        );
    }

    #[test]
    fn whole_tbl_fill_resolves_the_real_fixtures_accent1_tint_20000() {
        let style = real_fixture_style();
        assert!(matches!(
            style.whole_tbl.fill,
            Some(CellFillChoice::Solid(FillRef {
                base: FillColorRef::Scheme(ref name),
                ..
            })) if name == "accent1"
        ));
        if let Some(CellFillChoice::Solid(FillRef { transforms, .. })) = &style.whole_tbl.fill {
            assert_eq!(transforms, &[ColorTransformOp::Tint(20_000)]);
        } else {
            panic!("expected a solid fill");
        }
    }

    #[test]
    fn band2_h_has_no_fill_opinion_of_its_own() {
        let style = real_fixture_style();
        assert_eq!(style.band2_h.fill, None);
    }

    #[test]
    fn first_row_fill_resolves_plain_accent1_no_tint() {
        let style = real_fixture_style();
        assert!(matches!(
            &style.first_row.fill,
            Some(CellFillChoice::Solid(FillRef { transforms, .. })) if transforms.is_empty()
        ));
    }

    // ----------------------------------------------------- resolve_cell_fill

    fn accent1_scheme() -> (ClrMap, ColorScheme) {
        // `crate::theme`'s own real read path (`read_color_scheme`) needs a
        // whole `<a:clrScheme>` tree; building the tiny end-to-end tree here
        // once, reused by every resolve_cell_fill test below, is simpler
        // than hand-populating ColorScheme's private slots (no public
        // constructor exists on purpose -- REL-REQ-5 posture, a scheme is
        // always read from real XML, never assembled ad hoc in production
        // code).
        let theme_xml = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2><a:accent1><a:srgbClr val="4F81BD"/></a:accent1><a:accent2><a:srgbClr val="C0504D"/></a:accent2><a:accent3><a:srgbClr val="9BBB59"/></a:accent3><a:accent4><a:srgbClr val="8064A2"/></a:accent4><a:accent5><a:srgbClr val="4BACC6"/></a:accent5><a:accent6><a:srgbClr val="F79646"/></a:accent6><a:hlink><a:srgbClr val="0000FF"/></a:hlink><a:folHlink><a:srgbClr val="800080"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>"#;
        let tree = RawTree::parse(theme_xml, &XmlLimits::default()).unwrap();
        let scheme = crate::theme::read_color_scheme(&tree).unwrap();

        // `resolve_scheme_color_name`'s own contract: `"accent1"` is BOTH
        // a `p:clrMap` attribute name and a raw scheme-slot name (ECMA's
        // twelve-name namespace overlaps on purpose), and the mapped-name
        // branch is checked first -- so even a same-named slot needs a
        // real `p:clrMap` to resolve through, not `ClrMap::default()`'s
        // all-`None` mapping (which every real slideMaster's own `p:clrMap`
        // never actually is; every real deck's own `accent1="accent1"` is
        // the identity mapping used here, same as this project's own
        // `theme.rs` test fixtures build).
        let master_xml = br#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#;
        let master_tree = RawTree::parse(master_xml, &XmlLimits::default()).unwrap();
        let clr_map = crate::theme::read_clr_map(&master_tree).unwrap();

        (clr_map, scheme)
    }

    fn pos(
        row_idx: usize,
        col_idx: usize,
        row_count: usize,
        col_count: usize,
        first_row: bool,
        band_row: bool,
    ) -> CellPosition {
        CellPosition {
            row_idx,
            col_idx,
            row_count,
            col_count,
            first_row_flag: first_row,
            last_row_flag: false,
            first_col_flag: false,
            last_col_flag: false,
            band_row_flag: band_row,
            band_col_flag: false,
        }
    }

    #[test]
    fn resolve_cell_fill_header_row_is_plain_accent1() {
        let style = real_fixture_style();
        let (clr_map, scheme) = accent1_scheme();
        let resolved = resolve_cell_fill(
            Some(&style),
            None,
            pos(0, 0, 2, 2, true, true),
            &clr_map,
            &scheme,
            &StyleMatrixLists::default(),
        )
        .expect("firstRow must resolve a fill");
        assert_eq!((resolved.r, resolved.g, resolved.b), (0x4F, 0x81, 0xBD));
    }

    #[test]
    fn resolve_cell_fill_data_row_is_band1_h_tint_40000_not_whole_tbl_tint_20000() {
        let style = real_fixture_style();
        let (clr_map, scheme) = accent1_scheme();
        // Row 1 is the table's only data row (firstRow consumes row 0);
        // adjusted index 0 -> band1H, per this module's own documented
        // "adjusted row 0 is even -> band1H" numbering.
        let resolved = resolve_cell_fill(
            Some(&style),
            None,
            pos(1, 0, 2, 2, true, true),
            &clr_map,
            &scheme,
            &StyleMatrixLists::default(),
        )
        .expect("band1H must resolve a fill");
        let expected = apply_color_transforms(
            (0x4F, 0x81, 0xBD),
            &[ColorTransformOp::Tint(40_000)],
        );
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
        // And it must genuinely differ from wholeTbl's own tint 20000 --
        // proving band1H really did override, not just "some accent1
        // shade happened to match."
        let whole_tbl_only = apply_color_transforms(
            (0x4F, 0x81, 0xBD),
            &[ColorTransformOp::Tint(20_000)],
        );
        assert_ne!(resolved.r, whole_tbl_only.r);
    }

    #[test]
    fn resolve_cell_fill_direct_override_wins_over_table_style() {
        let style = real_fixture_style();
        let (clr_map, scheme) = accent1_scheme();
        let direct = CellFillChoice::Solid(FillRef {
            base: FillColorRef::Srgb(crate::theme::Rgb {
                r: 0x11,
                g: 0x22,
                b: 0x33,
            }),
            transforms: Vec::new(),
        });
        let resolved = resolve_cell_fill(
            Some(&style),
            Some(&direct),
            pos(0, 0, 2, 2, true, true),
            &clr_map,
            &scheme,
            &StyleMatrixLists::default(),
        )
        .expect("direct override must resolve");
        assert_eq!((resolved.r, resolved.g, resolved.b), (0x11, 0x22, 0x33));
    }

    #[test]
    fn resolve_cell_fill_no_style_and_no_direct_resolves_none() {
        assert_eq!(
            resolve_cell_fill(
                None,
                None,
                pos(0, 0, 1, 1, false, false),
                &ClrMap::default(),
                &ColorScheme::default(),
                &StyleMatrixLists::default(),
            ),
            None
        );
    }

    #[test]
    fn resolve_cell_fill_explicit_no_fill_at_the_winning_layer_clears_the_color() {
        let mut style = real_fixture_style();
        // Force wholeTbl itself to an explicit noFill and disable every
        // more-specific layer via position flags -- the resolved fill must
        // be None, not silently fall through to some other layer's color.
        style.whole_tbl.fill = Some(CellFillChoice::NoFill);
        let (clr_map, scheme) = accent1_scheme();
        assert_eq!(
            resolve_cell_fill(
                Some(&style),
                None,
                pos(0, 0, 2, 2, false, false),
                &clr_map,
                &scheme,
                &StyleMatrixLists::default(),
            ),
            None
        );
    }
    // -------------------------------------- `a:fillRef`/`a:lnRef` +
    // `a:tcTxStyle` (the style-matrix and text layers). Every fixture
    // string below is copied byte-for-byte out of the real
    // `poi_table-with-theme.pptx` package -- its "Light Style 2 -
    // Accent 1" table style (which expresses its header fill and every
    // outer border as a style-matrix reference, not an inline fill) and
    // its Office theme's own `a:fmtScheme`.

    /// The `a:fmtScheme` shape every stock Office theme has, cut down to
    /// the two lists this module reads: `fillStyleLst` entry 1 is a bare
    /// `phClr` solid, entries 2-3 are gradients (deliberately kept so the
    /// "an unresolved entry still occupies its index" behaviour is under
    /// test); `lnStyleLst` entry 1 is a 6350 EMU `phClr` line.
    fn office_theme_xml() -> Vec<u8> {
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="Office"/><a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="67000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="94000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln><a:ln w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln><a:ln w="19050" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln></a:lnStyleLst></a:fmtScheme></a:themeElements></a:theme>"#.to_vec()
    }

    /// `poi_table-with-theme.pptx`'s own `ppt/tableStyles.xml` entry for
    /// "Light Style 2 - Accent 1", byte-for-byte: `wholeTbl` draws its
    /// four outer edges through `a:lnRef idx="1"` (accent1) and
    /// explicitly *nothing* inside (`a:ln/a:noFill` on insideH/insideV),
    /// and `firstRow` fills through `a:fillRef idx="1"` (accent1) with
    /// white bold text.
    fn light_style_2_accent1_xml() -> Vec<u8> {
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{69012ECD-51FC-41F1-AA8D-1B2483CD663E}"><a:tblStyle styleId="{69012ECD-51FC-41F1-AA8D-1B2483CD663E}" styleName="Light Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:scrgbClr r="0" g="0" b="0"/></a:fontRef><a:schemeClr val="tx1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:left><a:right><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:right><a:top><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:top><a:bottom><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:bottom><a:insideH><a:ln><a:noFill/></a:ln></a:insideH><a:insideV><a:ln><a:noFill/></a:ln></a:insideV></a:tcBdr><a:fill><a:noFill/></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr><a:top><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:top><a:bottom><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:bottom></a:tcBdr></a:tcStyle></a:band1H><a:lastCol><a:tcTxStyle b="on"/><a:tcStyle><a:tcBdr/></a:tcStyle></a:lastCol><a:firstCol><a:tcTxStyle b="on"/><a:tcStyle><a:tcBdr/></a:tcStyle></a:firstCol><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:scrgbClr r="0" g="0" b="0"/></a:fontRef><a:schemeClr val="bg1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#.to_vec()
    }

    fn office_matrix() -> StyleMatrixLists {
        let tree = RawTree::parse(&office_theme_xml(), &XmlLimits::default()).unwrap();
        read_style_matrix(&tree)
    }

    /// `poi_table-with-theme.pptx`'s own master clrMap is the identity
    /// (`bg1="lt1" tx1="dk1" ...`), so `bg1` -> `lt1` -> white and
    /// `tx1` -> `dk1` -> black.
    fn office_scheme() -> (ClrMap, ColorScheme) {
        let tree = RawTree::parse(&office_theme_xml(), &XmlLimits::default()).unwrap();
        let scheme = crate::theme::read_color_scheme(&tree).unwrap();
        let master_xml = br#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#;
        let master_tree = RawTree::parse(master_xml, &XmlLimits::default()).unwrap();
        let clr_map = crate::theme::read_clr_map(&master_tree).unwrap();
        (clr_map, scheme)
    }

    fn light_style_2() -> TableStyleEntry {
        let tree = RawTree::parse(&light_style_2_accent1_xml(), &XmlLimits::default()).unwrap();
        read_table_style_list(&tree)
            .unwrap()
            .style_for(Some("{69012ECD-51FC-41F1-AA8D-1B2483CD663E}"))
            .unwrap()
            .clone()
    }

    #[test]
    fn style_matrix_keeps_unresolvable_entries_in_their_own_index_slot() {
        let m = office_matrix();
        // Three fill entries: 1 solid (resolves), 2 gradients (do not) --
        // all three present, so `idx="3"` still means the third entry.
        assert_eq!(m.fills.len(), 3);
        assert!(m.fills[0].is_some());
        assert_eq!(m.fills[1], None);
        assert_eq!(m.fills[2], None);
        assert_eq!(m.lines.len(), 3);
        assert_eq!(m.lines[0].as_ref().map(|(_, w)| *w), Some(6350));
    }

    /// **The header row's 3 pt separator.** `Medium Style 2 - Accent 1` (the real fixture's own `tableStyles.xml` entry) draws every grid line `lt1` at
    /// 1 pt except `a:firstRow`'s `a:bottom` and `a:lastRow`'s `a:top`, 38100 EMU: 4 px of pure white in PowerPoint's export. They are the style's
    /// part-level separators when the table's flags are on, and only then; an interior line is the plain 1 pt one and so is not reported.
    #[test]
    fn part_separators_finds_the_three_point_lines_under_a_header_and_over_a_total_row() {
        let style = real_fixture_style();
        let (clr_map, scheme) = accent1_scheme();
        let m = StyleMatrixLists::default();
        let table = |first_row: bool, last_row: bool| CellPosition {
            row_idx: 0,
            col_idx: 0,
            row_count: 4,
            col_count: 3,
            first_row_flag: first_row,
            last_row_flag: last_row,
            first_col_flag: false,
            last_col_flag: false,
            band_row_flag: true,
            band_col_flag: false,
        };
        let line = |op: EdgeOpinion| op.flatten().map(|(c, w)| ((c.r, c.g, c.b), w));
        let both = part_separators(Some(&style), table(true, true), &clr_map, &scheme, &m);
        assert_eq!(line(both.first_row_bottom), Some(((255, 255, 255), 38_100)));
        assert_eq!(line(both.last_row_top), Some(((255, 255, 255), 38_100)));
        assert_eq!(
            both.first_col_right, None,
            "the style has no first-column line"
        );
        // the flags are the table's: a header row with no `firstRow` flag is an ordinary row
        let none = part_separators(Some(&style), table(false, false), &clr_map, &scheme, &m);
        assert_eq!(none, PartSeparators::default());
        let header_only = part_separators(Some(&style), table(true, false), &clr_map, &scheme, &m);
        assert_eq!(
            line(header_only.first_row_bottom),
            Some(((255, 255, 255), 38_100))
        );
        assert_eq!(header_only.last_row_top, None);
        // a one-row table is its own header: the line under it is the first row's bottom; with a `lastRow` flag too there is no second row to put a top on
        let one_row = CellPosition {
            row_count: 1,
            ..table(true, true)
        };
        let single = part_separators(Some(&style), one_row, &clr_map, &scheme, &m);
        assert_eq!(
            line(single.first_row_bottom),
            Some(((255, 255, 255), 38_100))
        );
        assert_eq!(single.last_row_top, None);
        // no style, no separators
        assert_eq!(
            part_separators(None, table(true, true), &clr_map, &scheme, &m),
            PartSeparators::default()
        );
    }

    /// **A built-in GUID takes PowerPoint's own definition.** `poi_table-with-different-font-colors.pptx` hand-edits its `{5C22544A-...}` entry to
    /// author `firstRow` text as a literal `FFFF00` and PowerPoint's export paints the header WHITE, the stock `lt1`. The file's entry, read as the
    /// file has it, leaves the header text black (a literal there is not applied, so it falls through to `wholeTbl`); the resolved style is the built-in and gives `lt1`.
    #[test]
    fn a_built_in_guid_resolves_to_powerpoints_definition_not_the_files_edit() {
        let xml = String::from_utf8(real_fixture_table_styles_xml()).unwrap();
        let first_row = xml.find("<a:firstRow>").expect("a firstRow part");
        let tx = xml[first_row..]
            .find("<a:schemeClr val=\"lt1\"/></a:tcTxStyle>")
            .map(|i| first_row + i)
            .expect("firstRow's own text colour");
        let edited = format!(
            "{}<a:srgbClr val=\"FFFF00\"/></a:tcTxStyle>{}",
            &xml[..tx],
            &xml[tx + "<a:schemeClr val=\"lt1\"/></a:tcTxStyle>".len()..]
        );
        let tree = RawTree::parse(edited.as_bytes(), &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let (clr_map, scheme) = accent1_scheme();
        let m = StyleMatrixLists::default();
        let header = pos(0, 0, 4, 3, true, false);
        let colour = |style: &TableStyleEntry| {
            resolve_cell_text_style(Some(style), header, &clr_map, &scheme, &m)
                .color
                .map(|c| (c.r, c.g, c.b))
        };
        let files = list.style_for(Some(MEDIUM_STYLE_2_ACCENT_1)).unwrap();
        assert_eq!(
            colour(files),
            Some((0, 0, 0)),
            "the edited entry's literal colour is not applied: the header falls through to wholeTbl's black"
        );
        let resolved = resolve_table_style(Some(&list), Some(MEDIUM_STYLE_2_ACCENT_1)).unwrap();
        assert_eq!(
            colour(&resolved),
            Some((255, 255, 255)),
            "PowerPoint's own header text is lt1"
        );
        // a GUID with no built-in entry is the file's (here, as for any unknown id, the list's `def`), and no id is no style
        let other =
            resolve_table_style(Some(&list), Some("{00000000-0000-0000-0000-000000000000}"))
                .unwrap();
        assert!(matches!(other, std::borrow::Cow::Borrowed(_)));
        assert!(resolve_table_style(Some(&list), None).is_none());
    }

    #[test]
    fn first_row_fill_ref_resolves_plain_accent1() {
        let style = light_style_2();
        let (clr_map, scheme) = office_scheme();
        // `a:fillRef idx="1"` + accent1, through a `fillStyleLst` entry 1
        // that is a bare `phClr` solid: exactly the theme's own accent1,
        // no transform. 4472C4 is what real PowerPoint paints on this
        // fixture's header row (sampled from the ground-truth export).
        let resolved = resolve_cell_fill(
            Some(&style),
            None,
            pos(0, 0, 2, 1, true, false),
            &clr_map,
            &scheme,
            &office_matrix(),
        )
        .expect("firstRow's a:fillRef must resolve");
        assert_eq!((resolved.r, resolved.g, resolved.b), (0x44, 0x72, 0xC4));
    }

    #[test]
    fn whole_tbl_ln_ref_resolves_accent1_at_the_themes_own_width() {
        let style = light_style_2();
        let (clr_map, scheme) = office_scheme();
        let (color, width) = resolve_cell_border(
            Some(&style),
            pos(0, 0, 2, 1, false, false),
            BorderEdge::Left,
            &clr_map,
            &scheme,
            &office_matrix(),
        )
        .expect("wholeTbl's a:lnRef must resolve");
        assert_eq!((color.r, color.g, color.b), (0x44, 0x72, 0xC4));
        // `a:lnRef` carries no @w of its own; lnStyleLst entry 1 does.
        assert_eq!(width, 6350);
    }

    #[test]
    fn border_opinion_separates_no_opinion_from_explicitly_not_drawn() {
        let style = light_style_2();
        let (clr_map, scheme) = office_scheme();
        let m = office_matrix();
        let p = pos(0, 0, 2, 1, false, false);
        // insideH: wholeTbl says <a:ln><a:noFill/></a:ln> -- an explicit
        // "draw nothing", which a caller must not paper over with its own
        // fallback colour.
        assert_eq!(
            resolve_cell_border_opinion(Some(&style), p, BorderEdge::InsideH, &clr_map, &scheme, &m),
            Some(None)
        );
        // A style with no opinion at all about an edge reports the outer
        // `None`, so the caller's fallback still applies. `firstCol`
        // authors an empty <a:tcBdr/>, and nothing else in this entry
        // touches insideV for a plain interior cell... except wholeTbl,
        // which does -- so use an entry-free style instead.
        assert_eq!(
            resolve_cell_border_opinion(
                None,
                p,
                BorderEdge::InsideV,
                &clr_map,
                &scheme,
                &m
            ),
            None
        );
    }

    #[test]
    fn tc_tx_style_layers_each_field_independently() {
        let style = light_style_2();
        let (clr_map, scheme) = office_scheme();
        let m = office_matrix();
        // Header cell: firstRow authors both a colour (bg1 -> white) and
        // b="on".
        let header = resolve_cell_text_style(
            Some(&style),
            pos(0, 0, 2, 1, true, false),
            &clr_map,
            &scheme,
            &m,
        );
        assert_eq!(
            header.color.map(|c| (c.r, c.g, c.b)),
            Some((0xFF, 0xFF, 0xFF))
        );
        assert_eq!(header.bold, Some(true));

        // A first-column body cell: `firstCol` authors `<a:tcTxStyle
        // b="on"/>` -- weight only. `wholeTbl`'s own tx1 (black) colour
        // must survive that layer rather than being cleared by it.
        let first_col_body = CellPosition {
            row_idx: 1,
            col_idx: 0,
            row_count: 2,
            col_count: 1,
            first_row_flag: true,
            last_row_flag: false,
            first_col_flag: true,
            last_col_flag: false,
            band_row_flag: false,
            band_col_flag: false,
        };
        let body = resolve_cell_text_style(Some(&style), first_col_body, &clr_map, &scheme, &m);
        assert_eq!(body.color.map(|c| (c.r, c.g, c.b)), Some((0x00, 0x00, 0x00)));
        assert_eq!(body.bold, Some(true));
    }

    #[test]
    fn style_matrix_ref_to_index_zero_resolves_nothing() {
        // ECMA reserves idx="0" for "no fill"/"no line" -- it is not a
        // 0-based pointer at the first entry.
        assert_eq!(
            resolve_style_matrix_ref(
                StyleMatrix::Fill,
                0,
                Some(&FillRef {
                    base: FillColorRef::Scheme("accent1".to_string()),
                    transforms: Vec::new(),
                }),
                &office_matrix(),
                &office_scheme().0,
                &office_scheme().1,
            ),
            None
        );
    }
}
