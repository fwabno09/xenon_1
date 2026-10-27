//! `a:tbl` (DrawingML table) raw-XML extraction — the same posture as
//! [`crate::theme`]'s `a:blipFill`/`a:solidFill` scanners and
//! [`crate::shape_kind`]'s `a:prstGeom` scanner: `p:graphicFrame`'s own
//! `a:graphic` subtree is not in `xenon-model`'s P0 typed subset at all
//! (`xenon_model::tree::GraphicFrame`'s own doc comment: "Internals stay
//! entirely bag-preserved... no content survives worse than before this
//! type existed"), so this module scans the already-captured
//! [`UnknownBag`] entry's raw bytes directly rather than re-parsing the
//! part's XML or waiting on a real typed `xenon-model` lift of `a:tbl`
//! (explicitly out of scope for this slice — too large a change, see
//! [`crate::shape_kind::slide_tables`]'s own doc comment for where this
//! feeds into rendering).
//!
//! **Scope, stated plainly (mirrors every other narrow-first-slice module
//! in this crate)**: this reads only what a *first*, visibly-correct
//! render needs —
//!
//! 1. the grid: column widths (`a:tblGrid/a:gridCol@w`) and row heights
//!    (`a:tr@h`), both EMU, authored values used verbatim (never
//!    reconciled against the graphic frame's own `ext`, never recomputed
//!    from content — real PowerPoint sometimes grows a row taller than its
//!    authored `@h` to fit content; this module never does);
//! 2. each cell's own plain text, grouped by paragraph and run
//!    (`a:tc/a:txBody/a:p/a:r` — `a:t`'s text content, decoded, plus a
//!    directly-authored `a:rPr@sz` when present).
//!
//! 3. `a:tblPr@firstRow`/`@lastRow`/`@firstCol`/`@lastCol`/`@bandRow`/
//!    `@bandCol` and `a:tableStyleId` ([`RawTblPr`]) — the banding/first/
//!    last flags and the style reference [`crate::table_style`]'s own
//!    part-layering resolution needs to pick a cell's effective fill;
//!    resolving the *color* those flags select is that module's job, not
//!    this one (this module stays "raw, narrowly-scoped extraction," the
//!    same split every other typed-but-unresolved field on [`RawTable`]
//!    already has).
//! 4. a cell's own direct `a:tc/a:tcPr/a:fill` override ([`DirectFill`],
//!    on [`RawTableCell::direct_fill`]) — the one `a:tcPr` sub-part this
//!    slice reads; see [`tc_pr_direct_fill`]'s own doc comment for why it
//!    needs a real direct-children walk rather than this module's usual
//!    "search anywhere in the span" idiom.
//!
//! **Still explicitly not read here** (all deliberate, all documented at
//! their own would-be call site rather than silently absent):
//! - `a:tcPr@vert`'s two rotated cases aside, nothing of `a:tcPr` beyond
//!   the four margins ([`tc_pr_margins`]), the four edge lines
//!   ([`tc_pr_direct_borders`]) and the direct fill ([`tc_pr_direct_fill`]) —
//!   and the vertical anchor ([`RawTableCell::anchor`]).
//! - `gridSpan`/`rowSpan`/`hMerge`/`vMerge` — merged cells are read as
//!   however many plain `a:tc` elements are actually present; no cell
//!   spans multiple grid positions.
//! - `a:br`/`a:fld` inside a paragraph — only `a:r` runs contribute text;
//!   a line break or a field code contributes nothing (neither appears in
//!   this project's own real fixture's table).
//!
//! Every scan here shares one real limitation of the raw-byte-span
//! technique itself (already true of every sibling scanner in this
//! crate): it assumes none of `a:tbl`/`a:tblGrid`/`a:tr`/`a:tc`/`a:p`/
//! `a:r` ever nests inside another instance of itself — true for all six
//! per ECMA-376's own table/paragraph content models — and it assumes
//! `a:t`'s own text content contains no literal, unescaped `</` byte
//! sequence, true for every entity-escaped run PowerPoint itself ever
//! authors (a CDATA-wrapped `a:t` containing a literal `</` would defeat
//! [`element_text_in`]'s own naive inner-text search; PowerPoint never
//! authors `a:t` as CDATA in practice).

use xenon_model::tree::{AlignKind, AnchorKind, PctOrPts};
use xenon_xml::emit::UnknownBag;

use crate::table_style::CellFillChoice;
use crate::theme::{color_ref_in, shape_ln_dash_in, FillColorRef, FillRef, Rgb};
use xenon_raster::backend::DashPattern;

/// A cell's own directly-authored `a:tc/a:tcPr/a:fill` override — an
/// alias for [`crate::table_style::CellFillChoice`] (the exact same
/// "solid color, or an explicit clear" choice a table-style part's own
/// `a:tcStyle/a:fill` resolves to), reused rather than duplicated since a
/// direct cell fill and a table-style part's fill are the identical
/// `EG_FillProperties`-choice shape, just authored at a different level.
pub type DirectFill = CellFillChoice;

/// `a:tbl/a:tblPr`'s own banding/first/last flags plus its style
/// reference — ECMA-376's `CT_TableProperties` attribute set,
/// [`crate::table_style::resolve_cell_fill`]'s own per-table switches for
/// which of a `a:tblStyle`'s named parts apply to a given cell. Every
/// flag defaults `false` (ECMA's own default for each of these
/// `xsd:boolean` attributes) when `a:tblPr` itself is absent, or the
/// attribute itself is absent/unparseable — REL-REQ-5, never a fabricated
/// `true`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawTblPr {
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
    /// `a:tableStyleId`'s own decoded text content (a `{GUID}` in every
    /// real file this project has seen), or `None` when the element is
    /// absent or empty — [`crate::table_style::TableStyleList::
    /// style_for`]'s own `def`-fallback edge case.
    pub table_style_id: Option<String>,
    /// `a:tblPr/a:effectLst`'s own verbatim span, element included, or
    /// `None` when `a:tblPr` authors no effect list.
    ///
    /// **A span rather than a parsed effect**, for the same reason
    /// `crate::diagram`'s own `RawDspShape::effect_lst` is one: the
    /// shadow's colour is an `EG_ColorChoice` with its own transform
    /// chain, and only `crate::theme` can turn that into RGB. This
    /// module lifts; it does not resolve.
    ///
    /// `Test_Examples/pptx/lo_oox_table-shadow.pptx` is the fixture --
    /// its `a:tblPr` authors `<a:outerShdw dist="127000" dir="2700000"
    /// algn="tl" rotWithShape="0"><a:srgbClr val="FF0000"/>`, and
    /// PowerPoint's own export paints the table's grid again 9.4px down
    /// and right in red, behind the table.
    pub effect_lst: Option<String>,
}

/// One `a:tbl`, narrowly lifted (see the module's own doc comment for the
/// exact scope). Column count is `col_widths_emu.len()`; a row's own cell
/// count may legitimately differ (a malformed/unusual deck) — callers
/// index defensively (`min(columns, row.cells.len())`), never assume the
/// two agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTable {
    /// `a:tblGrid/a:gridCol@w`, in document order, EMU, verbatim.
    pub col_widths_emu: Vec<i64>,
    /// `a:tr` elements, in document order.
    pub rows: Vec<RawTableRow>,
    /// `a:tblPr`'s own banding/first/last flags and style reference —
    /// [`RawTblPr::default`] (every flag `false`, no style id) when
    /// `a:tblPr` itself is absent.
    pub tbl_pr: RawTblPr,
}

/// One `a:tr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableRow {
    /// `a:tr@h`, EMU, verbatim; `0` if absent/unparseable (defensive
    /// degrade, never a fabricated non-zero default — REL-REQ-5 posture).
    pub height_emu: i64,
    /// `a:tc` elements, in document order.
    pub cells: Vec<RawTableCell>,
}

/// One `a:tc`. Absent `a:txBody` (legal, if unusual) lifts as zero
/// paragraphs, never an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableCell {
    /// `a:txBody/a:p` elements, each holding its own `a:r` runs, both in
    /// document order.
    pub paragraphs: Vec<RawTableParagraph>,
    /// `a:tcPr@marL/@marR/@marT/@marB` — the gap between this cell's own
    /// box and the box its text lays out in, and therefore part of the
    /// height the row must grow to. ECMA's own defaults when absent.
    pub margins: RawTableCellMargins,
    /// `a:tc@gridSpan` — how many grid columns this cell covers,
    /// including its own. `1` when absent (every ordinary cell).
    pub grid_span: usize,
    /// `a:tc@rowSpan` — how many rows this cell covers, including its
    /// own. `1` when absent.
    pub row_span: usize,
    /// `a:tc@hMerge` — this cell is a *continuation* of the cell to its
    /// left, not a cell of its own: it holds no content and is not drawn.
    pub h_merge: bool,
    /// `a:tc@vMerge` — the same, vertically: a continuation of the cell
    /// above.
    pub v_merge: bool,
    /// `a:tcPr@vert` — which way this cell's own text runs.
    pub vert: CellTextDirection,
    /// `a:tcPr@anchor` (ECMA `ST_TextAnchoringType`) — where this cell's
    /// own text block sits in the vertical space its row leaves it.
    /// [`AnchorKind::Top`] when `a:tcPr` is absent or authors no
    /// `@anchor`, which is ECMA's own default and is byte-identical to
    /// how every cell painted before this was read.
    ///
    /// `just`/`dist` are recognized and mapped to themselves; the paint
    /// site treats them as top, the same narrowing
    /// [`crate::text::TextInsets::anchor`]'s own shape-text consumer
    /// takes for them.
    pub anchor: AnchorKind,
    /// This cell's own directly-authored `a:tcPr/a:fill`, if any —
    /// outranks every table-style-derived fill
    /// ([`crate::table_style::resolve_cell_fill`]'s own doc comment has
    /// the full precedence account). `None` when `a:tcPr` is absent, has
    /// no `EG_FillProperties` child at all, or that child is a fill kind
    /// [`tc_pr_direct_fill`] doesn't resolve.
    pub direct_fill: Option<DirectFill>,
    /// This cell's own directly-authored edge lines (`a:tcPr/a:lnL`,
    /// `a:lnR`, `a:lnT`, `a:lnB`), indexed [`CellEdge`]-wise: left,
    /// right, top, bottom.
    ///
    /// A cell's own line outranks every table-style `a:tcBdr` layer
    /// (ECMA's ordinary "explicit beats inherited"), which is why
    /// modelling these is what lets the style layer apply at all: while
    /// they were unmodelled, `crate::render` had to skip the style
    /// entirely for any table that authored one, rather than paint from
    /// a layer that had already lost.
    pub direct_borders: [Option<RawCellBorder>; 4],
    /// Whether this cell authors any of `a:tcPr`'s own four edge lines
    /// (`a:lnL`/`a:lnR`/`a:lnT`/`a:lnB`).
    ///
    /// Only the *presence* is modeled, not the line itself: a directly
    /// authored cell border outranks every table-style `a:tcBdr` layer,
    /// so a consumer that resolves borders from the style alone must
    /// know when it is about to apply a layer that has already lost.
    /// `crate::render`'s grid-line resolution uses exactly that.
    pub has_direct_border: bool,
}

/// One `a:p` inside a table cell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawTableParagraph {
    /// `a:r` elements, in document order.
    pub runs: Vec<RawTableRun>,
    /// `a:pPr/a:lnSpc/a:spcPct@val`, in 1000ths of a percent
    /// (`100_000` = 100%), or `None` when the paragraph authors no
    /// `a:lnSpc` at all — or authors the `a:spcPts` (absolute-points)
    /// alternative, which this reader recognizes as present but does not
    /// model, so it degrades to "no opinion" rather than to a wrong
    /// percentage.
    pub line_spacing_pct1000: Option<i32>,
    /// `a:endParaRPr@sz` (hundredths of a point), the size an **empty**
    /// paragraph still occupies a line at.
    ///
    /// Not cosmetic: a table row grows to fit its tallest cell, and an
    /// empty paragraph is a real line of real height. Defaulting it to
    /// [`crate::text::DEFAULT_SZ_CENTIPT`] instead over-measured every
    /// empty cell in `lo_sd_tablescale.pptx` by 58280 EMU (18pt assumed
    /// against the 11pt its `a:endParaRPr` actually authors), which grew
    /// five rows past the heights PowerPoint kept.
    pub end_para_sz_centipt: Option<i32>,
    /// `a:pPr@marL` in EMU (`0` when absent) — the left indent **every**
    /// line of this paragraph starts at, measured from the cell's own
    /// text box (i.e. inside `a:tcPr@marL`, not instead of it).
    pub mar_l_emu: i64,
    /// `a:p/a:pPr/a:spcBef`'s own `a:spcPct`/`a:spcPts` value — the gap
    /// PowerPoint opens **above** this paragraph, as a percentage of the
    /// line height or an absolute point size, resolved to EMU at layout
    /// time by [`crate::text::spacing_to_emu`] against the paragraph's
    /// own size.
    ///
    /// **It changes the row's height, not just where the text sits.** A
    /// cell is as tall as its content, so a gap this reader dropped made
    /// the whole row short and every row below it slide up. On
    /// `Test_Examples/pptx/poi_aptia.pptx` slide5 the first body cell's
    /// text paragraph authors `<a:spcBef><a:spcPts val="600"/>` — 6pt,
    /// 8px at 96 DPI — and PowerPoint's own export makes that row 104px
    /// tall against the 96px of the three below it. This engine made all
    /// four 96 and placed the three lower rules 8px high.
    ///
    /// `None` for a paragraph that authors no `a:spcBef`, or whose
    /// `a:spcBef` carries neither alternative — never a fabricated gap.
    pub space_before: Option<PctOrPts>,
    /// `a:pPr@indent` in EMU (`0` when absent) — ECMA-376 §21.1.2.2.7's
    /// first-line offset. It moves the **bullet mark**, to
    /// `mar_l_emu + indent_emu`, and never the text: the hanging-indent
    /// idiom authors it negative so the mark sits back in the gutter the
    /// `marL` opened up.
    pub indent_emu: i64,
    /// This paragraph authors `a:pPr/a:buAutoNum` — a numbered list.
    ///
    /// **Authored, not painted.** [`Self::bullet`] stays `a:buChar`-only
    /// and this engine draws no number, but whether a mark was *authored*
    /// is a different question from whether one is *drawn*, and the two
    /// have different consumers. PowerPoint tabs a numbered paragraph's
    /// text across to `marL` exactly as it does a bulleted one's, so its
    /// first line has the same width as its continuation lines — widening
    /// that line by `-indent` because this engine happens not to paint
    /// the number wraps real text later than PowerPoint does. Measured on
    /// `Test_Examples/pptx/poi_customGeo.pptx` slide28, whose table cells
    /// carry `a:buAutoNum` paragraphs with `marL="342900"
    /// indent="-342900"`: treating them as unbulleted cost +1.204 blur.
    ///
    /// `crate::render`'s own shape path draws the identical distinction
    /// between `paragraph_paints_a_bullet` and
    /// `paragraph_has_a_bullet_mark`; see those for the shape-side
    /// fixtures.
    pub has_auto_num_bullet: bool,
    /// `a:pPr/a:buChar` — the literal mark this paragraph is bulleted
    /// with, or [`None`] for `a:buNone` and for a paragraph that authors
    /// no bullet at all.
    ///
    /// **`a:buChar` only.** `a:buAutoNum` (numbered lists) is recognized
    /// as present and left unmodelled rather than rendered as some
    /// stand-in character — the numbering state it needs is per-list, not
    /// per-paragraph, and this reader sees one paragraph at a time.
    pub bullet: Option<TableBullet>,
    /// `a:pPr@algn` (ECMA `ST_TextAlignType`), or [`None`] when the
    /// paragraph authors no `a:pPr` at all, authors one without `@algn`,
    /// or authors a value outside the type's own lexical space.
    ///
    /// **Direct attribute only, no chain.** A table cell's text has no
    /// placeholder/master/`p:txStyles` tier to inherit from the way shape
    /// text does ([`crate::text::resolve_slide_paragraph_aligns`] walks
    /// that chain); ECMA's own fallback for a cell is the table style
    /// part's `a:tcTxStyle`, which carries no alignment slot, so
    /// "authored on this paragraph, or the engine's left default" is the
    /// whole chain there is to read. [`None`] therefore means *left* at
    /// every call site, and is byte-identical to how every cell laid out
    /// before this was read.
    ///
    /// Read with [`extract_own_attr`] against the `a:pPr` element's own
    /// opening tag, never by searching the paragraph's span: `a:tcPr`'s
    /// own four edge lines each carry an unrelated `a:ln@algn`
    /// (`ST_PenAlignment`, `ctr`/`in` — which side of the cell boundary
    /// the stroke straddles), and this deck's own slide 23 authors 1,234
    /// `algn="ctr"` strings of which only part are paragraph alignments.
    pub align: Option<AlignKind>,
}

/// A table cell paragraph's own `a:buChar` mark and the `a:buFont` it is
/// drawn from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableBullet {
    /// `a:buChar@char`, verbatim — normally one character, but the
    /// attribute is a string and this carries whatever was authored.
    pub ch: String,
    /// `a:buFont@typeface`, if the paragraph names one. [`None`] leaves
    /// the mark to be drawn in the text's own face.
    pub typeface: Option<String>,
}

/// One directly-authored cell edge line (`a:tcPr/a:lnL`…`a:lnB`) — a
/// `CT_LineProperties`, the same element `a:ln` is, under a different
/// name per edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawCellBorder {
    /// The line's own colour, or `None` when it authors `a:noFill` —
    /// "this edge is deliberately **not** drawn", which is a real
    /// instruction and distinct from authoring no line at all.
    pub color: Option<FillRef>,
    /// `a:ln@w` in EMU; `0` when absent (ECMA's hairline default), left
    /// for the caller to floor.
    pub width_emu: i64,
    /// `a:prstDash@val`.
    pub dash: DashPattern,
}

/// The four edges of a cell, in the order [`RawTableCell::direct_borders`]
/// indexes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellEdge {
    /// `a:lnL`.
    Left,
    /// `a:lnR`.
    Right,
    /// `a:lnT`.
    Top,
    /// `a:lnB`.
    Bottom,
}

impl CellEdge {
    /// This edge's slot in [`RawTableCell::direct_borders`].
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            CellEdge::Left => 0,
            CellEdge::Right => 1,
            CellEdge::Top => 2,
            CellEdge::Bottom => 3,
        }
    }
}

/// `a:tcPr@vert` (`ST_TextVerticalType`) — which way a cell's own text
/// runs, reduced to the three cases this engine lays out.
///
/// The two rotated cases matter for **row height** before they matter
/// for painting: a vertical cell's text wraps against the cell's own
/// *height*, so its content imposes no height requirement on the row at
/// all — the row is sized by its horizontal cells, and the vertical text
/// then wraps into whatever height that produced. Measuring such a cell
/// as if its text ran horizontally is what made
/// `poi_table_test2.pptx`'s header 10px and its merged rows 3-4 29px
/// taller than PowerPoint's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CellTextDirection {
    /// `horz` (or absent): ordinary left-to-right text.
    #[default]
    Horz,
    /// `vert`: rotated 90 degrees clockwise, reading top to bottom.
    Vert,
    /// `vert270`: rotated 90 degrees anticlockwise, reading bottom to top.
    Vert270,
}

impl CellTextDirection {
    /// Is this one of the two rotated directions?
    #[must_use]
    pub fn is_rotated(self) -> bool {
        !matches!(self, CellTextDirection::Horz)
    }
}

/// One `a:tc`'s own text margins (`a:tcPr@marL`/`@marR`/`@marT`/`@marB`),
/// EMU.
///
/// ECMA's defaults for these four are numerically identical to
/// `a:bodyPr@lIns`/`@rIns`/`@tIns`/`@bIns`'s (91440/91440/45720/45720) —
/// the same constants [`crate::text`] already defines — so
/// [`Default`] here is a real ECMA default, not a convenient guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawTableCellMargins {
    /// `@marL`.
    pub l: i64,
    /// `@marR`.
    pub r: i64,
    /// `@marT`.
    pub t: i64,
    /// `@marB`.
    pub b: i64,
}

impl Default for RawTableCellMargins {
    fn default() -> Self {
        Self {
            l: crate::text::DEFAULT_INSET_L_EMU,
            r: crate::text::DEFAULT_INSET_R_EMU,
            t: crate::text::DEFAULT_INSET_T_EMU,
            b: crate::text::DEFAULT_INSET_B_EMU,
        }
    }
}

/// One `a:r` inside a table cell's paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableRun {
    /// `a:t`'s own decoded text content (entity/numeric references
    /// resolved via [`xenon_xml::text::attr_value`] — the same decode
    /// rules `xenon_xml::text::element_text` uses for a typed `Run.text`,
    /// applied to a raw byte span instead of a `RawTree` node since this
    /// run was never lifted through the typed model at all).
    pub text: String,
    /// This run's own directly-authored `a:rPr@cap`, or `None` when it
    /// authors none.
    ///
    /// **Cell text ignored `@cap` entirely.** Ordinary shape text has
    /// applied it since long before this; a table cell is the same run
    /// property with the same meaning, and it reaches the MEASUREMENT as
    /// well as the painter, because upper-casing a string changes how
    /// wide it is and therefore where its cell wraps.
    ///
    /// `Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_
    /// .pptx` slide15 is the fixture: its table's header row authors
    /// `<a:rPr lang="en-US" sz="1200" b="1" cap="all">` over the words
    /// "Strategy", "How" and "Result", which PowerPoint's own export
    /// sets as "STRATEGY", "HOW" and "RESULT".
    pub caps: Option<xenon_model::tree::CapsKind>,
    /// This run's own directly-authored `a:rPr@sz` (hundredths of a
    /// point), or `None` when absent/unparseable — callers default to
    /// [`crate::text::DEFAULT_SZ_CENTIPT`], the same ECMA default every
    /// other run in this engine already falls back to. No chain
    /// resolution (`p:lstStyle`/theme/placeholder) — "directly authored
    /// or the flat engine default," the same posture the task's own scope
    /// note states for cell text generally.
    pub sz_centipt: Option<i32>,
    /// This run's own directly-authored `a:rPr/a:latin@typeface`, or
    /// `None` when it authors none.
    ///
    /// **Table text was set in Carlito whatever the file asked for.**
    /// Both the measurement (`crate::render::layout_table_cell`) and the
    /// painter called `crate::fonts::carlito_face` unconditionally, so a
    /// table in Cambria, Arial or Times New Roman was laid out and drawn
    /// in a Calibri-metric face. Across this corpus 111 ground-truth
    /// points carry a table, and inside those tables `Cambria` is
    /// authored 151 times, `Arial` 69 and `Times New Roman` 21 — three
    /// families this engine bundles a real substitute for and was not
    /// using.
    ///
    /// **Direct `a:latin` only**, no `p:lstStyle`/theme/table-style
    /// chain: the same "directly authored or the flat engine default"
    /// posture [`Self::sz_centipt`] states, and the families that matter
    /// here are all authored on the run. A run that authors none keeps
    /// Carlito, which is what every cell did before and is the right
    /// answer whenever the theme's own minor latin is Calibri (`Calibri`
    /// is itself authored 402 times inside these tables).
    ///
    /// Read at `a:rPr`'s own child level, scoped to the `a:rPr` span, so
    /// an `a:latin` belonging to something else in the paragraph cannot
    /// be mistaken for it.
    pub typeface: Option<String>,
    /// This run's own directly-authored `a:rPr/a:solidFill` color, or
    /// `None` when the run authors none — the cell's table-style
    /// `a:tcTxStyle` color then applies, and below that the engine
    /// default. Read at `a:rPr`'s **direct-child** level so a line
    /// (`a:ln`), underline (`a:uFill`) or highlight color nested in the
    /// same `a:rPr` can never be mistaken for the glyph color.
    pub color: Option<FillRef>,
    /// `a:rPr@b`, or `None` when absent (inherit).
    pub bold: Option<bool>,
    /// `a:rPr@i`, or `None` when absent (inherit).
    pub italic: Option<bool>,
    /// This run's own directly-authored `a:rPr/a:highlight` color — the
    /// opaque box PowerPoint paints behind the run's glyphs — or `None`
    /// when the run authors none. Unlike [`Self::color`] there is no
    /// style layer below it: a table style's `a:tcTxStyle` has no
    /// highlight slot at all, so "authored on this run, or nothing" is
    /// the whole chain. Real corpus deck: `Test_Examples/pptx/
    /// poi_highlight-test-case.pptx` slide1's single table cell, whose
    /// one paragraph carries a green-highlighted span and a
    /// navy-highlighted span among three unhighlighted ones.
    pub highlight: Option<FillRef>,
    /// The `kern` size of this run in hundredths of a point -- kerning from that size up, `0` = never. As LIFTED it is this run's own
    /// `a:rPr@kern`, `None` when it authors none; `crate::render` then fills every `None` with the document's default text style's value
    /// ([`crate::text::default_text_kern_centipt`]) before anything is measured, so a run no default has reached (a unit test's) is the
    /// historical always-kerned one.
    ///
    /// **Table text is kerned by the rule text boxes are** (`tools/ppt-calibration/gen_table_width_decks.py`): "AVATAR WAVE" at 11 pt
    /// under `kern="1200"` -- or none, in a document whose default is 1200 -- is set 7.5 px wider in PowerPoint's export than the kerned
    /// line (Arial 106.3 px against 98.9), at 12 pt it is kerned to within a pixel, and `kern="0"` is plain at every size.
    pub kern_centipt: Option<i32>,
}

/// Scan a `p:graphicFrame`'s own [`UnknownBag`] (`xenon_model::tree::
/// GraphicFrame::unknown`) for its `a:graphic` child and, within it, a
/// nested `a:tbl` — the exact "search the bag's entries for the one whose
/// local name matches, then string-scan its raw bytes" idiom
/// [`crate::theme::shape_blip_fill_rid`] already established for
/// `a:blipFill`. `None` when there is no `a:graphic` entry at all, no
/// nested `a:tbl`, or the `a:tblGrid` has zero parseable `a:gridCol`
/// entries (nothing to lay a grid out with) — never a panic, and never a
/// half-built [`RawTable`] with an empty grid.
///
/// Callers are expected to already know this frame's `graphic_ref.uri` is
/// the table graphic-data URI ([`crate::shape_kind::TABLE_GRAPHIC_DATA_URI`])
/// before calling this — this function itself never re-checks that URI
/// (same "caller already classified it" posture as every other bag
/// scanner in this crate, which never re-derives its own precondition
/// either).
#[must_use]
pub fn table_in_graphic_frame_bag(bag: &UnknownBag) -> Option<RawTable> {
    let graphic_bytes = bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"graphic".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(graphic_bytes).ok()?;

    let tbl_start = find_tag_start(text, "tbl")?;
    let tbl_end = find_tag_close(text, tbl_start, "tbl")?;
    let tbl_text = &text[tbl_start..tbl_end];

    let grid_start = find_tag_start(tbl_text, "tblGrid")?;
    let grid_end = find_tag_close(tbl_text, grid_start, "tblGrid")?;
    let col_widths_emu = parse_grid_cols(&tbl_text[grid_start..grid_end]);
    if col_widths_emu.is_empty() {
        return None;
    }

    let mut rows = parse_rows(&tbl_text[grid_end..]);
    repair_rows(&mut rows, col_widths_emu.len());
    let tbl_pr = parse_tbl_pr(tbl_text);

    Some(RawTable {
        col_widths_emu,
        rows,
        tbl_pr,
    })
}

/// `a:tbl/a:tblPr` -> [`RawTblPr`]. `a:tblPr` always precedes `a:tblGrid`
/// per ECMA's own `CT_Table` content model (`a:tblPr?, a:tblGrid,
/// a:tr*`), so scanning the whole `a:tbl` span for it (rather than a
/// pre-sliced sub-span, the way [`parse_grid_cols`]/[`parse_rows`] are
/// handed one) is safe -- no row/cell ever authors an element literally
/// named `tblPr`. [`RawTblPr::default`] (every flag `false`, no style id)
/// when `a:tblPr` itself is absent or unparseable, same REL-REQ-5
/// "defensive degrade, never fabricated" posture every other reader here
/// already has.
fn parse_tbl_pr(tbl_text: &str) -> RawTblPr {
    let Some(tblpr_start) = find_tag_start(tbl_text, "tblPr") else {
        return RawTblPr::default();
    };
    let Some(tblpr_end) = find_tag_close(tbl_text, tblpr_start, "tblPr") else {
        return RawTblPr::default();
    };
    let table_style_id = find_tag_start(&tbl_text[tblpr_start..tblpr_end], "tableStyleId")
        .map(|rel_start| tblpr_start + rel_start)
        .map(|abs_start| element_text_in(tbl_text, abs_start, "tableStyleId"))
        .filter(|s| !s.is_empty());
    // The whole `a:effectLst` element, from inside `a:tblPr`'s own span
    // so a cell's or a style's effect list can never be mistaken for the
    // table's -- the same containment `tableStyleId` above relies on.
    let effect_lst = find_tag_start(&tbl_text[tblpr_start..tblpr_end], "effectLst")
        .map(|rel_start| tblpr_start + rel_start)
        .and_then(|abs_start| {
            // `find_tag_start` reports the tag NAME's own position, one
            // past the `<` (that is what `extract_own_attr` above wants
            // from it), and a span reader needs the whole element --
            // including the angle bracket, or it sees no element at all.
            let open = abs_start.checked_sub(1)?;
            find_tag_close(tbl_text, abs_start, "effectLst")
                .map(|abs_end| tbl_text[open..abs_end].to_string())
        });
    RawTblPr {
        first_row: attr_bool_on(tbl_text, tblpr_start, "firstRow"),
        last_row: attr_bool_on(tbl_text, tblpr_start, "lastRow"),
        first_col: attr_bool_on(tbl_text, tblpr_start, "firstCol"),
        last_col: attr_bool_on(tbl_text, tblpr_start, "lastCol"),
        band_row: attr_bool_on(tbl_text, tblpr_start, "bandRow"),
        band_col: attr_bool_on(tbl_text, tblpr_start, "bandCol"),
        table_style_id,
        effect_lst,
    }
}

/// One `xsd:boolean`-shaped attribute (`a:tblPr`'s six banding/first/last
/// flags all use this grammar): `"1"`/`"true"` is `true`, everything else
/// (`"0"`, `"false"`, absent, unparseable) is `false` — ECMA's own
/// `xsd:boolean` lexical space, and REL-REQ-5's own "absent/malformed
/// degrades to the conservative default" posture (a flag this engine
/// mis-reads `false` just means one less style layer applies, never a
/// fabricated banding/first/last classification).
fn attr_bool_on(text: &str, tag_start: usize, attr: &str) -> bool {
    matches!(
        extract_own_attr(text, tag_start, attr).as_deref(),
        Some("1") | Some("true")
    )
}

/// Repeated `a:gridCol@w` within an `a:tblGrid`'s own span — the same
/// "`find_tag_start`/`find_tag_close`, advance the cursor past each
/// match" repeated-sibling idiom [`crate::theme`]'s own `a:gs` (gradient
/// stop) scanner already uses. A `gridCol` with no parseable `@w` is
/// silently skipped (never a zero-width fabrication).
fn parse_grid_cols(grid_text: &str) -> Vec<i64> {
    let mut widths = Vec::new();
    let mut rest = grid_text;
    while let Some(col_start) = find_tag_start(rest, "gridCol") {
        let Some(col_end) = find_tag_close(rest, col_start, "gridCol") else {
            break;
        };
        if let Some(w) = extract_own_attr(rest, col_start, "w").and_then(|s| s.parse().ok()) {
            widths.push(w);
        }
        rest = &rest[col_end..];
    }
    widths
}

/// Repeated `a:tr` within (the post-`a:tblGrid` remainder of) an `a:tbl`'s
/// own span — same repeated-sibling idiom as [`parse_grid_cols`].
fn parse_rows(rest_of_tbl: &str) -> Vec<RawTableRow> {
    let mut rows = Vec::new();
    let mut rest = rest_of_tbl;
    while let Some(tr_start) = find_tag_start(rest, "tr") {
        let Some(tr_end) = find_tag_close(rest, tr_start, "tr") else {
            break;
        };
        let height_emu = extract_own_attr(rest, tr_start, "h")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let cells = parse_cells(&rest[tr_start..tr_end]);
        rows.push(RawTableRow { height_emu, cells });
        rest = &rest[tr_end..];
    }
    rows
}

/// **PowerPoint repairs a row whose merges do not add up**, and so does this. A `gridSpan` cell whose next `gridSpan - 1` cells are not all
/// `hMerge` continuations loses its span (nothing continues it), and a row with fewer cells than the grid has columns gets empty cells appended
/// to reach it: `Test_Examples/pptx/poi_LIBRE_OFFICE-100610-0.pptx` slide 8 has a ten-cell row for a twelve-column grid whose last cell is
/// `gridSpan="3"` with no continuation, and PowerPoint's own export sets it in ONE column (the label wraps) with two bordered empty cells after
/// it. A well-formed table (every span continued, every row full) is untouched.
fn repair_rows(rows: &mut [RawTableRow], grid_cols: usize) {
    for row in rows {
        for i in 0..row.cells.len() {
            let span = row.cells[i].grid_span;
            if span > 1 {
                let continued = row
                    .cells
                    .get(i + 1..i + span)
                    .is_some_and(|rest| rest.iter().all(|c| c.h_merge));
                if !continued {
                    row.cells[i].grid_span = 1;
                }
            }
        }
        while row.cells.len() < grid_cols {
            row.cells.push(padding_cell());
        }
    }
}

/// The cell [`repair_rows`] appends: no text, no fill, and a black 1 pt line on all four edges (what PowerPoint draws for it: `a:tcPr`-less
/// cells of a table with no style are gridded).
fn padding_cell() -> RawTableCell {
    let black = || {
        Some(RawCellBorder {
            color: Some(FillRef {
                base: FillColorRef::Srgb(Rgb { r: 0, g: 0, b: 0 }),
                transforms: Vec::new(),
            }),
            width_emu: 12_700,
            dash: DashPattern::Solid,
        })
    };
    RawTableCell {
        paragraphs: Vec::new(),
        margins: RawTableCellMargins::default(),
        grid_span: 1,
        row_span: 1,
        h_merge: false,
        v_merge: false,
        vert: CellTextDirection::Horz,
        anchor: AnchorKind::Top,
        direct_fill: None,
        direct_borders: [black(), black(), black(), black()],
        has_direct_border: true,
    }
}

/// Repeated `a:tc` within one `a:tr`'s own span.
fn parse_cells(tr_text: &str) -> Vec<RawTableCell> {
    let mut cells = Vec::new();
    let mut rest = tr_text;
    while let Some(tc_start) = find_tag_start(rest, "tc") {
        let Some(tc_end) = find_tag_close(rest, tc_start, "tc") else {
            break;
        };
        let tc_text = &rest[tc_start..tc_end];
        let paragraphs = parse_txbody_paragraphs(tc_text);
        let direct_fill = tc_pr_direct_fill(tc_text);
        let has_direct_border = tc_pr_has_direct_border(tc_text);
        let margins = tc_pr_margins(tc_text);
        let direct_borders = tc_pr_direct_borders(tc_text);
        // `a:tc`'s own span/merge attributes, read off the `a:tc` open tag
        // itself (`extract_own_attr` stops at that tag's own `>`), so a
        // nested element's same-named attribute cannot be picked up.
        let span_attr = |name: &str| -> Option<usize> {
            extract_own_attr(tc_text, 0, name).and_then(|v| v.parse().ok())
        };
        let merge_attr = |name: &str| -> bool {
            extract_own_attr(tc_text, 0, name).is_some_and(|v| v == "1" || v == "true")
        };
        // `eaVert`/`mongolianVert`/`wordArtVert`/`wordArtVertRtl` are
        // recognized `ST_TextVerticalType` values this engine does not
        // lay out; they degrade to `Horz` rather than to a guessed
        // rotation, the same posture every other partial read here takes.
        let vert = match find_tag_start(tc_text, "tcPr")
            .and_then(|start| extract_own_attr(tc_text, start, "vert"))
            .as_deref()
        {
            Some("vert") => CellTextDirection::Vert,
            Some("vert270") => CellTextDirection::Vert270,
            _ => CellTextDirection::Horz,
        };
        // `a:tcPr@anchor`, off that element's own opening tag. `t` is
        // ECMA's default and is also what an unrecognized value degrades
        // to (REL-REQ-5), never a guessed centring.
        let anchor = match find_tag_start(tc_text, "tcPr")
            .and_then(|start| extract_own_attr(tc_text, start, "anchor"))
            .as_deref()
        {
            Some("ctr") => AnchorKind::Center,
            Some("b") => AnchorKind::Bottom,
            Some("just") => AnchorKind::Justify,
            Some("dist") => AnchorKind::Distribute,
            _ => AnchorKind::Top,
        };
        cells.push(RawTableCell {
            paragraphs,
            margins,
            direct_borders,
            vert,
            anchor,
            grid_span: span_attr("gridSpan").unwrap_or(1).max(1),
            row_span: span_attr("rowSpan").unwrap_or(1).max(1),
            h_merge: merge_attr("hMerge"),
            v_merge: merge_attr("vMerge"),
            direct_fill,
            has_direct_border,
        });
        rest = &rest[tc_end..];
    }
    cells
}

/// `a:tc/a:tcPr`'s own direct fill choice — this cell's directly-authored
/// override, ECMA's ordinary "explicit beats inherited" precedence
/// applied to table cells (highest of every fill source this engine
/// resolves for a cell — above even `a:tblStyle`'s own layered parts, see
/// [`crate::table_style`]'s own module doc comment for the full
/// precedence chain). `None` when `a:tcPr` is absent, has no direct
/// `EG_FillProperties` child at all, or that child is a fill *kind* this
/// engine doesn't resolve (`a:gradFill`/`a:blipFill`/`a:pattFill`/
/// `a:grpFill` — degrades to "no override," same disclosed scope limit
/// [`crate::table_style`]'s own table-style-part reader has).
///
/// **Why this can't reuse [`find_tag_start`]'s "search anywhere in this
/// span" idiom the way every other scanner in this module does**: those
/// helpers search *anywhere* in the given span, not just at the
/// direct-child level — safe everywhere else in this module because
/// every other scanned span (`a:tblGrid`, `a:tr`, `a:p`) never nests a
/// same- or sibling-named element inside an unrelated descendant.
/// `a:tcPr` is the first exception: its own border sides (`a:lnL`/
/// `a:lnR`/`a:lnT`/`a:lnB`/`a:lnTlToBr`/`a:lnBlToTr`, each an `a:ln` that
/// may carry its own line-color `a:solidFill`) can nest a `solidFill`
/// that is NOT this cell's own fill — a naive `find_tag_start(tcpr_text,
/// "solidFill")` would false-positive on a border's line color. This
/// walks `a:tcPr`'s direct children only, tracking each sibling's own
/// close via [`find_tag_close`] (which itself resolves each element's
/// *own* matching close tag regardless of what's nested inside it, per
/// that function's own doc comment) rather than naively searching for
/// the first matching tag name anywhere in the span.
/// Does this `a:tc` author any of `a:tcPr`'s four edge lines?
///
/// Presence only -- see [`RawTableCell::has_direct_border`] for why that
/// is the useful question. Scoped to the cell's own `a:tcPr` span so a
/// line authored inside the cell's *text* (a run's `a:ln`, say) cannot
/// be mistaken for a cell border.
/// `a:tc/a:tcPr`'s own four edge lines, each parsed as the
/// `CT_LineProperties` it is: `@w`, its `EG_FillProperties` choice
/// (`a:solidFill` -> a colour, `a:noFill` -> explicitly not drawn), and
/// its `a:prstDash@val`.
///
/// Walks `a:tcPr`'s **direct** children for the same reason
/// [`tc_pr_direct_fill`] does -- an edge line nests its own
/// `a:solidFill`, so a span-wide search cannot tell one edge's colour
/// from another's, nor from the cell's own fill.
fn tc_pr_direct_borders(tc_text: &str) -> [Option<RawCellBorder>; 4] {
    let mut out: [Option<RawCellBorder>; 4] = Default::default();
    let Some(tcpr_start) = find_tag_start(tc_text, "tcPr") else {
        return out;
    };
    let Some(tcpr_end) = find_tag_close(tc_text, tcpr_start, "tcPr") else {
        return out;
    };
    let Some(attrs_end) = tc_text[tcpr_start..].find(['>', '/']).map(|p| p + tcpr_start) else {
        return out;
    };
    if tc_text.as_bytes().get(attrs_end) == Some(&b'/') {
        return out; // self-closing <a:tcPr/>: no children at all
    }
    let mut pos = attrs_end + 1;
    while pos < tcpr_end {
        let Some(lt_rel) = tc_text[pos..tcpr_end].find('<') else {
            break;
        };
        let start = pos + lt_rel;
        if tc_text.as_bytes().get(start + 1) == Some(&b'/') {
            break; // a:tcPr's own closing tag
        }
        let name_start = start + 1;
        let Some(name_end_rel) =
            tc_text[name_start..tcpr_end].find([' ', '\t', '\n', '\r', '/', '>'])
        else {
            break;
        };
        let name_end = name_start + name_end_rel;
        let local = tc_text[name_start..name_end]
            .rsplit(':')
            .next()
            .unwrap_or(&tc_text[name_start..name_end]);
        let edge = match local {
            "lnL" => Some(CellEdge::Left),
            "lnR" => Some(CellEdge::Right),
            "lnT" => Some(CellEdge::Top),
            "lnB" => Some(CellEdge::Bottom),
            // a:lnTlToBr / a:lnBlToTr are the diagonals -- recognized,
            // deliberately not modelled (this engine draws no cell
            // diagonals), same posture `crate::table_style`'s own
            // `BorderEdge::from_local` already takes.
            _ => None,
        };
        let Some(child_end) = find_tag_close(tc_text, start, local) else {
            break;
        };
        if let Some(edge) = edge {
            out[edge.index()] = parse_cell_border(&tc_text[start..child_end]);
        }
        pos = child_end;
    }
    out
}

/// One `a:lnL`/`a:lnR`/`a:lnT`/`a:lnB` span -> its [`RawCellBorder`].
/// `None` when the element authors no `EG_FillProperties` choice this
/// module resolves -- neither a colour nor an explicit `a:noFill`, so
/// nothing to say about the edge (the style layer still applies).
fn parse_cell_border(ln_text: &str) -> Option<RawCellBorder> {
    let width_emu = extract_own_attr(ln_text, 0, "w")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let dash = shape_ln_dash_in(ln_text);
    if let Some(sf) = find_tag_start(ln_text, "solidFill") {
        let end = find_tag_close(ln_text, sf, "solidFill")?;
        // `a:solidFill` is the first fill child of this line and holds
        // exactly one colour element -- no sibling here can shadow it.
        return Some(RawCellBorder {
            color: color_ref_in(&ln_text[sf..end]),
            width_emu,
            dash,
        });
    }
    if find_tag_start(ln_text, "noFill").is_some() {
        return Some(RawCellBorder {
            color: None,
            width_emu,
            dash,
        });
    }
    None // a:gradFill/a:pattFill on a line: recognized, not resolved
}

fn tc_pr_has_direct_border(tc_text: &str) -> bool {
    let Some(tcpr_start) = find_tag_start(tc_text, "tcPr") else {
        return false;
    };
    let Some(tcpr_end) = find_tag_close(tc_text, tcpr_start, "tcPr") else {
        return false;
    };
    let span = &tc_text[tcpr_start..tcpr_end];
    ["<a:lnL", "<a:lnR", "<a:lnT", "<a:lnB"]
        .iter()
        .any(|tag| span.contains(tag))
}

/// `a:tc/a:tcPr`'s own four text margins, each defaulted independently:
/// a cell that authors `marT="0"` and nothing else keeps ECMA's defaults
/// on the other three.
fn tc_pr_margins(tc_text: &str) -> RawTableCellMargins {
    let mut out = RawTableCellMargins::default();
    let Some(tcpr_start) = find_tag_start(tc_text, "tcPr") else {
        return out;
    };
    let read = |attr: &str| -> Option<i64> {
        extract_own_attr(tc_text, tcpr_start, attr).and_then(|s| s.parse().ok())
    };
    if let Some(v) = read("marL") {
        out.l = v;
    }
    if let Some(v) = read("marR") {
        out.r = v;
    }
    if let Some(v) = read("marT") {
        out.t = v;
    }
    if let Some(v) = read("marB") {
        out.b = v;
    }
    out
}

fn tc_pr_direct_fill(tc_text: &str) -> Option<DirectFill> {
    let tcpr_start = find_tag_start(tc_text, "tcPr")?;
    let tcpr_end = find_tag_close(tc_text, tcpr_start, "tcPr")?;
    let attrs_end = tc_text[tcpr_start..].find(['>', '/']).map(|p| p + tcpr_start)?;
    if tc_text.as_bytes().get(attrs_end) == Some(&b'/') {
        return None; // self-closing <a:tcPr/>: no fill child at all
    }
    let mut pos = attrs_end + 1;
    while pos < tcpr_end {
        let lt_rel = tc_text[pos..tcpr_end].find('<')?;
        let start = pos + lt_rel;
        if tc_text.as_bytes().get(start + 1) == Some(&b'/') {
            break; // a:tcPr's own closing tag
        }
        let name_start = start + 1;
        let name_end_rel =
            tc_text[name_start..tcpr_end].find([' ', '\t', '\n', '\r', '/', '>'])?;
        let name_end = name_start + name_end_rel;
        let local = tc_text[name_start..name_end]
            .rsplit(':')
            .next()
            .unwrap_or(&tc_text[name_start..name_end]);
        let child_end = find_tag_close(tc_text, start, local)?;
        match local {
            "solidFill" => return color_ref_in(&tc_text[start..child_end]).map(DirectFill::Solid),
            "noFill" => return Some(DirectFill::NoFill),
            "gradFill" | "blipFill" | "pattFill" | "grpFill" => return None,
            _ => {} // a border side (lnL/lnR/lnT/lnB/lnTlToBr/lnBlToTr) or
                     // headers -- not a fill choice; keep scanning siblings
        }
        pos = child_end;
    }
    None
}

/// `a:tc/a:txBody/a:p*` — `Vec::new()` when the cell has no `a:txBody` at
/// all (an empty cell, legal and common — e.g. the corner cell of a
/// header-banded table).
fn parse_txbody_paragraphs(tc_text: &str) -> Vec<RawTableParagraph> {
    let Some(txbody_start) = find_tag_start(tc_text, "txBody") else {
        return Vec::new();
    };
    let Some(txbody_end) = find_tag_close(tc_text, txbody_start, "txBody") else {
        return Vec::new();
    };
    let txbody_text = &tc_text[txbody_start..txbody_end];

    let mut paragraphs = Vec::new();
    let mut rest = txbody_text;
    while let Some(p_start) = find_tag_start(rest, "p") {
        let Some(p_end) = find_tag_close(rest, p_start, "p") else {
            break;
        };
        let p_text = &rest[p_start..p_end];
        let (mar_l_emu, indent_emu, bullet, has_auto_num_bullet) =
            p_pr_indent_and_bullet(p_text);
        paragraphs.push(RawTableParagraph {
            runs: parse_runs(p_text),
            line_spacing_pct1000: p_pr_line_spacing_pct1000(p_text),
            space_before: p_pr_spacing(p_text, "spcBef"),
            end_para_sz_centipt: find_tag_start(p_text, "endParaRPr")
                .and_then(|start| extract_own_attr(p_text, start, "sz"))
                .and_then(|v| v.parse().ok()),
            mar_l_emu,
            indent_emu,
            has_auto_num_bullet,
            bullet,
            align: p_pr_align(p_text),
        });
        rest = &rest[p_end..];
    }
    paragraphs
}

/// `a:p/a:pPr`'s own `@marL`/`@indent` and `a:buChar`/`a:buNone`.
///
/// Scoped to the `a:pPr` span exactly as
/// [`p_pr_line_spacing_pct1000`] is, so a `a:buChar` belonging to
/// something else inside the paragraph cannot be picked up. A paragraph
/// with no `a:pPr` at all is `(0, 0, None)` — no indent, no bullet —
/// which is byte-identical to how every cell laid out before this was
/// read.
///
/// `a:buNone` wins over a sibling `a:buChar` (ECMA makes them a choice
/// group; a file that somehow authors both is saying "no bullet" last and
/// loudest, and painting one anyway is the worse failure). `a:buAutoNum`
/// is deliberately not handled — see [`RawTableParagraph::bullet`].
fn p_pr_indent_and_bullet(p_text: &str) -> (i64, i64, Option<TableBullet>, bool) {
    let Some(ppr_start) = find_tag_start(p_text, "pPr") else {
        return (0, 0, None, false);
    };
    let Some(ppr_end) = find_tag_close(p_text, ppr_start, "pPr") else {
        return (0, 0, None, false);
    };
    let span = &p_text[ppr_start..ppr_end];
    let mar_l = extract_own_attr(p_text, ppr_start, "marL")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let indent = extract_own_attr(p_text, ppr_start, "indent")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let bullet = if find_tag_start(span, "buNone").is_some() {
        None
    } else {
        find_tag_start(span, "buChar")
            .and_then(|start| extract_own_attr(span, start, "char"))
            .filter(|ch| !ch.is_empty())
            .map(|ch| TableBullet {
                ch,
                typeface: find_tag_start(span, "buFont")
                    .and_then(|start| extract_own_attr(span, start, "typeface"))
                    .filter(|tf| !tf.is_empty()),
            })
    };
    // `a:buNone` wins over this too, and for the same reason it wins
    // over `a:buChar`: a paragraph authoring both is saying "no bullet"
    // last and loudest.
    let has_auto_num =
        find_tag_start(span, "buNone").is_none() && find_tag_start(span, "buAutoNum").is_some();
    (mar_l, indent, bullet, has_auto_num)
}

/// `a:p/a:pPr@algn` — this paragraph's own directly-authored horizontal
/// alignment, mapped onto [`AlignKind`]'s seven `ST_TextAlignType`
/// values.
///
/// Read off the `a:pPr` element's **own opening tag**
/// ([`extract_own_attr`]), deliberately not by searching the paragraph's
/// span for the string: a cell's `a:tcPr/a:lnL`…`a:lnB` each carry their
/// own, unrelated `a:ln@algn` (`ST_PenAlignment`), and so do their nested
/// `a:prstDash` siblings in some producers' output. Scanning the span
/// would read a pen alignment as a paragraph alignment on exactly the
/// decks this is for.
///
/// [`None`] for a paragraph with no `a:pPr`, an `a:pPr` with no `@algn`,
/// or an `@algn` whose value is outside the type (REL-REQ-5: degrade to
/// "no opinion", which every caller reads as the engine's left default,
/// never a fabricated centring).
fn p_pr_align(p_text: &str) -> Option<AlignKind> {
    let ppr_start = find_tag_start(p_text, "pPr")?;
    let v = extract_own_attr(p_text, ppr_start, "algn")?;
    Some(match v.as_str() {
        "l" => AlignKind::Left,
        "ctr" => AlignKind::Center,
        "r" => AlignKind::Right,
        "just" => AlignKind::Justify,
        "justLow" => AlignKind::JustifyLow,
        "dist" => AlignKind::Distribute,
        "thaiDist" => AlignKind::ThaiDistribute,
        _ => return None,
    })
}

/// `a:p/a:pPr/a:lnSpc/a:spcPct@val` — the paragraph's own percentage
/// line spacing, in 1000ths of a percent.
///
/// Scoped to the `a:pPr` span so a `a:lnSpc` nested in something else
/// inside the paragraph cannot be picked up, and deliberately blind to
/// `a:lnSpc`'s other alternative (`a:spcPts`, an absolute point height):
/// that one is recognized as present and left unmodelled rather than
/// converted into a percentage it is not.
fn p_pr_line_spacing_pct1000(p_text: &str) -> Option<i32> {
    let ppr_start = find_tag_start(p_text, "pPr")?;
    let ppr_end = find_tag_close(p_text, ppr_start, "pPr")?;
    let span = &p_text[ppr_start..ppr_end];
    let lnspc_start = find_tag_start(span, "lnSpc")?;
    let lnspc_end = find_tag_close(span, lnspc_start, "lnSpc")?;
    let lnspc = &span[lnspc_start..lnspc_end];
    let pct_start = find_tag_start(lnspc, "spcPct")?;
    extract_own_attr(lnspc, pct_start, "val")?.parse().ok()
}

/// `a:p/a:pPr/a:spcBef`'s (or `a:spcAft`'s) own `a:spcPct`/`a:spcPts`.
///
/// Scoped to the `a:pPr` span, and both hops are **direct** lookups
/// inside their own wrapper, never a search across the paragraph: `a:pPr`
/// also carries `a:lnSpc`, whose own `a:spcPct` is a line *height* and
/// not an inter-paragraph gap at all, and confusing the two would
/// silently rescale every line. `a:spcPct` is checked first because
/// `CT_TextSpacing` is a choice group — at most one is ever present —
/// the same ordering and the same `None`-when-unparseable posture
/// `crate::diagram`'s own reader for this identical grammar uses.
fn p_pr_spacing(p_text: &str, tag: &str) -> Option<PctOrPts> {
    let ppr_start = find_tag_start(p_text, "pPr")?;
    let ppr_end = find_tag_close(p_text, ppr_start, "pPr")?;
    let span = &p_text[ppr_start..ppr_end];
    let w_start = find_tag_start(span, tag)?;
    let w_end = find_tag_close(span, w_start, tag)?;
    let wrapper = &span[w_start..w_end];
    if let Some(pct_start) = find_tag_start(wrapper, "spcPct") {
        return extract_own_attr(wrapper, pct_start, "val")?
            .parse()
            .ok()
            .map(PctOrPts::Pct);
    }
    let pts_start = find_tag_start(wrapper, "spcPts")?;
    extract_own_attr(wrapper, pts_start, "val")?
        .parse()
        .ok()
        .map(PctOrPts::Pts)
}

/// `a:p/a:r*` — a run with no `a:t` at all contributes an empty-text
/// entry rather than being dropped (mirrors `xenon_core::text::
/// resolve_slide_text_runs`'s own "an empty text run gets its own
/// zero-width entry" posture: structurally present, just nothing to
/// shape).
fn parse_runs(p_text: &str) -> Vec<RawTableRun> {
    let mut runs = Vec::new();
    let mut rest = p_text;
    while let Some(r_start) = find_tag_start(rest, "r") {
        let Some(r_end) = find_tag_close(rest, r_start, "r") else {
            break;
        };
        let r_text = &rest[r_start..r_end];
        let rpr_start = find_tag_start(r_text, "rPr");
        let sz_centipt = rpr_start
            .and_then(|start| extract_own_attr(r_text, start, "sz"))
            .and_then(|s| s.parse().ok());
        let typeface = rpr_start
            .and_then(|start| find_tag_close(r_text, start, "rPr").map(|end| (start, end)))
            .and_then(|(start, end)| {
                let span = &r_text[start..end];
                let latin = find_tag_start(span, "latin")?;
                extract_own_attr(span, latin, "typeface")
            })
            .filter(|tf| !tf.is_empty());
        let bold = rpr_start
            .and_then(|start| extract_own_attr(r_text, start, "b"))
            .and_then(|s| parse_xsd_bool(&s));
        let italic = rpr_start
            .and_then(|start| extract_own_attr(r_text, start, "i"))
            .and_then(|s| parse_xsd_bool(&s));
        let caps = rpr_start
            .and_then(|start| extract_own_attr(r_text, start, "cap"))
            .and_then(|v| crate::text::caps_kind_from_attr(&v));
        let color = rpr_start.and_then(|start| rpr_direct_solid_fill(r_text, start));
        let highlight = rpr_start.and_then(|start| rpr_direct_highlight(r_text, start));
        let kern_centipt = rpr_start
            .and_then(|start| extract_own_attr(r_text, start, "kern"))
            .and_then(|v| v.parse().ok());
        let text = find_tag_start(r_text, "t")
            .map(|t_start| element_text_in(r_text, t_start, "t"))
            .unwrap_or_default();
        runs.push(RawTableRun {
            text,
            caps,
            sz_centipt,
            typeface,
            color,
            bold,
            italic,
            highlight,
            kern_centipt,
        });
        rest = &rest[r_end..];
    }
    runs
}

/// `xsd:boolean`'s own four lexical forms. `None` for anything else —
/// an unparseable attribute is "not authored", never a fabricated
/// `false` (REL-REQ-5).
fn parse_xsd_bool(v: &str) -> Option<bool> {
    match v {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

/// A run's own glyph color: `a:rPr`'s **direct** `a:solidFill` child.
///
/// The direct-child walk is not fussiness — it is the same hazard
/// [`tc_pr_direct_fill`]'s own doc comment describes one level up.
/// `a:rPr` legally nests `a:ln`, `a:uFill`, `a:highlight` and
/// `a:effectLst`, several of which carry a `a:solidFill` of their own; a
/// span-wide `find_tag_start(rpr, "solidFill")` would paint an
/// underline's or outline's color onto the glyphs.
fn rpr_direct_solid_fill(r_text: &str, rpr_start: usize) -> Option<FillRef> {
    let rpr_end = find_tag_close(r_text, rpr_start, "rPr")?;
    let attrs_end = r_text[rpr_start..].find(['>', '/']).map(|p| p + rpr_start)?;
    if r_text.as_bytes().get(attrs_end) == Some(&b'/') {
        return None; // self-closing <a:rPr/>: no children at all
    }
    let mut pos = attrs_end + 1;
    while pos < rpr_end {
        let lt_rel = r_text[pos..rpr_end].find('<')?;
        let start = pos + lt_rel;
        if r_text.as_bytes().get(start + 1) == Some(&b'/') {
            break; // a:rPr's own closing tag
        }
        let name_start = start + 1;
        let name_end_rel =
            r_text[name_start..rpr_end].find([' ', '\t', '\n', '\r', '/', '>'])?;
        let name_end = name_start + name_end_rel;
        let local = r_text[name_start..name_end]
            .rsplit(':')
            .next()
            .unwrap_or(&r_text[name_start..name_end]);
        let child_end = find_tag_close(r_text, start, local)?;
        match local {
            "solidFill" => return color_ref_in(&r_text[start..child_end]),
            // Any other fill kind at this level is this run's own color
            // choice too -- recognized, not resolved, and it must stop
            // the scan rather than let a later nested `solidFill` win.
            "noFill" | "gradFill" | "blipFill" | "pattFill" | "grpFill" => return None,
            _ => {}
        }
        pos = child_end;
    }
    None
}

/// A run's own highlight color: `a:rPr`'s `a:highlight` child.
///
/// [`rpr_direct_solid_fill`]'s sibling, but a **plain scan of `a:rPr`'s
/// own content span**, not that function's element-by-element direct-
/// child walk — and the difference is principled, not a shortcut.
/// `a:solidFill` needs the walk because several of `a:rPr`'s other legal
/// children (`a:ln`, `a:uFill`, `a:effectLst`) nest an `a:solidFill` of
/// their own, so a span-wide search would pick up an outline's or an
/// underline's color. `a:highlight` has no such collision: ECMA only
/// ever admits it as a direct child of a run-properties element
/// (`a:rPr`/`a:defRPr`/`a:endParaRPr`), and none of `a:rPr`'s own
/// children contains one, so the first `a:highlight` inside this
/// `a:rPr`'s content is necessarily this run's own.
///
/// `None` for a self-closing `<a:rPr/>` (no children at all), an
/// `a:rPr` with no `a:highlight`, or an `a:highlight` whose color choice
/// does not parse.
fn rpr_direct_highlight(r_text: &str, rpr_start: usize) -> Option<FillRef> {
    let rpr_end = find_tag_close(r_text, rpr_start, "rPr")?;
    let attrs_end = r_text[rpr_start..].find(['>', '/']).map(|p| p + rpr_start)?;
    if r_text.as_bytes().get(attrs_end) == Some(&b'/') {
        return None; // self-closing <a:rPr/>: no children at all
    }
    let inner = r_text.get(attrs_end + 1..rpr_end)?;
    let hl_start = find_tag_start(inner, "highlight")?;
    let hl_end = find_tag_close(inner, hl_start, "highlight")?;
    color_ref_in(&inner[hl_start..hl_end])
}

/// The decoded character-data content of the leaf element opening at
/// `tag_start` whose local name is `tag` (`a:t`'s only real caller here) —
/// empty string for a self-closing element (`<a:t/>`) or one with no `</`
/// closer found. See the module's own doc comment for the CDATA-
/// containing-a-literal-`</`edge case this does not handle (never
/// authored by PowerPoint in practice). Decodes via [`xenon_xml::text::
/// attr_value`] — that function's own contract ("decode one attribute
/// value") is written for attributes, but XML's entity/numeric-reference
/// decode rules are identical for text content, so reusing it here avoids
/// a second hand-rolled unescaper for the same five-entity-plus-numeric-
/// refs grammar quick-xml already implements once.
fn element_text_in(text: &str, tag_start: usize, tag: &str) -> String {
    let Some(attrs_end) = text[tag_start..].find(['>', '/']).map(|p| p + tag_start) else {
        return String::new();
    };
    if text.as_bytes().get(attrs_end) == Some(&b'/') {
        return String::new(); // self-closing <a:t/>: no text
    }
    let open_end = attrs_end + 1;
    let Some(tag_end) = find_tag_close(text, tag_start, tag) else {
        return String::new();
    };
    let Some(close_rel) = text.get(open_end..tag_end).and_then(|s| s.find("</")) else {
        return String::new();
    };
    let inner = &text[open_end..open_end + close_rel];
    xenon_xml::text::attr_value(inner.as_bytes()).unwrap_or_default()
}

/// The local (prefix-stripped) element name of one `<tag …>`-starting
/// byte span, or `None` if `bytes` does not start with a `<` tag open.
/// Same tiny helper as `crate::theme`'s/`crate::shape_kind`'s own copies —
/// kept separate rather than shared, per those modules' own doc comments
/// ("a future `xenon-model` typed read path retires every raw-XML half
/// together").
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

/// Byte offset just past `<` for a tag whose local name is `tag` (matches
/// any namespace prefix), or `None` if not found. Same helper as
/// `crate::theme::find_tag_start`.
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

/// The value of `attr` on the *opening* tag starting at `tag_start`. Same
/// helper as `crate::theme::extract_own_attr`.
fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// The byte offset just past the matching close of the tag opened at
/// `tag_start` (self-closing, or the paired end tag). Same helper (and
/// same "does not nest inside itself" precondition on `tag`) as
/// `crate::theme::find_tag_close` — see the module's own doc comment for
/// why that precondition holds for every tag this module ever passes in.
fn find_tag_close(text: &str, tag_start: usize, tag: &str) -> Option<usize> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    if text.as_bytes().get(attrs_end) == Some(&b'/') {
        let gt = text[attrs_end..].find('>')? + attrs_end;
        return Some(gt + 1);
    }
    let mut search_from = attrs_end;
    loop {
        let close_rel = text[search_from..].find("</")?;
        let close_start = search_from + close_rel + 2;
        let after = &text[close_start..];
        let name_end = after.find('>')?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(close_start + name_end + 1);
        }
        search_from = close_start + name_end + 1;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {

    /// `a:rPr@cap` reaches [`RawTableRun::caps`], scoped to its own
    /// `a:rPr` the same way `@sz`/`@b`/`a:latin` already are, so one
    /// run's caps cannot leak into its neighbour.
    ///
    /// The header row of `Test_Examples/pptx/poi_aascu.org_hbcu_
    /// leadershipsummit_cooper_.pptx` slide15's table authors exactly
    /// `<a:rPr lang="en-US" sz="1200" b="1" cap="all">`.
    #[test]
    fn parse_runs_reads_each_runs_own_cap() {
        let p = concat!(
            "<a:p><a:r><a:rPr lang=\"en-US\" sz=\"1200\" b=\"1\" cap=\"all\"/>",
            "<a:t>Strategy</a:t></a:r>",
            "<a:r><a:rPr lang=\"en-US\"/><a:t>plain</a:t></a:r>",
            "<a:r><a:rPr lang=\"en-US\" cap=\"none\"/><a:t>off</a:t></a:r>",
            "<a:r><a:rPr lang=\"en-US\" cap=\"small\"/><a:t>small</a:t></a:r></a:p>",
        );
        let runs = parse_runs(p);
        assert_eq!(runs.len(), 4, "{runs:?}");
        assert_eq!(
            runs[0].caps,
            Some(xenon_model::tree::CapsKind::All),
            "the header run's own cap=\"all\": {runs:?}"
        );
        assert_eq!(runs[1].caps, None, "a run authoring none resolves None: {runs:?}");
        assert_eq!(
            runs[2].caps,
            Some(xenon_model::tree::CapsKind::None),
            "an explicit cap=\"none\" is read, not dropped: {runs:?}"
        );
        assert_eq!(
            runs[3].caps,
            Some(xenon_model::tree::CapsKind::Small),
            "cap=\"small\" is read even though it paints unchanged: {runs:?}"
        );
        // The text itself is kept exactly as authored -- the capping
        // happens where the line is measured and painted, not here.
        assert_eq!(runs[0].text, "Strategy", "{runs:?}");
    }

    /// `a:rPr/a:latin@typeface` reaches [`RawTableRun::typeface`], scoped
    /// to its own `a:rPr` so a later run's face cannot leak into an
    /// earlier one.
    #[test]
    fn parse_runs_reads_each_runs_own_latin_typeface() {
        let p = concat!(
            "<a:p><a:r><a:rPr lang=\"en-GB\" b=\"1\">",
            "<a:latin typeface=\"Times New Roman\" pitchFamily=\"18\"/>",
            "</a:rPr><a:t>first</a:t></a:r>",
            "<a:r><a:rPr lang=\"en-GB\"/><a:t>second</a:t></a:r>",
            "<a:r><a:rPr lang=\"en-GB\"><a:latin typeface=\"Cambria\"/></a:rPr>",
            "<a:t>third</a:t></a:r></a:p>"
        );
        let runs = parse_runs(p);
        assert_eq!(runs.len(), 3, "{runs:?}");
        assert_eq!(runs[0].typeface.as_deref(), Some("Times New Roman"));
        assert_eq!(
            runs[1].typeface, None,
            "a run authoring no a:latin must not inherit its neighbour's"
        );
        assert_eq!(runs[2].typeface.as_deref(), Some("Cambria"));
    }

    use super::*;
    use xenon_xml::emit::Anchor;

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    /// Byte-for-byte this task's own real fixture (`Test_Examples/pptx/
    /// python-pptx_test_slides.pptx` slide1's "Table 15" shape, confirmed
    /// against the real deck's own `a:graphicFrame/a:graphic` subtree) —
    /// a 2-column, 2-row table with plain header/body text, no `a:rPr@sz`
    /// authored on any run (so every run must default at the *caller*,
    /// not resolve a size here).
    fn real_fixture_graphic_xml() -> Vec<u8> {
        br#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="2052228"/><a:gridCol w="2052228"/></a:tblGrid><a:tr h="370840"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Col head 1</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Col head 2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr><a:tr h="370840"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Cell text 1</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Cell text 2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#.to_vec()
    }

    /// **PowerPoint repairs a row whose merges do not add up.** `Test_Examples/pptx/poi_LIBRE_OFFICE-100610-0.pptx` slide 8 (a 12-column table) has a
    /// row of ten `a:tc`: nine plain cells and a tenth `gridSpan="3"` with NO `hMerge` continuation cells after it. PowerPoint's own export sets that
    /// label ("Vermelho") in ONE column, wrapped ("Vermel" / "ho"), and appends two empty cells with black 1 pt borders to bring the row to twelve:
    /// the span is dropped where nothing continues it, and a short row is padded. A span that IS continued (the table's first row: `gridSpan="12"`
    /// and eleven `hMerge` cells) is untouched.
    #[test]
    fn a_span_with_no_continuation_cells_loses_its_span_and_a_short_row_is_padded() {
        let tc = |attrs: &str, text: &str| {
            format!(
                "<a:tc{attrs}><a:txBody><a:bodyPr/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{text}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"
            )
        };
        let row = |cells: Vec<String>| format!("<a:tr h=\"370840\">{}</a:tr>", cells.concat());
        let xml = format!(
            "<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>{}</a:tblGrid>{}{}{}</a:tbl></a:graphicData></a:graphic>",
            "<a:gridCol w=\"960120\"/>".repeat(4),
            // a span that IS continued
            row(vec![
                tc(" gridSpan=\"4\"", "title"),
                tc(" hMerge=\"1\"", ""),
                tc(" hMerge=\"1\"", ""),
                tc(" hMerge=\"1\"", ""),
            ]),
            // a span nothing continues: three cells for a grid of four
            row(vec![tc("", "a"), tc("", "b"), tc(" gridSpan=\"2\"", "c")]),
            // a plain short row
            row(vec![tc("", "a"), tc("", "b")]),
        );
        let table = table_in_graphic_frame_bag(&bag_with(xml.as_bytes())).expect("parses");
        let spans =
            |r: usize| -> Vec<usize> { table.rows[r].cells.iter().map(|c| c.grid_span).collect() };
        assert_eq!(spans(0), vec![4, 1, 1, 1], "a continued span is kept");
        assert!(table.rows[0].cells[1..].iter().all(|c| c.h_merge));
        assert_eq!(
            spans(1),
            vec![1, 1, 1, 1],
            "a span with nothing to continue it is dropped and the row padded to the grid's four"
        );
        assert_eq!(table.rows[1].cells.len(), 4);
        assert_eq!(table.rows[2].cells.len(), 4, "a short row is padded too");
        // the cells it adds are empty, unfilled and bordered in black on all four edges (1 pt), as PowerPoint draws them
        let pad = &table.rows[2].cells[3];
        assert!(
            pad.paragraphs.is_empty() && pad.direct_fill.is_none() && !pad.h_merge && !pad.v_merge
        );
        for edge in &pad.direct_borders {
            let border = edge.as_ref().expect("a border on every edge");
            assert_eq!(border.width_emu, 12_700);
            assert!(matches!(
                border.color.as_ref().map(|c| &c.base),
                Some(crate::theme::FillColorRef::Srgb(crate::theme::Rgb {
                    r: 0,
                    g: 0,
                    b: 0
                }))
            ));
        }
        assert!(pad.has_direct_border);
        // the cells that were authored keep their own text
        assert_eq!(table.rows[1].cells[2].paragraphs[0].runs[0].text, "c");
    }

    #[test]
    fn table_in_graphic_frame_bag_reads_the_real_fixtures_grid_and_cell_text() {
        let bag = bag_with(&real_fixture_graphic_xml());
        let table = table_in_graphic_frame_bag(&bag).expect("real fixture must parse");
        assert_eq!(table.col_widths_emu, vec![2_052_228, 2_052_228]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].height_emu, 370_840);
        assert_eq!(table.rows[1].height_emu, 370_840);

        let cell_text = |r: usize, c: usize| -> &str {
            table.rows[r].cells[c].paragraphs[0].runs[0].text.as_str()
        };
        assert_eq!(cell_text(0, 0), "Col head 1");
        assert_eq!(cell_text(0, 1), "Col head 2");
        assert_eq!(cell_text(1, 0), "Cell text 1");
        assert_eq!(cell_text(1, 1), "Cell text 2");

        // No `a:rPr@sz` authored anywhere in the real fixture -- every run
        // must resolve `None`, not a fabricated size.
        assert_eq!(table.rows[0].cells[0].paragraphs[0].runs[0].sz_centipt, None);

        // The real fixture's own `a:tblPr firstRow="1" bandRow="1"` plus
        // its `a:tableStyleId` -- lastRow/firstCol/lastCol/bandCol are
        // absent, so all default false.
        assert_eq!(
            table.tbl_pr,
            RawTblPr {
                first_row: true,
                last_row: false,
                first_col: false,
                last_col: false,
                band_row: true,
                band_col: false,
                table_style_id: Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}".to_string()),
                // This real fixture's `a:tblPr` authors no effect list.
                effect_lst: None,
            }
        );

        // Every cell in the real fixture has a bare `<a:tcPr/>` -- no
        // direct fill override authored anywhere.
        for row in &table.rows {
            for cell in &row.cells {
                assert_eq!(cell.direct_fill, None);
            }
        }
    }

    /// **The whole element, angle bracket included.** The span goes to
    /// a reader that parses it as XML, so one missing `<` is the
    /// difference between a shadow and nothing -- and nothing is exactly
    /// what it rendered while this captured `find_tag_start`'s own
    /// name-position instead of the element's.
    /// REQ: SPEC-16 (table drop shadow)
    #[test]
    fn parse_tbl_pr_captures_the_whole_effect_lst_element() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1"><a:effectLst><a:outerShdw dist="127000" dir="2700000" algn="tl"><a:srgbClr val="FF0000"/></a:outerShdw></a:effectLst></a:tblPr><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        let span = table.tbl_pr.effect_lst.as_deref().expect("the effect list");
        assert!(span.starts_with("<a:effectLst>"), "{span}");
        assert!(span.ends_with("</a:effectLst>"), "{span}");
        assert!(span.contains(r#"dist="127000""#), "{span}");
        assert!(span.contains(r#"val="FF0000""#), "{span}");
        // The flags beside it still read, so capturing the span did not
        // disturb the attribute scan that shares `a:tblPr`'s own range.
        assert!(table.tbl_pr.first_row);
        assert!(!table.tbl_pr.band_row);
    }

    /// A table with no effect list of its own contributes no span, and
    /// therefore no shadow -- absent, never a fabricated default.
    #[test]
    fn parse_tbl_pr_has_no_effect_lst_when_the_table_authors_none() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr bandRow="1"/><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.tbl_pr.effect_lst, None);
        assert_eq!(RawTblPr::default().effect_lst, None);
    }

    #[test]
    fn parse_tbl_pr_defaults_every_flag_false_when_tbl_pr_is_absent() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.tbl_pr, RawTblPr::default());
        assert_eq!(table.tbl_pr.table_style_id, None);
    }

    #[test]
    fn parse_tbl_pr_reads_every_flag_and_an_absent_table_style_id_separately() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" lastRow="1" firstCol="1" lastCol="1" bandRow="0" bandCol="1"/><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(
            table.tbl_pr,
            RawTblPr {
                first_row: true,
                last_row: true,
                first_col: true,
                last_col: true,
                band_row: false,
                band_col: true,
                table_style_id: None,
                effect_lst: None,
            }
        );
    }

    // ------------------------------------------------------ direct cell fill

    #[test]
    fn tc_pr_anchor_reads_the_cells_own_vertical_anchor() {
        let tc = |a: &str| format!(r#"<a:tr h="1"><a:tc><a:txBody><a:p/></a:txBody><a:tcPr {a}/></a:tc></a:tr>"#);
        assert_eq!(parse_cells(&tc(r#"anchor="b""#))[0].anchor, AnchorKind::Bottom);
        assert_eq!(parse_cells(&tc(r#"anchor="ctr""#))[0].anchor, AnchorKind::Center);
        assert_eq!(parse_cells(&tc(r#"anchor="t""#))[0].anchor, AnchorKind::Top);
        assert_eq!(parse_cells(&tc(r#"marL="0""#))[0].anchor, AnchorKind::Top);
        assert_eq!(parse_cells(&tc(r#"anchor="sideways""#))[0].anchor, AnchorKind::Top);
    }

    #[test]
    fn p_pr_align_reads_the_paragraphs_own_attribute() {
        assert_eq!(
            p_pr_align(r#"<a:p><a:pPr algn="ctr" fontAlgn="b"/><a:r><a:t>1</a:t></a:r></a:p>"#),
            Some(AlignKind::Center)
        );
        for (v, want) in [
            ("l", AlignKind::Left),
            ("ctr", AlignKind::Center),
            ("r", AlignKind::Right),
            ("just", AlignKind::Justify),
            ("justLow", AlignKind::JustifyLow),
            ("dist", AlignKind::Distribute),
            ("thaiDist", AlignKind::ThaiDistribute),
        ] {
            let p = format!(r#"<a:p><a:pPr algn="{v}"/></a:p>"#);
            assert_eq!(p_pr_align(&p), Some(want), "{v}");
        }
    }

    #[test]
    fn p_pr_align_is_none_without_a_ppr_without_the_attribute_and_on_a_bad_value() {
        assert_eq!(p_pr_align("<a:p><a:r><a:t>x</a:t></a:r></a:p>"), None);
        assert_eq!(p_pr_align(r#"<a:p><a:pPr marL="100"/></a:p>"#), None);
        assert_eq!(p_pr_align(r#"<a:p><a:pPr algn="sideways"/></a:p>"#), None);
    }

    /// The false positive this reader is written against: `a:ln@algn` is
    /// `ST_PenAlignment` (which side of a boundary a stroke straddles), a
    /// completely different attribute that happens to share the name and
    /// the `ctr` token. Slide 23 of
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` carries
    /// 1,234 `algn="ctr"` strings and only some of them are paragraph
    /// alignments -- a search over the paragraph's own span would centre
    /// a paragraph because a run underneath it has an outlined glyph.
    #[test]
    fn p_pr_align_does_not_read_a_pen_alignment_from_a_run_underneath_it() {
        let p = r#"<a:p><a:pPr marL="0"/><a:r><a:rPr lang="en-US"><a:ln w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></a:rPr><a:t>1</a:t></a:r></a:p>"#;
        assert_eq!(p_pr_align(p), None);
    }

    /// End to end through the real cell reader, on the shape of `a:tc`
    /// that deck authors 261 times: the paragraph is centred, and the
    /// cell's own `a:lnL ... algn="ctr"` border is not mistaken for it.
    #[test]
    fn parse_txbody_paragraphs_carries_the_cells_own_centred_alignment() {
        let tc = r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn="ctr" fontAlgn="b"/><a:r><a:rPr lang="en-US" sz="1200"/><a:t>1</a:t></a:r></a:p></a:txBody><a:tcPr marL="6817" marR="6817" marT="6817" marB="0" anchor="b"><a:lnL w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:lnL></a:tcPr></a:tc>"#;
        let paras = parse_txbody_paragraphs(tc);
        assert_eq!(paras.len(), 1);
        assert_eq!(paras[0].align, Some(AlignKind::Center));
    }

    #[test]
    fn parse_txbody_paragraphs_leaves_an_unaligned_cell_with_no_opinion() {
        let tc = r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>x</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#;
        assert_eq!(parse_txbody_paragraphs(tc)[0].align, None);
    }

    #[test]
    fn tc_pr_direct_fill_reads_a_solid_scheme_color_override() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody><a:tcPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(
            table.rows[0].cells[0].direct_fill,
            Some(DirectFill::Solid(crate::theme::FillRef {
                base: crate::theme::FillColorRef::Scheme("accent2".to_string()),
                transforms: Vec::new(),
            }))
        );
    }

    #[test]
    fn tc_pr_direct_fill_reads_an_explicit_no_fill() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody><a:tcPr><a:noFill/></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells[0].direct_fill, Some(DirectFill::NoFill));
    }

    #[test]
    fn tc_pr_direct_fill_none_when_tc_pr_is_self_closing() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells[0].direct_fill, None);
    }

    #[test]
    fn tc_pr_direct_fill_none_when_tc_pr_is_absent_entirely() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells[0].direct_fill, None);
    }

    /// The regression this module's own doc comment on
    /// [`tc_pr_direct_fill`] exists to prevent: a border side's own nested
    /// line-color `a:solidFill` (inside `a:lnL`) must never be mistaken
    /// for the cell's own fill -- this cell has NO direct fill of its own
    /// at all, only a left-border line color, so `direct_fill` must
    /// resolve `None`, not the border's blue.
    #[test]
    fn tc_pr_direct_fill_does_not_false_positive_on_a_border_sides_own_solid_fill() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody><a:tcPr><a:lnL w="12700"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:lnL></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells[0].direct_fill, None);
    }

    /// The same false-positive guard, but with a *real* direct fill
    /// authored AFTER the border side that carries its own nested
    /// `solidFill` -- proving the walk correctly skips past `a:lnL`'s
    /// entire span (including its own nested color) to find the cell's
    /// real fill choice afterward, not the border's.
    #[test]
    fn tc_pr_direct_fill_finds_the_real_fill_after_a_border_sides_own_solid_fill() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody><a:tcPr><a:lnL w="12700"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:lnL><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(
            table.rows[0].cells[0].direct_fill,
            Some(DirectFill::Solid(crate::theme::FillRef {
                base: crate::theme::FillColorRef::Srgb(crate::theme::Rgb {
                    r: 0xFF,
                    g: 0x00,
                    b: 0x00
                }),
                transforms: Vec::new(),
            }))
        );
    }

    #[test]
    fn table_in_graphic_frame_bag_none_without_a_graphic_entry() {
        let bag = UnknownBag::new();
        assert_eq!(table_in_graphic_frame_bag(&bag), None);
    }

    /// `table_in_graphic_frame_bag` never re-checks `a:graphicData@uri`
    /// itself (the module's own doc comment: "callers are expected to
    /// already know... this function itself never re-checks that URI") —
    /// what actually makes a non-table `a:graphic` (e.g. a chart) resolve
    /// to `None` here is simply the *absence* of any `a:tbl` element to
    /// find, proven directly rather than only asserted in prose.
    #[test]
    fn table_in_graphic_frame_bag_none_without_a_tbl_element() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="urn:x" r:id="rId1"/></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        assert_eq!(table_in_graphic_frame_bag(&bag), None);
    }

    #[test]
    fn table_in_graphic_frame_bag_none_when_tblgrid_has_no_gridcols() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid/></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        assert_eq!(table_in_graphic_frame_bag(&bag), None);
    }

    #[test]
    fn table_in_graphic_frame_bag_reads_a_run_with_an_authored_sz() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:rPr lang="en-US" sz="2400" b="1"/><a:t>Big</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        let run = &table.rows[0].cells[0].paragraphs[0].runs[0];
        assert_eq!(run.text, "Big");
        assert_eq!(run.sz_centipt, Some(2400));
    }

    #[test]
    fn table_in_graphic_frame_bag_decodes_entity_references_in_cell_text() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>R&amp;D &lt;lab&gt;</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells[0].paragraphs[0].runs[0].text, "R&D <lab>");
    }

    #[test]
    fn table_in_graphic_frame_bag_gives_an_empty_cell_zero_paragraphs() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Left</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells.len(), 2);
        assert!(table.rows[0].cells[1].paragraphs.is_empty());
    }

    #[test]
    fn table_in_graphic_frame_bag_reads_multiple_rows_and_columns_at_their_own_position() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="10"/><a:gridCol w="20"/><a:gridCol w="30"/></a:tblGrid><a:tr h="1"><a:tc><a:txBody><a:p><a:r><a:t>A1</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>B1</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>C1</a:t></a:r></a:p></a:txBody></a:tc></a:tr><a:tr h="2"><a:tc><a:txBody><a:p><a:r><a:t>A2</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>B2</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>C2</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.col_widths_emu, vec![10, 20, 30]);
        assert_eq!(table.rows.len(), 2);
        let text_at = |r: usize, c: usize| table.rows[r].cells[c].paragraphs[0].runs[0].text.clone();
        assert_eq!(text_at(0, 0), "A1");
        assert_eq!(text_at(0, 1), "B1");
        assert_eq!(text_at(0, 2), "C1");
        assert_eq!(text_at(1, 0), "A2");
        assert_eq!(text_at(1, 1), "B2");
        assert_eq!(text_at(1, 2), "C2");
    }
}
