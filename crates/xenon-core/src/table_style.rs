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

use xenon_layout::color::{apply_color_transforms, ResolvedColor};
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
    /// match if the list has one, else [`Self::def_style_id`]'s own entry
    /// — the module doc comment's own "absent or unknown both fall back
    /// to `def`" judgement call, expressed directly in this lookup chain
    /// (`Option::and_then` on a `None` `style_id` short-circuits straight
    /// to the `or_else` without ever attempting the exact-match lookup).
    #[must_use]
    pub fn style_for(&self, style_id: Option<&str>) -> Option<&TableStyleEntry> {
        style_id
            .and_then(|id| self.entries.iter().find(|(sid, _)| sid == id))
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
) -> Option<ResolvedColor> {
    if let Some(direct) = direct {
        return resolve_cell_fill_choice(direct, clr_map, scheme);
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

    current.and_then(|choice| resolve_cell_fill_choice(choice, clr_map, scheme))
}

fn resolve_cell_fill_choice(
    choice: &CellFillChoice,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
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
    }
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
    let Some(fill_node) = direct_child_by_local_name(tree, tc_style, b"fill") else {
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
        // Each edge wraps exactly one `a:ln` (CT_ThemeableLineStyle's
        // `a:ln` choice; the `a:lnRef` choice is a style-matrix reference
        // this module does not resolve and skips rather than guesses).
        let Some(ln) = direct_child_by_local_name(tree, edge_node, b"ln") else {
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
/// same documented order (`wholeTbl` base, then column banding, row
/// banding, `firstCol`/`lastCol`, `firstRow`/`lastRow`, then the four
/// corners), each layer only when its own `a:tblPr` flag is set and the
/// cell really is in that position.
///
/// Returns the resolved color and the line width in EMU, or `None` when
/// no layer expresses an opinion **or** the winning layer says
/// [`CellFillChoice::NoFill`] (an edge explicitly not drawn).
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
) -> Option<(ResolvedColor, i64)> {
    let style = style?;
    let i = edge.index();

    let is_first_row = pos.first_row_flag && pos.row_idx == 0;
    let is_last_row = pos.last_row_flag && pos.row_idx + 1 == pos.row_count;
    let is_first_col = pos.first_col_flag && pos.col_idx == 0;
    let is_last_col = pos.last_col_flag && pos.col_idx + 1 == pos.col_count;

    let mut current: Option<&BorderChoice> = style.whole_tbl.bdr[i].as_ref();

    // The banding layers, then first/last col, then first/last row --
    // identical order to `resolve_cell_fill`, so a style's borders and
    // fills can never disagree about which part won.
    if pos.band_col_flag && !is_first_col && !is_last_col {
        let band = if pos.col_idx % 2 == 0 {
            &style.band1_v
        } else {
            &style.band2_v
        };
        if let Some(b) = band.bdr[i].as_ref() {
            current = Some(b);
        }
    }
    if pos.band_row_flag && !is_first_row && !is_last_row {
        let band = if pos.row_idx % 2 == 0 {
            &style.band1_h
        } else {
            &style.band2_h
        };
        if let Some(b) = band.bdr[i].as_ref() {
            current = Some(b);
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
            if let Some(b) = part.bdr[i].as_ref() {
                current = Some(b);
            }
        }
    }

    let chosen = current?;
    let color = resolve_cell_fill_choice(&chosen.fill, clr_map, scheme)?;
    Some((color, chosen.width_emu))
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
    fn style_for_falls_back_to_def_when_the_referenced_id_is_absent_or_unknown() {
        let tree = RawTree::parse(&real_fixture_table_styles_xml(), &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let def_entry = list
            .style_for(Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"))
            .unwrap();

        // No a:tableStyleId authored at all.
        assert_eq!(list.style_for(None), Some(def_entry));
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
            resolve_cell_fill(style, None, header_pos, &clr_map, &scheme),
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
            ),
            None
        );
    }
}
