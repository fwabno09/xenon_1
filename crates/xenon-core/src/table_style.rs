//! `a:tblStyleLst` — the DrawingML **table style** part
//! (`ppt/tableStyles.xml`), and the per-cell resolution of one table
//! style against a cell's own grid position.
//!
//! # The gap this closes
//!
//! [`crate::table`]'s first slice never dereferenced `a:tblPr@tableStyleId`
//! at all — its own doc comment named that as the largest disclosed gap —
//! because this engine had no reader for the part that id points into.
//! Every cell therefore fell back to the built-in **"No Style, Table
//! Grid"** look (a `tx1` hairline on all four sides, no fill), which is
//! exactly right for a table naming no style and visibly wrong for one
//! that does: "Medium Style 2 - Accent 1" (the single most common
//! PowerPoint table style, and the `@def` of every deck PowerPoint itself
//! authors) wants an `accent1` header band, tinted body banding and
//! **white** grid rules, and rendered as a black grid on white instead.
//!
//! # What this module reads
//!
//! The part is a flat list — `a:tblStyleLst@def` plus repeated
//! `a:tblStyle@styleId`, each holding up to thirteen optional
//! `CT_TablePartStyle` children. All thirteen are read:
//!
//! | part | region it styles |
//! |---|---|
//! | `a:wholeTbl` | every cell |
//! | `a:band1H`/`a:band2H` | alternating **body** rows (`a:tblPr@bandRow`) |
//! | `a:band1V`/`a:band2V` | alternating **body** columns (`@bandCol`) |
//! | `a:firstCol`/`a:lastCol` | column 0 / the last column (`@firstCol`/`@lastCol`) |
//! | `a:firstRow`/`a:lastRow` | row 0 / the last row (`@firstRow`/`@lastRow`) |
//! | `a:nwCell`/`a:neCell`/`a:swCell`/`a:seCell` | the four corners |
//!
//! and within each part, the three property groups a *paint* actually
//! needs:
//!
//! - `a:tcStyle/a:fill` — `a:solidFill` (with its full LR-A2 transform
//!   chain, so `a:tint`/`a:shade`/`a:lumMod` banding resolves properly,
//!   via the same [`xenon_layout::color::apply_color_transforms`] every
//!   other colour in this engine already goes through) and an explicit
//!   `a:noFill`, kept **distinct** from "this part says nothing about the
//!   fill" — see [`TablePartStyle::fill`]'s own nested-`Option` doc
//!   comment for why that distinction is load-bearing;
//! - `a:tcStyle/a:tcBdr` — all six sides (`a:left`/`a:right`/`a:top`/
//!   `a:bottom`/`a:insideH`/`a:insideV`), each an `a:ln` with its own
//!   `@w` and `a:solidFill`/`a:noFill`;
//! - `a:tcTxStyle` — `@b`/`@i` (`ST_OnOffStyleType`, so `"def"` really
//!   means "inherit", not `false`) and the run colour.
//!
//! # Region-aware border resolution
//!
//! The one genuinely subtle rule, and the reason [`TableStyle::cell_style`]
//! is more than a thirteen-way merge: **`a:left`/`a:right`/`a:top`/
//! `a:bottom` mean "the boundary of *this part's own region*", not "the
//! boundary of the table".** "Medium Style 2 - Accent 1"'s `a:firstRow`
//! authors a 3pt `a:bottom` rule; the first row's bottom edge is an
//! *interior* table edge, so a naive "outer sides only at the table
//! border, `insideH` everywhere else" reading would drop the header
//! underline entirely. Each part is therefore applied against its own
//! region rectangle ([`Region`]), and a cell edge picks the outer side
//! when it lies on that region's boundary and the inside side otherwise.
//!
//! # Scope — what this module does NOT read
//!
//! - `a:tblBg` (a whole-table background fill/effect behind the cells) —
//!   absent from all three built-in styles this project has measured, and
//!   it would need a fourteenth synthetic shape under the table rather
//!   than a per-cell property.
//! - `a:effectRef` inside a part, and the full `a:fmtScheme` indirection
//!   behind `a:fillRef`/`a:lnRef`. Those two *do* now contribute their own
//!   reference colour (and, for a line, [`HAIRLINE_EMU`]) via
//!   [`style_matrix_ref_color`] — which is what `idx="1"`, the value every
//!   built-in table style uses, actually resolves to — but the
//!   `a:fillStyleLst`/`a:lnStyleLst` slot itself is not read, so a slot
//!   holding a gradient or a patterned line degrades to that flat colour.
//!   Resolving only *half* of a part was measurably worse than resolving
//!   none of it: see [`style_matrix_ref_color`]'s own note.
//! - `a:tcTxStyle/a:font`/`a:fontRef` — the style's typeface. Cell text
//!   still resolves this engine's bundled family
//!   ([`crate::fonts::FontFamily::Carlito`]), the same terminal fallback
//!   [`crate::table`]'s own first slice documents.
//! - `a:cell3D`, `a:tcStyle/a:fill`'s gradient/pattern/picture choices,
//!   and the `a:scrgbClr`/`a:hslClr` colour spellings (`a:srgbClr`/
//!   `a:schemeClr`/`a:sysClr`/`a:prstClr` all resolve).
//! - `a:tblStyleLst@def` is read and kept ([`TableStyleList::def_style_id`])
//!   but deliberately **not** applied to a table that names no
//!   `a:tableStyleId` of its own: `@def` is PowerPoint's *authoring* default
//!   for newly inserted tables, not an implicit style for existing ones,
//!   and applying it would change the (measured-correct) render of every
//!   style-less table in this repo's own fixture corpus.

use xenon_layout::color::{apply_color_transforms, ResolvedColor};
use xenon_model::package::Package;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};
use xenon_xml::text::attr_value;

use crate::theme::{
    color_transform_ops_from_children, parse_hex_rgb, preset_color_rgb, resolve_scheme_color_name,
    ClrMap, ColorScheme,
};

/// The relationship-type suffix of the officeDocument -> table-style part
/// edge, matched the same "ends_with the role name" way
/// `crate::render`'s own `SLIDE_LAYOUT_REL_SUFFIX` family is (ISO/IEC-29500
/// Strict changes the host+path prefix of every relationship type URI, not
/// its role suffix).
const TABLE_STYLES_REL_SUFFIX: &str = "/tableStyles";

/// One `a:ln`-derived cell rule: a colour and a width, both already
/// resolved. Deliberately *not* an `Option<ResolvedColor>` — "this side
/// paints nothing" is expressed one level up, as the `None` of an
/// `Option<CellBorder>`, so the two absences (`a:noFill` on an authored
/// side vs. no authored side at all) stay separable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellBorder {
    /// The resolved line colour.
    pub color: ResolvedColor,
    /// `a:ln@w` in EMU; [`HAIRLINE_EMU`] when absent or non-positive
    /// (ECMA's own `@w` default is `0`, which *is* a hairline).
    pub width_emu: i64,
}

/// ECMA's own hairline rule width — an `a:ln` with no `@w` at all. Equal
/// to one device pixel at scale 1 (`xenon_layout::math::
/// EMU_PER_PX_AT_SCALE_1`), which is what a hairline means; kept as its
/// own named constant here rather than aliased so a future change to
/// either meaning cannot silently move the other. `crate::table`'s own
/// `TABLE_GRID_HAIRLINE_EMU` is the same value for the same reason and is
/// documented against a measured PowerPoint export.
pub const HAIRLINE_EMU: i64 = 9_525;

/// One `CT_TablePartStyle` — everything one of a table style's thirteen
/// parts declares, with every field a *tri-state*: `None` means "this part
/// says nothing about this property, inherit whatever a lower-priority
/// part set".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TablePartStyle {
    /// `a:tcStyle/a:fill`. The nesting is load-bearing: `None` = this part
    /// declares no fill at all (inherit); `Some(None)` = an explicit
    /// `a:noFill` (paint nothing, *overriding* any inherited fill — this
    /// is exactly how "No Style, No Grid" cancels a lower-priority solid);
    /// `Some(Some(c))` = paint `c`.
    pub fill: Option<Option<ResolvedColor>>,
    /// `a:tcTxStyle`'s own colour child.
    pub text_color: Option<ResolvedColor>,
    /// `a:tcTxStyle@b`, read as `ST_OnOffStyleType` — `"def"` (and
    /// absence) resolve `None`, not `Some(false)`.
    pub bold: Option<bool>,
    /// `a:tcTxStyle@i`, same reading as [`Self::bold`].
    pub italic: Option<bool>,
    /// `a:tcStyle/a:tcBdr/a:left`. Same tri-state nesting as
    /// [`Self::fill`]: `Some(None)` is an authored `a:noFill` line.
    pub left: Option<Option<CellBorder>>,
    /// `a:tcBdr/a:right`; see [`Self::left`].
    pub right: Option<Option<CellBorder>>,
    /// `a:tcBdr/a:top`; see [`Self::left`].
    pub top: Option<Option<CellBorder>>,
    /// `a:tcBdr/a:bottom`; see [`Self::left`].
    pub bottom: Option<Option<CellBorder>>,
    /// `a:tcBdr/a:insideH` — the rule between two vertically adjacent
    /// cells *inside this part's own region*; see [`Region`].
    pub inside_h: Option<Option<CellBorder>>,
    /// `a:tcBdr/a:insideV`; see [`Self::inside_h`].
    pub inside_v: Option<Option<CellBorder>>,
}

/// One cell's fully-resolved style: the same property set as
/// [`TablePartStyle`] with the six border slots already collapsed to the
/// four this cell actually paints ([`TableStyle::cell_style`] does the
/// region-boundary pick).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableCellStyle {
    /// See [`TablePartStyle::fill`].
    pub fill: Option<Option<ResolvedColor>>,
    /// See [`TablePartStyle::text_color`].
    pub text_color: Option<ResolvedColor>,
    /// See [`TablePartStyle::bold`].
    pub bold: Option<bool>,
    /// See [`TablePartStyle::italic`].
    pub italic: Option<bool>,
    /// This cell's own left rule (already the region-correct pick between
    /// `a:left` and `a:insideV`).
    pub left: Option<Option<CellBorder>>,
    /// See [`Self::left`].
    pub right: Option<Option<CellBorder>>,
    /// See [`Self::left`].
    pub top: Option<Option<CellBorder>>,
    /// See [`Self::left`].
    pub bottom: Option<Option<CellBorder>>,
}

/// The half-open grid rectangle one table-style part governs — see the
/// module doc comment's "Region-aware border resolution" section for why
/// a part's `a:top`/`a:bottom`/`a:left`/`a:right` are boundaries of *this*
/// rectangle rather than of the whole table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Region {
    row_start: usize,
    row_end: usize,
    col_start: usize,
    col_end: usize,
}

/// Where one cell sits in its table, plus the table's own
/// `a:tblPr@firstRow`/`@lastRow`/`@firstCol`/`@lastCol`/`@bandRow`/
/// `@bandCol` switches — everything [`TableStyle::cell_style`] needs to
/// pick which of the thirteen parts apply and in what order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableCellPos {
    /// 0-based grid row of this cell's own top-left corner.
    pub row: usize,
    /// 0-based grid column of this cell's own top-left corner.
    pub col: usize,
    /// Exclusive end row (`row + rowSpan`, already clamped to the grid).
    pub row_end: usize,
    /// Exclusive end column (`col + gridSpan`, already clamped).
    pub col_end: usize,
    /// Total rows in the table.
    pub rows: usize,
    /// Total columns in the table.
    pub cols: usize,
    /// `a:tblPr@firstRow`.
    pub first_row: bool,
    /// `a:tblPr@lastRow`.
    pub last_row: bool,
    /// `a:tblPr@firstCol`.
    pub first_col: bool,
    /// `a:tblPr@lastCol`.
    pub last_col: bool,
    /// `a:tblPr@bandRow`.
    pub band_row: bool,
    /// `a:tblPr@bandCol`.
    pub band_col: bool,
}

/// One `a:tblStyle` — its id plus the thirteen parts, each defaulting to
/// "declares nothing" when absent from the XML.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStyle {
    /// `a:tblStyle@styleId`, verbatim (braced GUID form, as authored).
    pub style_id: String,
    whole_tbl: TablePartStyle,
    band1_h: TablePartStyle,
    band2_h: TablePartStyle,
    band1_v: TablePartStyle,
    band2_v: TablePartStyle,
    first_col: TablePartStyle,
    last_col: TablePartStyle,
    first_row: TablePartStyle,
    last_row: TablePartStyle,
    nw_cell: TablePartStyle,
    ne_cell: TablePartStyle,
    sw_cell: TablePartStyle,
    se_cell: TablePartStyle,
}

/// The whole `a:tblStyleLst` part, already colour-resolved against the
/// deck's own clrMap/theme.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStyleList {
    /// `a:tblStyleLst@def` — read and kept for completeness, deliberately
    /// not applied (module doc comment's scope note).
    pub def_style_id: Option<String>,
    styles: Vec<TableStyle>,
}

impl TableStyleList {
    /// The style whose `@styleId` equals `id` exactly (braces and case as
    /// authored — PowerPoint always round-trips the same braced-uppercase
    /// GUID spelling in both places), or `None`.
    #[must_use]
    pub fn style(&self, id: &str) -> Option<&TableStyle> {
        self.styles.iter().find(|s| s.style_id == id)
    }

    /// How many styles this part declares — the one thing a caller can
    /// ask without naming an id (used by this module's own tests and by
    /// `crate::inspect`-shaped diagnostics).
    #[must_use]
    pub fn len(&self) -> usize {
        self.styles.len()
    }

    /// Whether this part declares no styles at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }
}

impl TablePartStyle {
    /// Overlay `over`'s own declared (`Some`) properties onto `self`,
    /// leaving everything `over` says nothing about untouched. The whole
    /// priority mechanism, in one place.
    fn layer(&mut self, over: &TablePartStyle) {
        if over.fill.is_some() {
            self.fill = over.fill;
        }
        if over.text_color.is_some() {
            self.text_color = over.text_color;
        }
        if over.bold.is_some() {
            self.bold = over.bold;
        }
        if over.italic.is_some() {
            self.italic = over.italic;
        }
        for (dst, src) in [
            (&mut self.left, over.left),
            (&mut self.right, over.right),
            (&mut self.top, over.top),
            (&mut self.bottom, over.bottom),
            (&mut self.inside_h, over.inside_h),
            (&mut self.inside_v, over.inside_v),
        ] {
            if src.is_some() {
                *dst = src;
            }
        }
    }

    /// Whether this part declares nothing at all — an `a:band2H` whose
    /// only content is an empty `<a:tcBdr/>`, say. Layering an empty part
    /// is already a no-op, so this is only a readability aid for callers
    /// and tests.
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl TableStyle {
    /// Resolve this style for one cell: layer every applicable part in
    /// ECMA/PowerPoint priority order (lowest first) and collapse the six
    /// border slots to the four this cell paints.
    ///
    /// The order — `wholeTbl`, column bands, row bands, `lastCol`,
    /// `firstCol`, `lastRow`, `firstRow`, then the two bottom corners and
    /// the two top corners — is PowerPoint's own: a first-row cell that is
    /// also a first-column cell reads as *header* (`firstRow` beats
    /// `firstCol`), and the corner parts, being the most specific of all,
    /// beat both. Verified against a real PowerPoint export of this
    /// project's own styled-table fixture, whose "Medium Style 2 - Accent
    /// 1" header row renders `accent1`-solid rather than banded.
    ///
    /// Each part is applied against its own [`Region`], so an interior
    /// edge that happens to be a *region* boundary (the header row's own
    /// bottom, most visibly) takes the part's `a:bottom` rule rather than
    /// its `a:insideH` one.
    #[must_use]
    pub fn cell_style(&self, pos: &TableCellPos) -> TableCellStyle {
        let whole = Region {
            row_start: 0,
            row_end: pos.rows,
            col_start: 0,
            col_end: pos.cols,
        };
        let mut merged = TablePartStyle::default();
        let mut sides = SideAccumulator::default();
        let mut apply = |part: &TablePartStyle, region: Region| {
            sides.layer(part, region, pos);
            merged.layer(part);
        };

        apply(&self.whole_tbl, whole);
        if let Some(part) = self.column_band(pos) {
            apply(
                part,
                Region {
                    col_start: pos.col,
                    col_end: pos.col_end,
                    ..whole
                },
            );
        }
        if let Some(part) = self.row_band(pos) {
            apply(
                part,
                Region {
                    row_start: pos.row,
                    row_end: pos.row_end,
                    ..whole
                },
            );
        }
        if pos.last_col && pos.col_end == pos.cols && pos.cols > 0 {
            apply(
                &self.last_col,
                Region {
                    col_start: pos.cols - 1,
                    ..whole
                },
            );
        }
        if pos.first_col && pos.col == 0 {
            apply(&self.first_col, Region { col_end: 1, ..whole });
        }
        if pos.last_row && pos.row_end == pos.rows && pos.rows > 0 {
            apply(
                &self.last_row,
                Region {
                    row_start: pos.rows - 1,
                    ..whole
                },
            );
        }
        if pos.first_row && pos.row == 0 {
            apply(&self.first_row, Region { row_end: 1, ..whole });
        }
        let cell_region = Region {
            row_start: pos.row,
            row_end: pos.row_end,
            col_start: pos.col,
            col_end: pos.col_end,
        };
        for (active, part) in [
            (
                pos.last_row && pos.first_col && pos.row_end == pos.rows && pos.col == 0,
                &self.sw_cell,
            ),
            (
                pos.last_row && pos.last_col && pos.row_end == pos.rows && pos.col_end == pos.cols,
                &self.se_cell,
            ),
            (
                pos.first_row && pos.first_col && pos.row == 0 && pos.col == 0,
                &self.nw_cell,
            ),
            (
                pos.first_row && pos.last_col && pos.row == 0 && pos.col_end == pos.cols,
                &self.ne_cell,
            ),
        ] {
            if active {
                apply(part, cell_region);
            }
        }

        TableCellStyle {
            fill: merged.fill,
            text_color: merged.text_color,
            bold: merged.bold,
            italic: merged.italic,
            left: sides.left,
            right: sides.right,
            top: sides.top,
            bottom: sides.bottom,
        }
    }

    /// Which of `a:band1H`/`a:band2H` (if either) this cell's own row
    /// falls in. Banding covers the **body** rows only: an enabled
    /// `@firstRow`/`@lastRow` removes its own row from the banded range
    /// *and* from the alternation count, so the first body row is always
    /// `band1H`. Confirmed against a real PowerPoint export ("Medium Style
    /// 2 - Accent 1", `firstRow` + `bandRow`, four rows: header, band1,
    /// unbanded, band1).
    fn row_band(&self, pos: &TableCellPos) -> Option<&TablePartStyle> {
        if !pos.band_row {
            return None;
        }
        let start = usize::from(pos.first_row);
        let end = pos.rows.saturating_sub(usize::from(pos.last_row));
        if pos.row < start || pos.row >= end {
            return None;
        }
        let part = if (pos.row - start).is_multiple_of(2) {
            &self.band1_h
        } else {
            &self.band2_h
        };
        (!part.is_empty()).then_some(part)
    }

    /// [`Self::row_band`]'s column twin (`a:band1V`/`a:band2V`, gated on
    /// `@bandCol`, body columns only).
    fn column_band(&self, pos: &TableCellPos) -> Option<&TablePartStyle> {
        if !pos.band_col {
            return None;
        }
        let start = usize::from(pos.first_col);
        let end = pos.cols.saturating_sub(usize::from(pos.last_col));
        if pos.col < start || pos.col >= end {
            return None;
        }
        let part = if (pos.col - start).is_multiple_of(2) {
            &self.band1_v
        } else {
            &self.band2_v
        };
        (!part.is_empty()).then_some(part)
    }
}

/// The four per-cell border slots, accumulated across parts. Kept apart
/// from [`TablePartStyle::layer`]'s plain overlay because each side's
/// *source* slot depends on the part's own region ([`Region`]), which the
/// plain overlay has no way to know.
#[derive(Debug, Clone, Copy, Default)]
struct SideAccumulator {
    left: Option<Option<CellBorder>>,
    right: Option<Option<CellBorder>>,
    top: Option<Option<CellBorder>>,
    bottom: Option<Option<CellBorder>>,
}

impl SideAccumulator {
    /// Fold one part's own six border slots into the four cell sides: a
    /// cell edge on this part's region boundary takes the outer slot
    /// (`a:left`/`a:right`/`a:top`/`a:bottom`), an edge interior to the
    /// region takes the matching inside slot (`a:insideV`/`a:insideH`).
    fn layer(&mut self, part: &TablePartStyle, region: Region, pos: &TableCellPos) {
        let pick = |on_boundary: bool, outer, inner| if on_boundary { outer } else { inner };
        for (dst, src) in [
            (
                &mut self.left,
                pick(pos.col == region.col_start, part.left, part.inside_v),
            ),
            (
                &mut self.right,
                pick(pos.col_end == region.col_end, part.right, part.inside_v),
            ),
            (
                &mut self.top,
                pick(pos.row == region.row_start, part.top, part.inside_h),
            ),
            (
                &mut self.bottom,
                pick(pos.row_end == region.row_end, part.bottom, part.inside_h),
            ),
        ] {
            if src.is_some() {
                *dst = src;
            }
        }
    }
}

/// Locate, parse and colour-resolve this package's own table-style part.
///
/// Navigated the same best-effort IO-A1 way every other part lookup in
/// `crate::render` is — officeDocument rel, then its `/tableStyles` edge —
/// never a hardcoded `ppt/tableStyles.xml` path. `None` (never an error)
/// when the package has no such part, it fails to parse, or its root is
/// not an `a:tblStyleLst`: a deck without one is the *normal* case for
/// tool-generated decks (this repo's own `gslides_004_table_heavy_3sl.pptx`
/// has no such part at all), and every caller degrades to the built-in
/// table-grid default exactly as before this module existed.
#[must_use]
pub fn resolve_table_styles(
    package: &Package,
    limits: &XmlLimits,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<TableStyleList> {
    let office_doc = package.rel_graph().office_document()?;
    let office_name = office_doc.navigable_target()?.to_string();
    let target = package
        .rel_graph()
        .edges_from(&office_name)
        .into_iter()
        .find(|e| e.type_uri.ends_with(TABLE_STYLES_REL_SUFFIX))
        .and_then(|e| e.navigable_target().map(String::from))?;
    let tree = package.part(&target)?.xml(limits).ok()?;
    read_table_style_list(tree, clr_map, scheme)
}

/// [`resolve_table_styles`]' package-free half: parse an
/// already-loaded table-style part. Split out so this module's own tests
/// (and any future caller holding the tree by other means) never need to
/// build a whole OPC package to exercise the reader.
#[must_use]
pub fn read_table_style_list(
    tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<TableStyleList> {
    let root = tree.root_index();
    let lst = if local_name(tree, root) == Some(b"tblStyleLst") {
        root
    } else {
        children_named(tree, root, b"tblStyleLst").next()?
    };
    let styles = children_named(tree, lst, b"tblStyle")
        .filter_map(|n| read_table_style(tree, n, clr_map, scheme))
        .collect();
    Some(TableStyleList {
        def_style_id: attr_str(tree, lst, b"def"),
        styles,
    })
}

/// One `a:tblStyle`. A style with no readable `@styleId` is dropped
/// outright rather than kept under a fabricated id — nothing could ever
/// reference it, and an empty id would collide with every other such
/// style.
fn read_table_style(
    tree: &RawTree,
    node: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<TableStyle> {
    let style_id = attr_str(tree, node, b"styleId").filter(|s| !s.is_empty())?;
    let part = |local: &[u8]| -> TablePartStyle {
        first_child_named(tree, node, local)
            .map(|n| read_part_style(tree, n, clr_map, scheme))
            .unwrap_or_default()
    };
    Some(TableStyle {
        style_id,
        whole_tbl: part(b"wholeTbl"),
        band1_h: part(b"band1H"),
        band2_h: part(b"band2H"),
        band1_v: part(b"band1V"),
        band2_v: part(b"band2V"),
        first_col: part(b"firstCol"),
        last_col: part(b"lastCol"),
        first_row: part(b"firstRow"),
        last_row: part(b"lastRow"),
        nw_cell: part(b"nwCell"),
        ne_cell: part(b"neCell"),
        sw_cell: part(b"swCell"),
        se_cell: part(b"seCell"),
    })
}

/// One `CT_TablePartStyle` (`a:tcTxStyle` + `a:tcStyle`).
fn read_part_style(
    tree: &RawTree,
    node: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> TablePartStyle {
    let mut out = TablePartStyle::default();
    if let Some(tx) = first_child_named(tree, node, b"tcTxStyle") {
        out.bold = on_off_style(tree, tx, b"b");
        out.italic = on_off_style(tree, tx, b"i");
        // The colour is `a:tcTxStyle`'s own *direct* colour child, which
        // sits AFTER an `a:font`/`a:fontRef` sibling that itself contains
        // a colour (`<a:fontRef idx="minor"><a:prstClr val="black"/>
        // </a:fontRef>` in every built-in style). Scanning direct children
        // only -- never a recursive search -- is what keeps the font ref's
        // own inner colour from being mistaken for the text colour.
        out.text_color = direct_color_child(tree, tx, clr_map, scheme);
    }
    let Some(tc) = first_child_named(tree, node, b"tcStyle") else {
        return out;
    };
    if let Some(fill) = first_child_named(tree, tc, b"fill") {
        out.fill = read_fill_choice(tree, fill, clr_map, scheme);
    } else if let Some(fill_ref) = first_child_named(tree, tc, b"fillRef") {
        out.fill = style_matrix_ref_color(tree, fill_ref, clr_map, scheme).map(Some);
    }
    if let Some(bdr) = first_child_named(tree, tc, b"tcBdr") {
        let side = |local: &[u8]| -> Option<Option<CellBorder>> {
            let slot = first_child_named(tree, bdr, local)?;
            if let Some(ln) = first_child_named(tree, slot, b"ln") {
                return Some(read_line(tree, ln, clr_map, scheme));
            }
            let ln_ref = first_child_named(tree, slot, b"lnRef")?;
            Some(
                style_matrix_ref_color(tree, ln_ref, clr_map, scheme)
                    .map(|color| CellBorder { color, width_emu: HAIRLINE_EMU }),
            )
        };
        out.left = side(b"left");
        out.right = side(b"right");
        out.top = side(b"top");
        out.bottom = side(b"bottom");
        out.inside_h = side(b"insideH");
        out.inside_v = side(b"insideV");
    }
    out
}

/// The colour an `a:fillRef`/`a:lnRef` *style-matrix reference* contributes.
///
/// Round-3 holdout finding: leaving these unresolved is not a neutral gap.
/// `Light Style 2 - Accent 1` (and every other built-in style in the
/// `lnRef`/`fillRef` family) authors its `firstRow` as a matched **pair** —
/// `a:tcTxStyle` = `schemeClr bg1` (white) *and* `a:fillRef idx="1"` =
/// `schemeClr accent1` (the blue behind it). Resolving only the first half
/// renders the header's text white on white, i.e. invisible: measured on
/// `Test_Examples/pptx/poi_table-with-theme.pptx` slide 1, the table's ink
/// collapsed from 4,208 px to 1,098 px when the style subsystem landed —
/// every border gone and the `Abc` run gone, with only an explicitly
/// `srgbClr`-coloured `def` run surviving. Contributing nothing is only the
/// honest degrade when it is applied to the *whole* part.
///
/// **Scope, honestly.** This resolves the reference's own colour child and
/// the `@idx` *slot-zero* rule, not the full `a:fmtScheme` indirection
/// (`a:fillStyleLst`/`a:lnStyleLst`) that [`crate::theme`] already
/// implements for a shape's `p:style`. For `idx="1"` — the value every
/// built-in table style uses — the matrix slot is a plain `a:solidFill` of
/// exactly this colour, so the two agree; for a slot holding a gradient or
/// a patterned line they would not, and this returns the flat colour.
/// Wiring [`crate::theme`]'s own resolver in is the complete fix and is
/// deliberately left to a change that can be validated against a
/// gradient-slot fixture.
///
/// `@idx="0"` is the style matrix's own "no fill / no line" slot (the same
/// reading [`crate::theme::shape_style_fill_ref`] already commits to for
/// shapes), so it resolves `None` rather than a fabricated colour.
fn style_matrix_ref_color(
    tree: &RawTree,
    node: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let idx = attr_str(tree, node, b"idx")
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    if idx == 0 {
        return None;
    }
    direct_color_child(tree, node, clr_map, scheme)
}

/// One `a:ln` inside an `a:tcBdr` slot: `None` for an explicit `a:noFill`
/// (or any fill choice this module does not resolve — a gradient/pattern
/// line contributes no colour, so painting nothing is the honest degrade,
/// never a fabricated black).
pub(crate) fn read_line(
    tree: &RawTree,
    ln: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<CellBorder> {
    let solid = first_child_named(tree, ln, b"solidFill")?;
    let color = direct_color_child(tree, solid, clr_map, scheme)?;
    let width_emu = attr_str(tree, ln, b"w")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|&w| w > 0)
        .unwrap_or(HAIRLINE_EMU);
    Some(CellBorder { color, width_emu })
}

/// An `EG_FillProperties` wrapper (`a:tcStyle/a:fill`, and — reused by
/// [`crate::table`] — a cell's own `a:tcPr`): `Some(Some(c))` for a
/// resolvable `a:solidFill`, `Some(None)` for an explicit `a:noFill`,
/// `None` for "no fill choice present" and for the choices this slice does
/// not resolve (`a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`).
pub(crate) fn read_fill_choice(
    tree: &RawTree,
    parent: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Option<ResolvedColor>> {
    if first_child_named(tree, parent, b"noFill").is_some() {
        return Some(None);
    }
    let solid = first_child_named(tree, parent, b"solidFill")?;
    Some(direct_color_child(tree, solid, clr_map, scheme))
}

/// The first **direct** child of `parent` that is a recognized
/// `EG_ColorChoice` element, resolved through the deck's clrMap/theme and
/// through its own LR-A2 transform chain
/// ([`crate::theme::color_transform_ops_from_children`] +
/// [`xenon_layout::color::apply_color_transforms`] — the identical
/// machinery a shape's own `a:solidFill` already goes through, so a
/// `<a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr>` band
/// resolves to the exact same bytes PowerPoint's own export shows).
///
/// `a:scrgbClr`/`a:hslClr` are not recognized (module scope note) —
/// `None`, never a guessed colour.
pub(crate) fn direct_color_child(
    tree: &RawTree,
    parent: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let RawKind::Element { children, .. } = &tree.node(parent).kind else {
        return None;
    };
    for &child in children {
        let Some(name) = local_name(tree, child) else {
            continue;
        };
        let base = match name {
            b"srgbClr" => attr_str(tree, child, b"val").and_then(|v| parse_hex_rgb(&v)),
            b"sysClr" => attr_str(tree, child, b"lastClr").and_then(|v| parse_hex_rgb(&v)),
            b"prstClr" => attr_str(tree, child, b"val").and_then(|v| preset_color_rgb(&v)),
            b"schemeClr" => attr_str(tree, child, b"val")
                .and_then(|v| resolve_scheme_color_name(&v, clr_map, scheme)),
            _ => continue,
        };
        let Some(base) = base else {
            // A recognized colour element with an unresolvable value:
            // stop rather than fall through to a later sibling, which per
            // ECMA's own choice group cannot exist anyway.
            return None;
        };
        let ops = color_transform_ops_from_children(tree, child);
        return Some(apply_color_transforms((base.r, base.g, base.b), &ops));
    }
    None
}

/// `ST_OnOffStyleType` (`"on"`/`"off"`/`"def"`), the attribute type
/// `a:tcTxStyle@b`/`@i` actually use — deliberately **not**
/// `xsd:boolean`: `"def"` means "inherit", which must resolve `None` so a
/// lower-priority part's own `on` survives. `"1"`/`"true"`/`"0"`/`"false"`
/// are accepted too, since real-world writers emit them.
fn on_off_style(tree: &RawTree, node: usize, local: &[u8]) -> Option<bool> {
    match attr_str(tree, node, local).as_deref().map(str::trim) {
        Some("on" | "1" | "true") => Some(true),
        Some("off" | "0" | "false") => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------------
// RawTree navigation helpers — deliberate local copies of
// `crate::table`'s own set, for the reason that module's own comment
// gives: local-name matching everywhere, and a future typed
// `xenon-model` lift retires every raw-XML half of this crate together.
// ---------------------------------------------------------------------

/// The local (prefix-stripped) element name of `node`.
fn local_name(tree: &RawTree, node: usize) -> Option<&[u8]> {
    let RawKind::Element { name, .. } = &tree.node(node).kind else {
        return None;
    };
    Some(match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name.as_slice(),
    })
}

/// Every direct element child of `parent` whose local name is `local`.
fn children_named<'a>(
    tree: &'a RawTree,
    parent: usize,
    local: &'a [u8],
) -> impl Iterator<Item = usize> + 'a {
    let children: &'a [usize] = match &tree.node(parent).kind {
        RawKind::Element { children, .. } => children,
        _ => &[],
    };
    children
        .iter()
        .copied()
        .filter(move |&c| local_name(tree, c) == Some(local))
}

/// The first direct element child of `parent` whose local name is `local`.
fn first_child_named(tree: &RawTree, parent: usize, local: &[u8]) -> Option<usize> {
    children_named(tree, parent, local).next()
}

/// One attribute's decoded value, matched by local (prefix-stripped) name.
fn attr_str(tree: &RawTree, node: usize, local: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A byte-for-byte excerpt of a **real** `ppt/tableStyles.xml`, as
    /// written by PowerPoint itself when a table is given the built-in
    /// "Medium Style 2 - Accent 1" (this project's own styled-table
    /// fixture, `scratchpad/tblfix/styled_tables.pptx`): the exact
    /// `a:tcTxStyle`-after-`a:fontRef` colour placement, the exact
    /// `a:tint`-on-`a:schemeClr` banding, and the exact 3pt `a:firstRow/
    /// a:bottom` header underline this module has to get right.
    const MEDIUM_2_ACCENT_1: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"><a:tblStyle styleId="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" styleName="Medium Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:left><a:right><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:right><a:top><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:top><a:bottom><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom><a:insideH><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:insideH><a:insideV><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:insideV></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="20000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1H><a:band2H><a:tcStyle><a:tcBdr/></a:tcStyle></a:band2H><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle><a:tblStyle styleId="{2D5ABB26-0587-4C30-8999-92F81FD0307C}" styleName="No Style, No Grid"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:scrgbClr r="0" g="0" b="0"/></a:fontRef><a:schemeClr val="tx1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln><a:noFill/></a:ln></a:left><a:right><a:ln><a:noFill/></a:ln></a:right><a:top><a:ln><a:noFill/></a:ln></a:top><a:bottom><a:ln><a:noFill/></a:ln></a:bottom><a:insideH><a:ln><a:noFill/></a:ln></a:insideH><a:insideV><a:ln><a:noFill/></a:ln></a:insideV></a:tcBdr><a:fill><a:noFill/></a:fill></a:tcStyle></a:wholeTbl></a:tblStyle></a:tblStyleLst>"#;

    const MEDIUM_2_ID: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

    /// The Office theme's own `a:clrScheme`, with the four slots this
    /// fixture's style actually reaches (`dk1`/`lt1`/`accent1`).
    fn office_scheme() -> ColorScheme {
        let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="0E2841"/></a:dk2><a:lt2><a:srgbClr val="E8E8E8"/></a:lt2><a:accent1><a:srgbClr val="156082"/></a:accent1><a:accent2><a:srgbClr val="E97132"/></a:accent2><a:accent3><a:srgbClr val="196B24"/></a:accent3><a:accent4><a:srgbClr val="0F9ED5"/></a:accent4><a:accent5><a:srgbClr val="A02B93"/></a:accent5><a:accent6><a:srgbClr val="4EA72E"/></a:accent6><a:hlink><a:srgbClr val="467886"/></a:hlink><a:folHlink><a:srgbClr val="96607D"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>"#;
        let tree = RawTree::parse(theme.as_bytes(), &XmlLimits::default()).expect("theme parses");
        crate::theme::read_color_scheme(&tree).expect("scheme reads")
    }

    /// PowerPoint's own identity `p:clrMap` — needed, not cosmetic:
    /// `accent1` is a clrMap *position* as well as a scheme slot
    /// ([`crate::theme::resolve_scheme_color_name`] routes it through the
    /// map first), so `ClrMap::default()` resolves every `accent*`
    /// reference in a real table style to `None`.
    fn office_clr_map() -> ClrMap {
        let master = r#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#;
        let tree = RawTree::parse(master.as_bytes(), &XmlLimits::default()).expect("master parses");
        crate::theme::read_clr_map(&tree).expect("clrMap reads")
    }

    fn medium_2() -> (TableStyleList, ColorScheme) {
        let scheme = office_scheme();
        let tree =
            RawTree::parse(MEDIUM_2_ACCENT_1.as_bytes(), &XmlLimits::default()).expect("parses");
        let list = read_table_style_list(&tree, &office_clr_map(), &scheme).expect("reads");
        (list, scheme)
    }

    fn pos_4x3(row: usize, col: usize) -> TableCellPos {
        TableCellPos {
            row,
            col,
            row_end: row + 1,
            col_end: col + 1,
            rows: 4,
            cols: 3,
            first_row: true,
            last_row: false,
            first_col: false,
            last_col: false,
            band_row: true,
            band_col: false,
        }
    }

    fn rgb(r: u8, g: u8, b: u8) -> ResolvedColor {
        ResolvedColor { r, g, b, a: 255 }
    }

    /// A byte-for-byte excerpt of `Test_Examples/pptx/
    /// poi_table-with-theme.pptx`'s own `ppt/tableStyles.xml` — the
    /// built-in "Light Style 2 - Accent 1", whose every border and whose
    /// header fill are `a:lnRef`/`a:fillRef` *style-matrix references*
    /// rather than direct `a:ln`/`a:fill` children. Trimmed to the two
    /// parts the regression below actually asserts on.
    const LIGHT_2_ACCENT_1: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{69012ECD-51FC-41F1-AA8D-1B2483CD663E}"><a:tblStyle styleId="{69012ECD-51FC-41F1-AA8D-1B2483CD663E}" styleName="Light Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:scrgbClr r="0" g="0" b="0"/></a:fontRef><a:schemeClr val="tx1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:left><a:right><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:right><a:top><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:top><a:bottom><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></a:bottom><a:insideH><a:ln><a:noFill/></a:ln></a:insideH><a:insideV><a:ln><a:noFill/></a:ln></a:insideV></a:tcBdr><a:fill><a:noFill/></a:fill></a:tcStyle></a:wholeTbl><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:scrgbClr r="0" g="0" b="0"/></a:fontRef><a:schemeClr val="bg1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#;

    /// Round-3 holdout regression, and the reason
    /// [`style_matrix_ref_color`] exists: this style authors its header as
    /// a **pair** — white `a:tcTxStyle` text over an `a:fillRef` accent
    /// fill. Resolving the text colour while dropping the ref-form fill
    /// painted white on white (the header's `Abc` run vanished, and with
    /// every `a:lnRef` border dropped the whole grid went with it):
    /// measured on `poi_table-with-theme.pptx` slide 1 as 36,528 differing
    /// px vs real PowerPoint, against 3,414 once both halves resolve.
    ///
    /// Asserting the *fill and the text colour together* is the point — a
    /// future change that satisfies one by dropping the other is exactly
    /// the defect this pins.
    #[test]
    fn a_parts_ref_form_fill_and_border_resolve_alongside_its_text_color() {
        let scheme = office_scheme();
        let tree =
            RawTree::parse(LIGHT_2_ACCENT_1.as_bytes(), &XmlLimits::default()).expect("parses");
        let list = read_table_style_list(&tree, &office_clr_map(), &scheme).expect("reads");
        let style = list
            .style("{69012ECD-51FC-41F1-AA8D-1B2483CD663E}")
            .expect("the fixture's own style id");
        let cell = style.cell_style(&pos_4x3(0, 1));

        // accent1 in this scheme is 156082.
        assert_eq!(
            cell.fill,
            Some(Some(rgb(0x15, 0x60, 0x82))),
            "a:fillRef idx=1 must contribute the header's accent fill"
        );
        assert_eq!(
            cell.text_color,
            Some(rgb(0xFF, 0xFF, 0xFF)),
            "…and the white a:tcTxStyle colour it was authored against"
        );
        // Row 0 of 4: the cell's top edge is the table's own top boundary
        // (`a:top`, a ref-form line), its bottom edge an inside rule
        // (`a:insideH`, an explicit `a:noFill`).
        let top = cell
            .top
            .expect("a:top is authored")
            .expect("a:lnRef idx=1 must contribute a border");
        assert_eq!(top.color, rgb(0x15, 0x60, 0x82));
        assert_eq!(
            top.width_emu, HAIRLINE_EMU,
            "a ref-form line carries no @w of its own"
        );
        assert_eq!(
            cell.bottom,
            Some(None),
            "an explicit a:noFill inside rule must still resolve to no border"
        );
    }

    #[test]
    fn the_real_parts_style_list_reads_both_styles_and_its_own_def() {
        let (list, _) = medium_2();
        assert_eq!(list.len(), 2);
        assert_eq!(list.def_style_id.as_deref(), Some(MEDIUM_2_ID));
        assert!(list.style(MEDIUM_2_ID).is_some());
        assert!(
            list.style("{NOT-A-REAL-ID}").is_none(),
            "an unknown id must resolve None, never the first style"
        );
    }

    /// The measurable claim, pinned against a **real PowerPoint PNG
    /// export** of this project's own styled fixture (sampled at the
    /// centre of each row): `accent1` = `156082` solid in the header,
    /// `a:tint val="40000"` = `(204,210,216)` in a band-1 row, and
    /// `a:tint val="20000"` = `(231,234,237)` in an unbanded body row.
    /// A tint applied in gamma space rather than linear sRGB, or dropped
    /// entirely, misses every one of these.
    #[test]
    fn banded_body_rows_resolve_the_exact_tints_powerpoint_exports() {
        let (list, _) = medium_2();
        let style = list.style(MEDIUM_2_ID).unwrap();
        let fill_at = |r: usize| style.cell_style(&pos_4x3(r, 0)).fill.flatten();
        assert_eq!(fill_at(0), Some(rgb(0x15, 0x60, 0x82)), "header: accent1");
        assert_eq!(fill_at(1), Some(rgb(204, 210, 216)), "band1H: tint 40%");
        assert_eq!(fill_at(2), Some(rgb(231, 234, 237)), "wholeTbl: tint 20%");
        assert_eq!(fill_at(3), Some(rgb(204, 210, 216)), "band1H again");
    }

    /// `@firstRow` removes the header from the banding alternation
    /// entirely — the first *body* row is `band1H`, not `band2H`. With
    /// `@firstRow` off, row 0 itself becomes the first banded row.
    #[test]
    fn first_row_shifts_the_band_alternation_off_the_header() {
        let (list, _) = medium_2();
        let style = list.style(MEDIUM_2_ID).unwrap();
        let mut p = pos_4x3(1, 0);
        assert_eq!(
            style.cell_style(&p).fill.flatten(),
            Some(rgb(204, 210, 216)),
            "with firstRow on, row 1 is the first *body* row -> band1H"
        );
        p.first_row = false;
        assert_eq!(
            style.cell_style(&p).fill.flatten(),
            Some(rgb(231, 234, 237)),
            "with firstRow off, row 1 is the second banded row -> band2H \
             (which declares no fill, so wholeTbl's own tint survives)"
        );
    }

    /// STRUCTURE, not presence: the header row's own **bottom** rule is
    /// the style's 3pt `a:firstRow/a:tcBdr/a:bottom`, even though that
    /// edge is interior to the table — the region-boundary rule this
    /// module's own doc comment describes. Its other three sides stay
    /// `a:wholeTbl`'s 1pt. A naive "outer sides only at the table border"
    /// reading silently swaps that 3pt underline for a 1pt one.
    #[test]
    fn the_header_rows_own_bottom_rule_is_the_styles_3pt_rule_not_its_1pt_inside_rule() {
        let (list, _) = medium_2();
        let style = list.style(MEDIUM_2_ID).unwrap();
        let white = rgb(0xFF, 0xFF, 0xFF);
        let header = style.cell_style(&pos_4x3(0, 0));
        assert_eq!(
            header.bottom,
            Some(Some(CellBorder {
                color: white,
                width_emu: 38_100
            }))
        );
        for (side, label) in [
            (header.top, "top"),
            (header.left, "left"),
            (header.right, "right"),
        ] {
            assert_eq!(
                side,
                Some(Some(CellBorder {
                    color: white,
                    width_emu: 12_700
                })),
                "{label} must stay wholeTbl's own 1pt rule"
            );
        }
        // A body cell's top edge is interior -> `a:insideH`, 1pt.
        assert_eq!(
            style.cell_style(&pos_4x3(2, 1)).top,
            Some(Some(CellBorder {
                color: white,
                width_emu: 12_700
            }))
        );
    }

    /// `a:tcTxStyle`'s colour is its own direct colour child, **not** the
    /// one nested inside the `a:fontRef` sibling that precedes it —
    /// `<a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef>` would
    /// turn every header run black under a recursive search. Bold comes
    /// from `@b="on"`, and a part without `@b` inherits rather than
    /// resolving `false`.
    #[test]
    fn header_text_resolves_the_styles_own_white_bold_not_the_font_refs_black() {
        let (list, _) = medium_2();
        let style = list.style(MEDIUM_2_ID).unwrap();
        let header = style.cell_style(&pos_4x3(0, 0));
        assert_eq!(header.text_color, Some(rgb(0xFF, 0xFF, 0xFF)));
        assert_eq!(header.bold, Some(true));
        let body = style.cell_style(&pos_4x3(2, 0));
        assert_eq!(
            body.text_color,
            Some(rgb(0, 0, 0)),
            "wholeTbl's own dk1 -> the clrMap-mapped black"
        );
        assert_eq!(
            body.bold, None,
            "wholeTbl authors no @b at all -- inherit, never a fabricated false"
        );
    }

    /// "No Style, No Grid" is the whole reason [`TablePartStyle::fill`] and
    /// the border slots are nested `Option`s: every one of its six sides
    /// is an explicit `a:noFill`, which must resolve to "paint nothing"
    /// (`Some(None)`) and be distinguishable from "said nothing" (`None`).
    #[test]
    fn no_style_no_grid_resolves_every_side_and_the_fill_to_an_explicit_nothing() {
        let (list, _) = medium_2();
        let style = list.style("{2D5ABB26-0587-4C30-8999-92F81FD0307C}").unwrap();
        let cell = style.cell_style(&pos_4x3(1, 1));
        assert_eq!(cell.fill, Some(None), "an authored a:noFill, not absence");
        for side in [cell.left, cell.right, cell.top, cell.bottom] {
            assert_eq!(side, Some(None));
        }
    }

    /// Priority, proven by construction rather than asserted in prose: a
    /// hand-built style whose every part declares a *different* fill must
    /// resolve, for one corner cell, the most specific part of all.
    #[test]
    fn part_priority_runs_whole_table_last_and_the_corner_cell_first() {
        let xml = r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="S">
            <a:wholeTbl><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="010101"/></a:solidFill></a:fill></a:tcStyle></a:wholeTbl>
            <a:band1H><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="020202"/></a:solidFill></a:fill></a:tcStyle></a:band1H>
            <a:firstCol><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="030303"/></a:solidFill></a:fill></a:tcStyle></a:firstCol>
            <a:firstRow><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="040404"/></a:solidFill></a:fill></a:tcStyle></a:firstRow>
            <a:nwCell><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="050505"/></a:solidFill></a:fill></a:tcStyle></a:nwCell>
        </a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).unwrap();
        let list =
            read_table_style_list(&tree, &ClrMap::default(), &ColorScheme::default()).unwrap();
        let style = list.style("S").unwrap();
        let mut p = pos_4x3(0, 0);
        p.first_col = true;
        assert_eq!(
            style.cell_style(&p).fill.flatten(),
            Some(rgb(5, 5, 5)),
            "nwCell beats firstRow beats firstCol beats band beats wholeTbl"
        );
        let mut q = pos_4x3(0, 1);
        q.first_col = true;
        assert_eq!(
            style.cell_style(&q).fill.flatten(),
            Some(rgb(4, 4, 4)),
            "not a corner, still the first row"
        );
        let mut r = pos_4x3(2, 0);
        r.first_col = true;
        assert_eq!(
            style.cell_style(&r).fill.flatten(),
            Some(rgb(3, 3, 3)),
            "a first-column body cell"
        );
    }

    /// Column banding is the row-banding logic transposed, and it is gated
    /// on `@bandCol` independently — a table with `@bandRow` only must not
    /// pick up `a:band1V`.
    #[test]
    fn column_banding_is_gated_on_its_own_flag() {
        let xml = r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="S">
            <a:band1V><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="0A0A0A"/></a:solidFill></a:fill></a:tcStyle></a:band1V>
        </a:tblStyle></a:tblStyleLst>"#;
        let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).unwrap();
        let list =
            read_table_style_list(&tree, &ClrMap::default(), &ColorScheme::default()).unwrap();
        let style = list.style("S").unwrap();
        let mut p = pos_4x3(1, 0);
        p.band_row = false;
        assert_eq!(style.cell_style(&p).fill, None, "@bandCol is off");
        p.band_col = true;
        assert_eq!(style.cell_style(&p).fill.flatten(), Some(rgb(10, 10, 10)));
        let mut q = pos_4x3(1, 1);
        q.band_row = false;
        q.band_col = true;
        assert_eq!(
            style.cell_style(&q).fill,
            None,
            "column 1 is band2V, which this style does not declare"
        );
    }

    /// REL-REQ-5: adversarial and malformed parts degrade, never panic.
    #[test]
    fn malformed_table_style_parts_degrade_without_panicking() {
        let limits = XmlLimits::default();
        let cases = [
            // Not a tblStyleLst at all.
            r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
            // A style with no id -- dropped, never kept under "".
            r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleName="x"><a:wholeTbl/></a:tblStyle></a:tblStyleLst>"#,
            // An empty list.
            r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
            // A border slot with no a:ln, a fill with an unresolvable
            // scheme name, a colour element with a junk value.
            r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblStyle styleId="S"><a:wholeTbl><a:tcStyle><a:tcBdr><a:left/></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="notASlot"/></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:fill><a:solidFill><a:srgbClr val="ZZZZZZ"/></a:solidFill></a:fill></a:tcStyle></a:band1H></a:tblStyle></a:tblStyleLst>"#,
        ];
        for xml in cases {
            let tree = RawTree::parse(xml.as_bytes(), &limits).expect("parses");
            let list = read_table_style_list(&tree, &ClrMap::default(), &ColorScheme::default());
            // Every case must resolve *something* (possibly empty) and
            // every style in it must resolve a cell style without
            // panicking, for a degenerate 0x0 table as well as a real one.
            if let Some(list) = list {
                for id in ["S", "", "{X}"] {
                    if let Some(style) = list.style(id) {
                        let _ = style.cell_style(&pos_4x3(0, 0));
                        let _ = style.cell_style(&TableCellPos {
                            row: 0,
                            col: 0,
                            row_end: 0,
                            col_end: 0,
                            rows: 0,
                            cols: 0,
                            first_row: true,
                            last_row: true,
                            first_col: true,
                            last_col: true,
                            band_row: true,
                            band_col: true,
                        });
                    }
                }
            }
        }
    }
}
