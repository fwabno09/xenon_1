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
//! text content). An **absent** `a:tableStyleId` means the table has no
//! style at all — `a:tblStyleLst@def` is *not* applied.
//!
//! This reverses an earlier judgement call in this module, which read
//! `def`'s own name ("the default table style for this list") as also
//! covering the absent case, reasoning that "an inserted table is never
//! unstyled" in the PowerPoint UI. That reasoning conflates authoring
//! with rendering, and a real PowerPoint render disproves it directly:
//! `Test_Examples/pptx/poi_table-with-no-theme.pptx` authors
//! `<a:tblPr firstRow="1" bandRow="1"/>` with **no** `a:tableStyleId`,
//! while its own `ppt/tableStyles.xml` carries
//! `def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"` (Medium Style 2 -
//! Accent 1, a heavily blue banded style). PowerPoint renders that table
//! completely unstyled — white cells, thin black grid lines — not blue.
//! `def` is the style the UI assigns to a table it is about to create;
//! it is not a render-time fallback for a table that already exists
//! without one.
//!
//! An id that *is* authored but names an entry the list does not contain
//! still falls back to `def`. That case is a malformed reference rather
//! than a deliberate "no style" statement, no fixture in this workspace
//! exercises it, and leaving the existing behaviour alone keeps this
//! change to the one case that has real evidence behind it.
//!
//! **`a:tcTxStyle` (per-part text colour/bold) is deliberately still not
//! read**, and the reason is now measured rather than assumed. It was
//! implemented and then withdrawn: real PowerPoint does **not** use the
//! `ppt/tableStyles.xml` part's own content for a **built-in** table
//! style GUID — it uses its own baked-in definition and treats the part
//! as a cache. `Test_Examples/pptx/poi_table-with-different-font-colors
//! .pptx` proves it: its part authors
//! `<a:wholeTbl><a:tcTxStyle>…<a:srgbClr val="777777"/>` and
//! `<a:firstRow><a:tcTxStyle b="on">…<a:srgbClr val="FFFF00"/>` (grey
//! body text, YELLOW header text) under styleId
//! `{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}` = "Medium Style 2 - Accent
//! 1", and PowerPoint renders that deck with plain black body text and
//! WHITE header text — its own built-in colours, not the file's.
//! Honouring the part therefore moved that fixture *away* from
//! PowerPoint (1.99% -> 2.14% differing pixels) for a fraction of a
//! percent gained elsewhere. Closing this properly needs the built-in
//! style table itself, not more parsing. The cell fill/border sides are
//! unaffected: no fixture in this workspace disagrees with PowerPoint on
//! those.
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
//! is that same excluded entry, or names nothing else). A real PowerPoint
//! 16.0 render of that exact fixture (`Test_Examples/pptx/
//! poi_bug68703.pptx`), independently confirmed via live COM automation
//! (`Table.Cell(r,c).Shape.Fill` reports the fully-resolved style — this
//! module's own literal reading agrees with the object model exactly —
//! while `Slide.Export`'s own PNG shows none of that table's cells
//! painted with any of its style's colors, including `wholeTbl`'s own
//! fill this module already parses without any issue of its own),
//! confirms real PowerPoint's rendering pipeline discards the whole
//! `a:tblStyle` entry, not just the malformed parts' own text color. This
//! is a deliberate choice to match what PowerPoint actually paints over
//! what its own object model reports for this one construct — see
//! `docs/PROGRESS.md`'s dated entry for the full evidence trail on both
//! sides.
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
    color_transform_ops_from_children, fill_style_slot_phclr_ops, line_style_slot_phclr_ops,
    line_style_slot_width, parse_hex_rgb, preset_color_rgb, resolve_scheme_color_name, ClrMap,
    ColorScheme, FillColorRef, FillRef,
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
    /// `a:tcStyle/a:fillRef` — a style-matrix reference rather than a
    /// literal fill: `@idx` selects an entry of the theme's own
    /// `a:fmtScheme/a:fillStyleLst`, and the element's own color child is
    /// the value that substitutes for that entry's `phClr` placeholder.
    /// Exactly the `p:style/a:fillRef` mechanism shape fills already
    /// resolve through ([`crate::theme::resolve_shape_fill_full`]),
    /// appearing here because `a:tcStyle`'s content model is a *choice*
    /// of `a:fill` or `a:fillRef` — the built-in "Light Style 2 - Accent
    /// 1" table style states its own first-row fill this way, and reading
    /// only the `a:fill` branch left such a table with no fill at all.
    StyleMatrix {
        /// `a:fillRef@idx`, a 1-based `ST_StyleMatrixColumnIndex` (`0`
        /// is the matrix convention's own "no fill").
        idx: u32,
        /// The color the `a:fillRef`'s own child declares, substituting
        /// for the style-list entry's `phClr`.
        fill: FillRef,
    },
}

/// One table-style part's own **border** opinion, unresolved — the
/// `a:tcStyle/a:tcBdr` sibling of [`CellFillChoice`]. `None` (the
/// enclosing `Option`) again means "this part says nothing about
/// borders", distinct from [`Self::NoLine`]'s explicit "draw none".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellBorderChoice {
    /// `a:ln/a:noFill`, or `a:lnRef idx="0"` (the style matrix's own
    /// "no line" column) — an explicit "this cell has no border".
    NoLine,
    /// A literal `a:ln`: its own `@w` (EMU, `0` when absent — ECMA's own
    /// hairline default) and its `a:solidFill` color.
    Ln { width_emu: i64, color: FillRef },
    /// `a:lnRef@idx` into the theme's `a:fmtScheme/a:lnStyleLst`, with
    /// the color its own child declares substituting for that entry's
    /// `phClr` — the line-side twin of [`CellFillChoice::StyleMatrix`].
    LnRef { idx: u32, color: FillRef },
}

/// One cell's own fully resolved border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellBorder {
    /// Explicitly no border at all.
    None,
    /// A real line to stroke the cell's own box with.
    Line {
        /// Resolved stroke color.
        color: ResolvedColor,
        /// `a:ln@w` in EMU, or the style-matrix entry's own width. `0`
        /// means "unspecified" — the caller should fall back to its own
        /// default hairline rather than a zero-width stroke.
        width_emu: i64,
    },
}

/// One `a:tblStyle` child part (`a:wholeTbl`, `a:band1H`, …) — its
/// `a:tcStyle/a:fill` (or `a:fillRef`) choice, its `a:tcStyle/a:tcBdr`
/// border choice, and its `a:tcTxStyle` text choice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TableStylePart {
    fill: Option<CellFillChoice>,
    border: Option<CellBorderChoice>,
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
    /// already decoded) to its `a:tblStyle` entry.
    ///
    /// A `None` `style_id` — no `a:tableStyleId` element authored at all
    /// — resolves to `None`: **the table has no style**, and
    /// [`Self::def_style_id`] is deliberately not consulted. See the
    /// module doc comment for the PowerPoint render that pins this
    /// (`poi_table-with-no-theme.pptx` renders unstyled despite a `def`
    /// naming a blue banded style). An authored id the list does not
    /// contain still falls back to `def`, the one remaining case.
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
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    if let Some(direct) = direct {
        return resolve_cell_fill_choice(direct, theme_tree, clr_map, scheme);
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

    current.and_then(|choice| resolve_cell_fill_choice(choice, theme_tree, clr_map, scheme))
}

/// Resolve one layer's own fill choice to a color.
///
/// `theme_tree` is only consulted by the
/// [`CellFillChoice::StyleMatrix`] branch (which genuinely needs
/// `a:fmtScheme/a:fillStyleLst`); a deck whose theme is missing or
/// unresolvable still resolves every literal `a:solidFill` layer, the
/// same graceful-degrade posture
/// [`crate::theme::resolve_shape_fill_full`] documents for its own
/// `p:style/a:fillRef` tier.
fn resolve_cell_fill_choice(
    choice: &CellFillChoice,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let resolve_base = |fill_ref: &FillRef| -> Option<(u8, u8, u8)> {
        let rgb = match &fill_ref.base {
            FillColorRef::Srgb(rgb) => *rgb,
            FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
        };
        Some((rgb.r, rgb.g, rgb.b))
    };
    match choice {
        CellFillChoice::NoFill => None,
        CellFillChoice::Solid(fill_ref) => Some(apply_color_transforms(
            resolve_base(fill_ref)?,
            &fill_ref.transforms,
        )),
        CellFillChoice::StyleMatrix { idx, fill } => {
            // Same composition rule `resolve_shape_fill_full` applies for
            // `p:style/a:fillRef`: the reference's OWN ops run first
            // (they produce the value substituted for `phClr`), then the
            // style-list entry's own ops on that `phClr` placeholder run
            // on top -- one ordered chain, one `apply_color_transforms`.
            // A slot that is not a plain `phClr` solid fill (a gradient
            // or pattern entry) resolves nothing rather than guessing a
            // representative color, matching that function's own scope.
            let slot_ops = fill_style_slot_phclr_ops(theme_tree?, *idx)?;
            let mut ops = fill.transforms.clone();
            ops.extend(slot_ops);
            Some(apply_color_transforms(resolve_base(fill)?, &ops))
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
/// flags *any* part of this entry -- see that function's own doc comment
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
/// choice)? Both are legal alternatives of the same schema choice group --
/// this is not a malformed file, and this module does not treat it as one.
///
/// It is, however, the exact construct real Apache POI's own bug 68703
/// ("IllegalArgumentException: Unexpected color choice
/// CTFontCollectionImpl when reading font color for a table cell",
/// confirmed from the bug's own report text and its fix commits) is filed
/// against: POI's independent, from-scratch OOXML reader throws trying to
/// resolve a table cell's font color through it, on this exact file.
/// `Test_Examples/pptx/poi_bug68703.pptx`'s own `ppt/tableStyles.xml` --
/// the fixture that bug's own regression test (`bug68703.pptx`) is
/// bundled from -- is the only file in this engine's real-world corpus
/// that uses the `font` choice here at all. Real PowerPoint's own
/// rendering of that exact slide (confirmed independently twice now --
/// once via a real PowerPoint 16.0 slide-1 PNG export pixel-sampled at
/// the table's own device coordinates, once via live COM automation
/// comparing `Slide.Export`'s PNG against `Table.Cell(r,c).Shape.Fill`'s
/// own reported colors on the very same open document) shows **none** of
/// this table's cells painted with any of its style's colors -- not just
/// the malformed parts' own text color, but `wholeTbl`'s own perfectly
/// well-formed `a:tcStyle/a:fill` (`E8ECF4`) too, on cells the malformed
/// parts never touch -- while the COM object model's own `Fill` property
/// reports the fully, literally resolved style (`accent1` on the header/
/// first column, `E8ECF4`/`CFD7E7` banding elsewhere) for every cell, an
/// exact match to what this module's own cascade computes without this
/// exclusion. So the object model and a literal reading of the XML both
/// agree with each other and disagree with what PowerPoint's own renderer
/// actually paints -- whatever real PowerPoint's rendering pipeline does
/// with this construct discards the *whole* `a:tblStyle` entry, not just
/// the one malformed part, and does so independently of what its own
/// object-model layer reports. [`read_table_style_entry`] mirrors the
/// rendering behavior (not the object-model behavior) at the coarsest
/// grain that matches the evidence: an entry with this construct anywhere
/// in it is dropped entirely, never inserted into
/// [`TableStyleList::entries`] -- which lets the *existing*,
/// already-tested "absent/unknown id falls back to `def`" path in
/// [`TableStyleList::style_for`] handle the rest with no new
/// special-casing there at all. In this fixture `def` itself names the
/// same (now-excluded) entry, so the table resolves to no style at all,
/// matching what real PowerPoint actually renders.
fn tc_tx_style_uses_unsupported_font_choice(tree: &RawTree, part_node: usize) -> bool {
    let Some(tc_tx_style) = direct_child_by_local_name(tree, part_node, b"tcTxStyle") else {
        return false;
    };
    direct_child_by_local_name(tree, tc_tx_style, b"font").is_some()
}

/// One named part (`a:wholeTbl`, …) -> its own `a:tcStyle/a:fill`(`Ref`)
/// choice and its own `a:tcStyle/a:tcBdr` border choice, if any.
fn read_table_style_part(tree: &RawTree, part_node: usize) -> TableStylePart {
    let mut result = TableStylePart::default();
    let Some(tc_style) = direct_child_by_local_name(tree, part_node, b"tcStyle") else {
        return result;
    };
    result.fill = read_tc_style_fill(tree, tc_style);
    result.border = read_tc_bdr(tree, tc_style);
    result
}

/// `a:tcStyle`'s own fill half: a CHOICE of `a:fill` (a literal
/// EG_FillProperties) or `a:fillRef` (a style-matrix reference).
/// Checking the `a:fillRef` branch first costs nothing when it is absent,
/// which is the common case.
fn read_tc_style_fill(tree: &RawTree, tc_style: usize) -> Option<CellFillChoice> {
    if let Some(fill_ref_node) = direct_child_by_local_name(tree, tc_style, b"fillRef") {
        let RawKind::Element { attrs, .. } = &tree.node(fill_ref_node).kind else {
            return None;
        };
        // A `fillRef` with an unparseable/absent `@idx`, or no color
        // child of its own, is malformed: no fill opinion (falls through
        // to the lower layer), never a guess.
        let idx = attr_str(attrs, b"idx").and_then(|s| s.parse::<u32>().ok())?;
        let fill = fill_ref_from_solid_fill_node(tree, fill_ref_node)?;
        return Some(CellFillChoice::StyleMatrix { idx, fill });
    }
    let fill_node = direct_child_by_local_name(tree, tc_style, b"fill")?;
    let RawKind::Element { children, .. } = &tree.node(fill_node).kind else {
        return None;
    };
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        return match local_tag(name) {
            b"solidFill" => fill_ref_from_solid_fill_node(tree, child).map(CellFillChoice::Solid),
            b"noFill" => Some(CellFillChoice::NoFill),
            // gradFill/blipFill/pattFill/grpFill -- recognized EG_FillProperties
            // choice, not a solid color this module resolves (module doc
            // comment's own disclosed scope): no fill opinion, same as if
            // no fill child were authored at all.
            _ => None,
        }; // EG_FillProperties is a choice group -- exactly one child
    }
    None
}

/// `a:tcStyle/a:tcBdr`'s own **left** side, read as this part's whole
/// border opinion.
///
/// **Uniform-border v1, disclosed.** `a:tcBdr` has six side children
/// (`a:left`/`a:right`/`a:top`/`a:bottom`/`a:insideH`/`a:insideV`) and
/// this reads only `a:left`, applying it to all four sides of every cell
/// the part covers. That is exact for the `a:wholeTbl` part of every
/// built-in Office table style, which authors the same line on all four
/// outer sides (and, for the "Medium Style" family, on `insideH`/
/// `insideV` too). It is an approximation wherever a style varies its
/// sides — "Light Style 2 - Accent 1" authors `a:noFill` on
/// `insideH`/`insideV`, and several styles give `a:firstRow` a thicker
/// `a:bottom` rule only. Per-side and per-edge (shared-edge) borders
/// need a per-side paint path rather than one stroke per cell box, which
/// is a follow-up of its own; see [`resolve_cell_border`] for why only
/// `a:wholeTbl` is consulted at all.
fn read_tc_bdr(tree: &RawTree, tc_style: usize) -> Option<CellBorderChoice> {
    let tc_bdr = direct_child_by_local_name(tree, tc_style, b"tcBdr")?;
    let side = direct_child_by_local_name(tree, tc_bdr, b"left")?;
    // Each side is a CHOICE of `a:ln` (literal) or `a:lnRef` (style
    // matrix), the exact line-side twin of the fill half above.
    if let Some(ln_ref) = direct_child_by_local_name(tree, side, b"lnRef") {
        let RawKind::Element { attrs, .. } = &tree.node(ln_ref).kind else {
            return None;
        };
        let idx = attr_str(attrs, b"idx").and_then(|s| s.parse::<u32>().ok())?;
        if idx == 0 {
            return Some(CellBorderChoice::NoLine); // matrix column 0 == no line
        }
        let color = fill_ref_from_solid_fill_node(tree, ln_ref)?;
        return Some(CellBorderChoice::LnRef { idx, color });
    }
    let ln = direct_child_by_local_name(tree, side, b"ln")?;
    if direct_child_by_local_name(tree, ln, b"noFill").is_some() {
        return Some(CellBorderChoice::NoLine);
    }
    let solid = direct_child_by_local_name(tree, ln, b"solidFill")?;
    let color = fill_ref_from_solid_fill_node(tree, solid)?;
    let RawKind::Element { attrs, .. } = &tree.node(ln).kind else {
        return None;
    };
    let width_emu = attr_str(attrs, b"w")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|w| *w > 0)
        .unwrap_or(0); // absent/invalid `@w`: ECMA's own hairline default
    Some(CellBorderChoice::Ln { width_emu, color })
}

/// Resolve one directly-authored `a:rPr/a:solidFill` colour reference
/// (`crate::table::RawTableRun::color`) against the slide's own
/// `p:clrMap` and theme scheme. Exposed here rather than in
/// `crate::render` so the whole `FillRef` -> `ResolvedColor` two-step
/// (scheme-name mapping then LR-A2 transform chain) stays in the one
/// module that already owns it for table cells. `None` for an
/// unresolvable `schemeClr`, never a fabricated colour.
#[must_use]
pub fn resolve_run_color(
    fill_ref: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let rgb = match &fill_ref.base {
        FillColorRef::Srgb(rgb) => *rgb,
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
    };
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &fill_ref.transforms,
    ))
}

/// Resolve one cell's own effective border from its table style.
///
/// `None` means "this style says nothing about borders" (or there is no
/// style at all) — the caller keeps whatever default it already drew.
/// [`CellBorder::None`] is the different, explicit "draw no border".
///
/// **Only `a:wholeTbl` is consulted**, deliberately, unlike
/// [`resolve_cell_fill`]'s full thirteen-part layering. The more specific
/// parts state *partial* `a:tcBdr`s — `a:firstRow` in "Medium Style 2 -
/// Accent 1" authors only `<a:bottom>` (a 3pt rule under the header) —
/// and this v1 paints one uniform stroke around a cell's whole box, so
/// layering such a part in would wrap the entire header cell in a 3pt
/// border rather than underlining it: visibly worse than not layering it.
/// Honouring those needs per-side border painting, the same follow-up
/// [`read_tc_bdr`]'s own doc comment names.
#[must_use]
pub fn resolve_cell_border(
    style: Option<&TableStyleEntry>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<CellBorder> {
    let choice = style?.whole_tbl.border.as_ref()?;
    let resolve_base = |fill_ref: &FillRef| -> Option<(u8, u8, u8)> {
        let rgb = match &fill_ref.base {
            FillColorRef::Srgb(rgb) => *rgb,
            FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
        };
        Some((rgb.r, rgb.g, rgb.b))
    };
    match choice {
        CellBorderChoice::NoLine => Some(CellBorder::None),
        CellBorderChoice::Ln { width_emu, color } => Some(CellBorder::Line {
            color: apply_color_transforms(resolve_base(color)?, &color.transforms),
            width_emu: *width_emu,
        }),
        CellBorderChoice::LnRef { idx, color } => {
            // Same reference-ops-then-slot-ops composition the fill side
            // uses, against `a:lnStyleLst` instead of `a:fillStyleLst`.
            let theme_tree = theme_tree?;
            let slot_ops = line_style_slot_phclr_ops(theme_tree, *idx)?;
            let mut ops = color.transforms.clone();
            ops.extend(slot_ops);
            Some(CellBorder::Line {
                color: apply_color_transforms(resolve_base(color)?, &ops),
                width_emu: line_style_slot_width(theme_tree, *idx).unwrap_or(0),
            })
        }
    }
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

    /// An **absent** `a:tableStyleId` means no style, not `def`.
    ///
    /// `Test_Examples/pptx/poi_table-with-no-theme.pptx` is the file that
    /// settles this: `<a:tblPr firstRow="1" bandRow="1"/>` with no
    /// `a:tableStyleId`, over a `ppt/tableStyles.xml` whose `def` is
    /// `{5C22544A-…}` "Medium Style 2 - Accent 1". Real PowerPoint
    /// renders that table white with thin black grid lines; applying
    /// `def` painted it with a blue header and a blue banded second row
    /// (7.15% of the frame differing from PowerPoint's own render).
    /// An id that IS authored but unknown to the list still falls back to
    /// `def` — a malformed reference, deliberately left as it was.
    #[test]
    fn style_for_ignores_def_when_no_table_style_id_is_authored() {
        let tree = RawTree::parse(&real_fixture_table_styles_xml(), &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let def_entry = list
            .style_for(Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"))
            .unwrap();

        // No a:tableStyleId authored at all: no style, NOT `def`.
        assert_eq!(list.style_for(None), None);
        // An id that isn't in the list: still `def`.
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
    // 68703, and a real PowerPoint 16.0 render of the exact fixture below --
    // cross-checked independently via live COM automation against the same
    // fixture's own object model, docs/PROGRESS.md has the full transcript --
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
        // the exact position that used to resolve accent1, and the exact
        // position independently confirmed via live COM automation this
        // run to report accent1 from the object model while the real PNG
        // export shows plain white) must resolve to no fill at all,
        // matching the real render.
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
            resolve_cell_fill(style, None, header_pos, None, &clr_map, &scheme),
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
            None,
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
            None,
            &clr_map,
            &scheme,
        )
        .expect("band1H must resolve a fill");
        let expected =
            apply_color_transforms((0x4F, 0x81, 0xBD), &[ColorTransformOp::Tint(40_000)]);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
        // And it must genuinely differ from wholeTbl's own tint 20000 --
        // proving band1H really did override, not just "some accent1
        // shade happened to match."
        let whole_tbl_only =
            apply_color_transforms((0x4F, 0x81, 0xBD), &[ColorTransformOp::Tint(20_000)]);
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
            None,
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
                None,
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
                None,
                &clr_map,
                &scheme,
            ),
            None
        );
    }
    /// A theme whose `a:fmtScheme/a:fillStyleLst` slot 1 is the ordinary
    /// bare-`phClr` solid fill every built-in Office theme ships, so an
    /// `a:fillRef idx="1"` resolves to exactly the color the reference's
    /// own child names, with no extra slot ops composed on top.
    fn phclr_slot_theme() -> RawTree {
        let xml = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:solidFill></a:fillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        RawTree::parse(xml, &XmlLimits::default()).expect("theme parses")
    }

    /// `a:tcStyle` states its fill as a CHOICE of `a:fill` (literal) or
    /// `a:fillRef` (style-matrix reference). Reading only the `a:fill`
    /// branch left every `a:fillRef` part with no fill opinion at all.
    ///
    /// The real file: `Test_Examples/pptx/poi_table-with-theme.pptx`
    /// selects `{69012ECD-51FC-41F1-AA8D-1B2483CD663E}` ("Light Style 2 -
    /// Accent 1"), whose `a:firstRow` is
    /// `<a:tcStyle><a:tcBdr/><a:fillRef idx="1"><a:schemeClr
    /// val="accent1"/></a:fillRef></a:tcStyle>`. PowerPoint paints that
    /// header row solid accent1; Xenon painted it unfilled white (3.99% of
    /// the frame differing, dropping to 0.69% once this resolved).
    #[test]
    fn resolve_cell_fill_reads_a_style_matrix_fill_ref_not_just_a_literal_fill() {
        let styles_xml = br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="Light Style 2 - Accent 1"><a:wholeTbl><a:tcStyle><a:tcBdr/><a:fill><a:noFill/></a:fill></a:tcStyle></a:wholeTbl><a:firstRow><a:tcStyle><a:tcBdr/><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(styles_xml, &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let style = list.style_for(Some("{A}")).unwrap();
        let (clr_map, scheme) = accent1_scheme();
        let theme = phclr_slot_theme();

        let resolved = resolve_cell_fill(
            Some(style),
            None,
            pos(0, 0, 2, 1, true, false),
            Some(&theme),
            &clr_map,
            &scheme,
        )
        .expect("firstRow's a:fillRef must resolve a fill");
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (0x4F, 0x81, 0xBD),
            "slot 1 is a bare phClr solid, so the reference's own accent1 \
             comes through unmodified"
        );

        // The data row falls through to wholeTbl's own explicit a:noFill.
        assert_eq!(
            resolve_cell_fill(
                Some(style),
                None,
                pos(1, 0, 2, 1, true, false),
                Some(&theme),
                &clr_map,
                &scheme,
            ),
            None
        );
    }

    /// The style-matrix slot's own ops compose *after* the reference's
    /// own, exactly as `resolve_shape_fill_full` already documents for
    /// `p:style/a:fillRef`: slot 2 of [`phclr_slot_theme`] tints its
    /// `phClr` 50%, so an `a:fillRef idx="2"` naming accent1 must land on
    /// tinted accent1, not raw accent1.
    #[test]
    fn resolve_cell_fill_composes_the_style_matrix_slots_own_ops_after_the_refs() {
        let styles_xml = br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="x"><a:wholeTbl><a:tcStyle><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(styles_xml, &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let style = list.style_for(Some("{A}")).unwrap();
        let (clr_map, scheme) = accent1_scheme();
        let theme = phclr_slot_theme();

        let resolved = resolve_cell_fill(
            Some(style),
            None,
            pos(0, 0, 1, 1, false, false),
            Some(&theme),
            &clr_map,
            &scheme,
        )
        .expect("wholeTbl's a:fillRef must resolve");
        let expected =
            apply_color_transforms((0x4F, 0x81, 0xBD), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
    }

    /// Graceful degrade: no theme tree at all means the style-matrix tier
    /// simply resolves nothing (the literal-`a:solidFill` tiers still
    /// work), never a fabricated color.
    #[test]
    fn resolve_cell_fill_style_matrix_without_a_theme_resolves_nothing() {
        let styles_xml = br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="x"><a:wholeTbl><a:tcStyle><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(styles_xml, &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let style = list.style_for(Some("{A}")).unwrap();
        let (clr_map, scheme) = accent1_scheme();
        assert_eq!(
            resolve_cell_fill(
                Some(style),
                None,
                pos(0, 0, 1, 1, false, false),
                None,
                &clr_map,
                &scheme,
            ),
            None
        );
    }
    /// `a:tcStyle/a:tcBdr` is now read: "Medium Style 2 - Accent 1"'s own
    /// `a:wholeTbl` authors `<a:left><a:ln w="12700" cmpd="sng">
    /// <a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:left>`,
    /// i.e. a 1pt WHITE cell border.
    ///
    /// Before this resolved, `crate::render::table_cell_paint_additions`
    /// stroked every cell plain black unconditionally. On
    /// `Test_Examples/pptx/poi_present1.pptx` (a single-cell table on that
    /// style over a white slide) PowerPoint's border is invisible and only
    /// shaves half a pixel off the accent1 fill; Xenon drew a hard black
    /// rectangle around it.
    #[test]
    fn resolve_cell_border_reads_the_real_fixtures_white_1pt_whole_tbl_line() {
        let style = real_fixture_style();
        let (clr_map, scheme) = accent1_scheme();
        let border = resolve_cell_border(Some(&style), None, &clr_map, &scheme)
            .expect("wholeTbl authors an a:tcBdr");
        match border {
            CellBorder::Line { color, width_emu } => {
                assert_eq!((color.r, color.g, color.b), (0xFF, 0xFF, 0xFF));
                assert_eq!(width_emu, 12_700, "a:ln@w, 1pt in EMU");
            }
            CellBorder::None => panic!("expected a real line, got None"),
        }
    }

    /// `a:ln/a:noFill` and `a:lnRef idx="0"` are both the explicit
    /// "this cell has no border" statement, distinct from a style that
    /// simply says nothing (which keeps the caller's own default).
    #[test]
    fn resolve_cell_border_reads_an_explicit_no_line() {
        let (clr_map, scheme) = accent1_scheme();
        for xml in [
            &br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="x"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left><a:ln><a:noFill/></a:ln></a:left></a:tcBdr></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#[..],
            &br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="x"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left><a:lnRef idx="0"/></a:left></a:tcBdr></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#[..],
        ] {
            let tree = RawTree::parse(xml, &XmlLimits::default()).unwrap();
            let list = read_table_style_list(&tree).unwrap();
            let style = list.style_for(Some("{A}")).unwrap();
            assert_eq!(
                resolve_cell_border(Some(style), None, &clr_map, &scheme),
                Some(CellBorder::None)
            );
        }
    }

    /// A style with no `a:tcBdr` at all, and no style at all, both leave
    /// the caller's own default border in place (`None`, not
    /// `CellBorder::None`) — the distinction the unstyled-table case
    /// depends on.
    #[test]
    fn resolve_cell_border_none_when_the_style_says_nothing() {
        let (clr_map, scheme) = accent1_scheme();
        assert_eq!(resolve_cell_border(None, None, &clr_map, &scheme), None);
        let xml = br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="x"><a:wholeTbl><a:tcStyle><a:fill><a:noFill/></a:fill></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        assert_eq!(
            resolve_cell_border(list.style_for(Some("{A}")), None, &clr_map, &scheme),
            None
        );
    }

    /// A border stated as `a:lnRef` resolves through the theme's own
    /// `a:fmtScheme/a:lnStyleLst` — colour composed reference-ops-first,
    /// width taken from the slot's own `a:ln@w`. "Light Style 2 - Accent
    /// 1" (`poi_table-with-theme.pptx`) states its `a:wholeTbl` outer
    /// borders exactly this way.
    #[test]
    fn resolve_cell_border_reads_a_style_matrix_ln_ref() {
        let styles_xml = br#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{A}"><a:tblStyle styleId="{A}" styleName="Light Style 2 - Accent 1"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:left></a:tcBdr></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(styles_xml, &XmlLimits::default()).unwrap();
        let list = read_table_style_list(&tree).unwrap();
        let style = list.style_for(Some("{A}")).unwrap();
        let (clr_map, scheme) = accent1_scheme();
        let theme_xml = br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme name="Office"><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        let theme = RawTree::parse(theme_xml, &XmlLimits::default()).unwrap();

        match resolve_cell_border(Some(style), Some(&theme), &clr_map, &scheme)
            .expect("lnRef must resolve")
        {
            CellBorder::Line { color, width_emu } => {
                assert_eq!((color.r, color.g, color.b), (0x4F, 0x81, 0xBD));
                assert_eq!(width_emu, 6_350, "the lnStyleLst slot's own a:ln@w");
            }
            CellBorder::None => panic!("expected a real line"),
        }
    }
}
