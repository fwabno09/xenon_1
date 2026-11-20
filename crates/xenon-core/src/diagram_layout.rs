//! Lay out a SmartArt diagram whose drawing part carries no geometry.
//!
//! [`crate::diagram`] paints a diagram by reading `ppt/diagrams/drawingN.xml`
//! — the `dsp:sp` list PowerPoint writes as a *pre-rendered* copy of the
//! laid-out diagram, each shape already carrying its own `a:xfrm`. That is
//! the whole reason this engine can paint SmartArt at all without owning a
//! layout engine.
//!
//! Some files carry that part as an **empty shell**: a `dsp:spTree` with a
//! `dsp:nvGrpSpPr` and nothing else — 436 bytes, zero `dsp:sp`, zero
//! `a:xfrm`. `Test_Examples/pptx/lo_sd_table-list.pptx` is one, and it was
//! the corpus's single worst fixture at `blur_abs` 47.6 / coverage 0.00%:
//! PowerPoint draws a four-band diagram, this engine drew nothing at all.
//! The presence of the part is not the presence of geometry, and the
//! fallback chain [`crate::diagram`] documents (drawing part absent ->
//! unpainted) treats "present but empty" the same way.
//!
//! **What makes this tractable without a layout engine**: `data1.xml`
//! already contains the fully-resolved *presentation* tree. PowerPoint
//! writes one `dgm:pt type="pres"` per shape it will draw, carrying that
//! shape's `presName` (its layout node), its `presStyleLbl` (its style
//! label) and its `presStyleIdx`/`presStyleCnt`; `dgm:cxn type="presParOf"`
//! gives the parent/child structure and ordering, and `dgm:cxn
//! type="presOf"` maps each presentation node back to the data point whose
//! text it shows. So none of `layout1.xml`'s `dgm:forEach`/`dgm:presOf`
//! axis machinery — the genuinely engine-shaped half of SmartArt — has to
//! be evaluated. The tree, the names, the style labels and the text are
//! given. **Only the boxes are missing.**
//!
//! This module computes those boxes, for a named list of layouts, from
//! `layout1.xml`'s own `dgm:constrLst`, and resolves each shape's colors
//! from `colors1.xml` + `quickStyle1.xml`.
//!
//! # Deliberately a named list of layouts
//!
//! [`SUPPORTED_LAYOUT_URIS`] gates everything here. A diagram whose
//! `dgm:layoutDef@uniqueId` is not on it resolves **nothing** and the
//! frame stays unpainted, exactly as before this module existed.
//!
//! That gate is on each layout's own identity, not on the set of
//! algorithm names it uses, and the difference matters. Every diagram in
//! this corpus that reaches this module uses only `composite`/`lin`/
//! `tx`/`sp` — the same four algorithms `hList3` uses — and yet each of
//! the four supported layouts needed something the previous ones did not:
//! `list1` a negative gap, a `hideGeom` spacer and a `zOrderOff`;
//! `hList1` a bound against a node's own width, references between
//! siblings, a shrink-wrapping container and a colour cycle;
//! `BracketList+Icon` `op="gte"` floors between siblings, a text-driven
//! height and a brace with no `PathKind` of its own. `orgChart1` needs
//! the whole `hierRoot`/`hierChild`/`conn` family on top. Accepting a
//! layout on an algorithm-name match would put its shapes in confidently
//! wrong places. A blank frame is an obvious failure; a wrong diagram
//! looks authoritative, so the gate refuses by default and
//! `real_world_lo_sd_smartart_org_chart2_is_refused_rather_than_laid_out_wrongly`
//! pins that refusal on a real file — an `orgChart1` deck that must keep
//! painting nothing at all.
//!
//! # How the numbers here were established
//!
//! Every constant this module carries is measured against geometry
//! **PowerPoint itself wrote**: opening a fixture in PowerPoint and
//! re-saving it materialises `ppt/diagrams/drawing1.xml` with a `dsp:sp`
//! per shape, each carrying the `a:xfrm`, the `a:bodyPr` insets, the
//! resolved `sz` and the bullet PowerPoint chose. Probe variants (a
//! `fact` doubled, the frame width halved, a node's own width halved, a
//! reference retargeted) then separate a mechanism from a coincidence.
//! None of it comes from this engine's own output.
//!
//! # The two conversions a diagram size goes through
//!
//! A `primFontSz` is a font size in points, and a layout definition
//! spends it in two different places at two different rates. Both are
//! measured, and the pair is what makes the four layouts land together:
//!
//!   - **As a length** (`dgm:constr type="w"/"h" refType="primFontSz"`),
//!     one point is [`EMU_PER_PRIM_FONT_SZ_POINT`] = 36000 EMU, one
//!     millimetre.
//!   - **As a margin** (`type="lMarg"/"rMarg"/"tMarg"/"bMarg"`), one
//!     point is the ordinary [`EMU_PER_POINT`] = 12700.
//!
//! And the same pair, in the other direction, is what a *margin* whose
//! reference is a `w`/`h` resolves through: `lo_sd_smartart-linear-rule-
//! vert`'s `lMarg refType="w" fact="0.075"` against an 8229600-EMU frame
//! comes back as `lIns="217742"`, which is neither `0.075 * 8229600` nor
//! `0.075` of the node's own width — it is
//! `0.075 * (8229600 / 36000) * 12700` to the EMU. Halving the frame
//! halves it; halving the node's own width does not touch it; doubling
//! the `fact` doubles it. See [`margin_emu`].
//!
//! # Disclosed gap: text size
//!
//! `hList3` sizes text through `dgm:constr type="primFontSz"` (65pt there)
//! plus a `dgm:rule type="primFontSz" val="5"` that lets PowerPoint shrink
//! the run until it fits its box — real autofit, resolved iteratively
//! against the box's own margins. This module implements the *constraint*
//! half of that ([`fit_font_size_centipt`]) and not the metric half: it
//! never measures a glyph, so a run too *wide* for its box is not shrunk
//! (PowerPoint drops 65pt to 19pt for a ten-digit label).
//!
//! `list1` and `hList1` sidestep the question: their runs author an
//! explicit `a:rPr@sz` under `dgm:prSet@custT="1"`, and an authored size
//! already wins over anything the layout's constraints would choose.
//!
//! # Disclosed gap: a preset's own text rectangle
//!
//! A text box here is the shape's own box plus the layout's margins.
//! PowerPoint additionally insets text by whatever the *preset* declares
//! as its text rectangle: for `list1`'s `roundRect` its re-materialised
//! `dsp:txXfrm` is 53319 EMU (5.6 device px) inside the shape on all four
//! sides. That is a property of the preset table, not of this module, and
//! is left unmodelled rather than compensated for here.
//!
//! # Disclosed gap: colours these boxes are filled with
//!
//! Two things about `hList1`'s render are outside this module and are
//! left alone rather than compensated for here, both measured:
//!
//!   - Its bodies' `a:tint` + `a:alpha` fill comes out 9 levels lighter
//!     than PowerPoint's (234,213,213 against 225,204,204 on the first
//!     column). That is the shared colour-transform chain every fill in
//!     this engine goes through, not this layout, and LibreOffice misses
//!     the same value in the same direction (232,208,207).
//!   - PowerPoint draws a soft drop shadow down the right and bottom of
//!     every column — `dgm:scene3d`/`dgm:sp3d`, which nothing here reads.
//!     It is worth 21.5% of that fixture's remaining pixel error.

use xenon_layout::color::{apply_color_transforms, ColorTransformOp, ResolvedColor};
use xenon_raster::scene::{CustomPath, PathKind};
use xenon_xml::rawtree::{RawKind, RawTree};

use xenon_model::tree::{AlignKind, AnchorKind};

use crate::diagram::{
    direct_child_by_local, element_attr_utf8, find_first_by_local_name, local_tag,
    outer_shadow_in_diagram_sp_pr, read_txbody_paragraphs, DiagramBullet, DiagramParagraph,
    DiagramRun, ResolvedDiagramShape,
};
use crate::fonts::CARLITO_REGULAR;
use crate::text::{win_ascent_descent_ratios_pct1000, TextInsets};
use crate::theme::{
    color_ref_in, line_style_slot_width, resolve_scheme_color_name, ClrMap, ColorScheme,
    FillColorRef,
};

/// Every `dgm:layoutDef@uniqueId` this module is verified against, each
/// against PowerPoint's own COM export **and** its own re-materialised
/// drawing part for a real file in `Test_Examples`.
///
/// Every other layout is refused; see the module doc comment for why the
/// gate is on these URIs rather than on the algorithm names they use.
pub(crate) const SUPPORTED_LAYOUT_URIS: &[&str] = &[
    // Office "Table List", authored by
    // `Test_Examples/pptx/lo_sd_table-list.pptx`.
    "urn:microsoft.com/office/officeart/2005/8/layout/hList3",
    // Office "Vertical Box List", authored by
    // `Test_Examples/pptx/lo_sd_smartart-linear-rule-vert.pptx`.
    "urn:microsoft.com/office/officeart/2005/8/layout/list1",
    // Office "Horizontal Bullet List", authored by
    // `Test_Examples/pptx/lo_sd_fill-color-list.pptx` -- which ships no
    // `ppt/diagrams/drawing1.xml` at all, not even an empty shell.
    "urn:microsoft.com/office/officeart/2005/8/layout/hList1",
    // Office "Vertical Bracket List", authored by
    // `Test_Examples/pptx/lo_sd_vertical-bracket-list.pptx`.
    "urn:diagrams.loki3.com/BracketList+Icon",
    // Office "Organization Chart", authored by
    // `Test_Examples/pptx/lo_sd_smartart-org-chart2.pptx` -- which, like
    // `hList1`, ships no `ppt/diagrams/drawing1.xml` at all, so this is
    // the only thing between that slide and a blank page.
    "urn:microsoft.com/office/officeart/2005/8/layout/orgChart1",
];

/// EMU per point of `primFontSz` when a **length** constraint
/// (`dgm:constr type="w"/"h" refType="primFontSz"`) resolves its
/// reference.
///
/// **Not `12700`** — a font size used as a length does *not* convert at
/// the ordinary 12700-EMU-per-point rate. Measured, not assumed, on two
/// independent fixtures:
///
///   - Five PowerPoint round-trips of `lo_sd_vertical-bracket-list.pptx`
///     (its drawing part re-materialised by PowerPoint itself) with the
///     layout's own `primFontSz` driven to 19, 40, 53, 65 and 73 points
///     all land `parTx`'s height on `0.55 * size * 36000` **to the EMU**
///     (376200, 792000, 1049400, 1287000, 1445400), and a sixth
///     round-trip with the `fact` changed from `0.55` to `1.1` doubles
///     `desTx` to exactly `1.1 * 65 * 36000` = 2574000.
///   - `lo_sd_smartart-linear-rule-vert.pptx`'s re-materialised
///     `childText` band is 932400 EMU high against a `h = 0.7 *
///     primFontSz` constraint, i.e. exactly `0.7 * 37 * 36000` — and 37
///     is the whole-unit `primFontSz` [`solve_font_emu`] independently
///     derives for that file.
///
/// 36000 EMU is one millimetre, i.e. PowerPoint resolves a length from a
/// font size at one millimetre per point. That reading is offered as a
/// mnemonic for the constant; what is *verified* is the arithmetic above.
const EMU_PER_PRIM_FONT_SZ_POINT: f64 = 36_000.0;

/// EMU per point, the ordinary conversion — what a `dgm:constr type=
/// "tMarg"/"bMarg"/"lMarg"/"rMarg"` uses. Confirmed against the same
/// PowerPoint round-trips: at 65pt `lo_sd_vertical-bracket-list`'s
/// `0.3 * primFontSz` margins come back as `lIns="247650"`, exactly
/// `0.3 * 65 * 12700`, and `lo_sd_table-list`'s roof at its resolved 56pt
/// comes back `lIns="213360"` = `0.3 * 56 * 12700`.
const EMU_PER_POINT: f64 = 12_700.0;

/// The `lMarg`/`rMarg` a diagram text node gets when its layout
/// definition declares none, as a factor of the size its text is drawn
/// at.
///
/// Measured the same way as [`EMU_PER_PRIM_FONT_SZ_POINT`], and on three
/// independent nodes: `BracketList+Icon`'s `parTx` declares no
/// `lMarg`/`rMarg` and PowerPoint returns `lIns = rIns = 7112 * size_pt`
/// at every one of five probed sizes (135128, 284480, 376936, 462280,
/// 519176 — exact integers, no rounding); deleting `desTx`'s own explicit
/// `0.3` margins makes *it* return the identical 462280 at 65pt; and
/// `hList1`'s `parTx`, whose runs author 18pt, comes back `lIns="128016"`
/// = `0.56 * 18 * 12700` exactly. `7112 / 12700` is `0.56` exactly.
/// Adding an explicit `lMarg fact="0.1"` to `parTx` returns
/// `82550 = 0.1 * 65 * 12700`, so a declared margin still wins.
///
/// It is a measured default, not a documented one: no ECMA text is
/// claimed for it. It never fires for `hList3`, whose every text node
/// declares all four margins.
const DEFAULT_TX_SIDE_MARGIN_FACT: f64 = 0.56;

/// The bullet mark PowerPoint's own diagram engine puts on a bulleted
/// SmartArt paragraph: U+2022 BULLET, in the run's own face.
///
/// **Read off PowerPoint's own output, and specifically NOT inherited
/// from the deck**: the re-materialised drawing part for
/// `lo_sd_vertical-bracket-list` carries `<a:buChar char="•"/>` with no
/// `a:buFont` beside it, while that deck's own `slideMaster1.xml`
/// authors U+2013 EN DASH in Arial for its level-2 body style. Editing
/// the master's `a:lvl2pPr` changes neither the mark nor the indent, so
/// the master text styles are not the source and this is the diagram
/// engine's own default.
const DIAGRAM_BULLET_CHAR: char = '\u{2022}';

/// The quantum PowerPoint snaps a bulleted diagram paragraph's `marL`
/// to: 57150 EMU, one sixteenth of an inch.
const BULLET_INDENT_QUANTUM_EMU: f64 = 57_150.0;

/// The largest `marL` PowerPoint will use, 285750 EMU (5/16 inch).
/// Every resolved size at or above 28pt saturates here — which is every
/// size the verified layouts actually reach.
const BULLET_INDENT_CAP_EMU: i64 = 285_750;

/// `marL` as a factor of the resolved size, before quantisation.
///
/// Fitted to fifteen PowerPoint round-trips of
/// `lo_sd_vertical-bracket-list` at resolved sizes 10/12/14/16/18/19/20/
/// 22/25/28/30/45/53/65/73 pt, whose `marL` values come back as exact
/// multiples of [`BULLET_INDENT_QUANTUM_EMU`]:
///
/// ```text
///   sz   10  12  14  16  18  19  20  22  25  28  30  45  53  65  73
///   marL  1q  2q  2q  3q  3q  3q  4q  4q  4q  5q  5q  5q  5q  5q  5q
/// ```
///
/// `round(0.8 * size / q)` reproduces **fourteen of the fifteen**. The
/// one it misses is 10pt, where PowerPoint uses 1q and this gives 2q;
/// no single factor can fit both that point and 20pt's 4q under any
/// rounding, so something else changes below about 12pt and is left
/// unmodelled rather than papered over. A 10pt diagram label is 13
/// device px tall; every size this module's layouts reach saturates at
/// the cap regardless.
const BULLET_INDENT_FACT: f64 = 0.8;

/// **One `primFontSz` unit as a length**, i.e.
/// [`EMU_PER_PRIM_FONT_SZ_POINT`] under the name [`solve_font_emu`] and
/// the `Size::Font` arithmetic use for it. One constant, two readings:
/// the solver carries `primFontSz` around already multiplied out into
/// EMU, so it never has to know which of the two conversions applies.
const FONT_UNIT_EMU: f64 = EMU_PER_PRIM_FONT_SZ_POINT;

/// A box in frame-relative EMU: `(x, y, w, h)`.
type Box4 = (i64, i64, i64, i64);

/// One `dgm:pt type="pres"` — a shape PowerPoint intends to draw, with
/// everything about it except its geometry.
#[derive(Debug, Clone)]
struct PresNode {
    /// `@modelId`, the id `presParOf`/`presOf` connections reference.
    model_id: String,
    /// `dgm:prSet@presName` — the `dgm:layoutNode@name` this shape came
    /// from, and the join key against `layout1.xml`.
    pres_name: String,
    /// `dgm:prSet@presStyleLbl` — the `dgm:styleLbl` name to look up in
    /// both `colors1.xml` and `quickStyle1.xml`. `None` for a pure
    /// container node (`presStyleCnt="0"`, e.g. `composite`/`pillars`),
    /// which paints nothing itself.
    style_lbl: Option<String>,
    /// `dgm:prSet@presStyleIdx` — this shape's position in its style
    /// label's own colour cycle, `0` when absent. `hList1`'s three columns
    /// carry 0, 1 and 2 against a five-entry list, and that is the whole
    /// reason PowerPoint draws them red, green and purple rather than
    /// three of the same colour.
    style_idx: usize,
    /// Child `presParOf` targets, already sorted by the connection's own
    /// `@srcOrd` so document order is layout order.
    children: Vec<usize>,
    /// The text this shape shows, resolved through `presOf` to a data
    /// point's own `dgm:t`. Empty for a shape that shows none.
    paragraphs: Vec<DiagramParagraph>,
    /// This shape's own `dgm:spPr/a:effectLst`, raw bytes, unresolved
    /// ([`ResolvedDiagramShape::shadow`] is where it lands).
    ///
    /// **Where a diagram's stored formatting actually lives is split, and
    /// both halves are real on one fixture.** `lo_sd_fill-color-list.pptx`
    /// carries the identical `a:outerShdw` six times in `data1.xml`: once
    /// on each of the three `desTx` **presentation** points, which are
    /// pres-only shapes presenting no data point and so can store
    /// formatting nowhere else; and once on each of the three **data**
    /// points `A`/`B`/`C`, whose `parTx` header band is a presentation
    /// point that carries no `dgm:spPr` of its own. PowerPoint's export
    /// draws a shadow on all six bands, so reading only one of the two
    /// sites would leave half of them flat. This field therefore takes
    /// the pres point's own `dgm:spPr` when it has one and otherwise the
    /// `presOf`-linked data point's — the same precedence direction
    /// (nearest authoring wins) every other property in this engine uses,
    /// and the same `presOf` link [`Self::paragraphs`] already rides for
    /// text.
    effect_lst: Option<Vec<u8>>,
}

/// One `dgm:constr` narrowed to the forms the supported layouts use: a
/// size or an edge offset, expressed against one of the parent's own two
/// dimensions, against the node's own other dimension, against a
/// sibling, or against the diagram's own resolved `primFontSz`.
#[derive(Debug, Clone, PartialEq)]
struct Constr {
    /// `@type` — `w`/`h`/`t`/`l`.
    kind: ConstrKind,
    /// What `@fact` multiplies.
    size: Size,
    /// `@op`. `None` (and `equ`, which is an equality and so an
    /// assignment) sets the value; `lte`/`gte` bound one already set.
    op: Option<Op>,
}

/// `dgm:constr@op`, narrowed to the two forms that bound rather than set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// `lte` — an upper bound.
    Lte,
    /// `gte` — a lower bound.
    Gte,
}

/// The right-hand side of one size/offset constraint.
#[derive(Debug, Clone, PartialEq)]
enum Size {
    /// `@refType="w"`/`"h"` on a constraint an ANCESTOR declares — `fact`
    /// times one of the parent box's own two dimensions.
    Frac { dim: RefDim, fact: f64 },
    /// `@refType="w"`/`"h"` on a constraint the node declares about
    /// ITSELF — `fact` times its own other dimension. `hList1`'s `parTx`
    /// header band is `h <= 0.4 * w`, and that bound is what actually
    /// sets its height: PowerPoint's re-materialised geometry for
    /// `lo_sd_fill-color-list.pptx` puts it at exactly `0.4 * 2014291` =
    /// 805716 EMU against that column's own width, and halving the
    /// frame's width in a rewritten copy halves it.
    SelfFrac { dim: RefDim, fact: f64 },
    /// `@refFor="ch" @refForName="X"` — `fact` times sibling `X`'s own
    /// resolved size or offset. `hList1` uses it twice: its inter-column
    /// `space` is `0.14 * w(composite)`, and its body band's top edge is
    /// `h(parTx)`, i.e. it starts exactly where the header ends.
    /// `BracketList+Icon` uses it three times, all as `op="gte"` floors.
    Sibling {
        of: String,
        kind: ConstrKind,
        fact: f64,
    },
    /// `@refType="primFontSz"` — `fact` times the diagram's resolved
    /// `primFontSz`, carried in EMU. **This is the one free variable in
    /// a layout definition**: every length that references it scales
    /// together, and a `dgm:rule type="primFontSz"` is what lets the
    /// engine choose the value. See [`solve_font_emu`].
    Font { fact: f64 },
    /// `@val="INF"` — unbounded, i.e. "as big as this node's own content
    /// needs". `list1` declares it for `parentLin`, the row that holds
    /// one rounded rectangle; see [`content_extent`].
    Inf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstrKind {
    Width,
    Height,
    Top,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefDim {
    Width,
    Height,
}

/// The axis a `lin` node stacks its children along, from its own
/// `dgm:param type="linDir"`.
///
/// Only the forward directions are modelled; a `fromR`/`fromB` node
/// refuses the whole diagram rather than stacking backwards by
/// guesswork. No supported layout reaches one: each wraps its direction
/// choice in a `dgm:choose` whose `norm` (left-to-right) branch is the
/// forward one, and [`layout_alg`]'s first-match search takes that
/// branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// `linDir="fromL"`, and ECMA's own default.
    Horizontal,
    /// `linDir="fromT"`.
    Vertical,
}

impl Axis {
    /// The cross axis.
    fn other(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }

    /// The `dgm:constr@type` that measures a node along this axis.
    fn size_kind(self) -> ConstrKind {
        match self {
            Self::Horizontal => ConstrKind::Width,
            Self::Vertical => ConstrKind::Height,
        }
    }
}

/// The layout algorithms this module implements. Anything else makes
/// [`layout_alg`] return `None`, which refuses the whole diagram rather
/// than guessing at one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alg {
    /// `composite` — children are placed independently, each by its own
    /// `t`/`l`/`w`/`h` constraints against this node's box.
    Composite,
    /// `lin` — children are laid end to end along one axis, which
    /// `dgm:param type="linDir"` names. See [`layout_linear`].
    Linear(Axis),
    /// `tx` — a leaf that shows text. No children to place.
    Text,
    /// `sp` — a leaf that is pure shape/space. No children, no text.
    Space,
    /// `hierRoot` — one org-chart node: its own box stacked above the
    /// container holding its children. See [`org_measure`].
    HierRoot,
    /// `hierChild` — the container holding one node's children, which it
    /// either spreads side by side or hangs in a column. See
    /// [`org_measure`].
    HierChild,
    /// `conn` — the line from a parent to a child. Placed with a zero
    /// box, so it occupies nothing and paints nothing: this slice does
    /// the org chart's BOXES, and a connector drawn from a layout this
    /// engine has only just learned to place would be a guess on top of
    /// a guess. Stated here rather than left to be inferred from a
    /// missing arm.
    Conn,
}

/// One placed presentation node: its index, its own box, and the box of
/// the parent it was placed in.
///
/// The parent's box rides along because a *margin* constraint expressed
/// as `refType="w"`/`"h"` is a fraction of the declaring ancestor's
/// dimension rather than of the node's own — `lo_sd_smartart-linear-rule-
/// vert`'s `lMarg refType="w" fact="0.075"` is unchanged when the node's
/// own width is halved and halved when the frame's is (see
/// [`margin_emu`]), so the node's box alone cannot resolve it.
type Placed = (usize, Box4, Box4);

/// Everything this module needs out of the four diagram parts, resolved
/// into one shape per drawable presentation node.
///
/// `frame_ext_emu` is the `p:graphicFrame`'s own `a:ext` — the box the
/// root node fills, and the thing every `refType="w"`/`"h"` fraction
/// below is ultimately a fraction of. Returned boxes are
/// **frame-relative**, the same convention
/// [`ResolvedDiagramShape::off_emu`] already documents for the drawing
/// part's own `a:xfrm`, so the caller anchors them identically.
///
/// Returns an empty vector — never a partial or approximated diagram —
/// when the layout is not on [`SUPPORTED_LAYOUT_URIS`], when any node uses an
/// algorithm or constraint this module does not implement, or when the
/// data part carries no presentation tree at all.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize_diagram_shapes(
    data_tree: &RawTree,
    layout_tree: &RawTree,
    colors_tree: &RawTree,
    quick_style_tree: &RawTree,
    frame_ext_emu: (i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    theme_tree: Option<&RawTree>,
) -> Vec<ResolvedDiagramShape> {
    // The gate. Checked before anything else is read, so an unsupported
    // diagram costs one attribute lookup and produces nothing.
    let Some(layout_def) = find_first_by_local_name(layout_tree, layout_tree.root_index(), b"layoutDef")
    else {
        return Vec::new();
    };
    let uri = element_attr_utf8(layout_tree, layout_def, b"uniqueId");
    if !uri
        .as_deref()
        .is_some_and(|u| SUPPORTED_LAYOUT_URIS.contains(&u))
    {
        return Vec::new();
    }

    let (nodes, root) = match read_pres_tree(data_tree, layout_tree, clr_map, scheme) {
        Some(v) => v,
        None => return Vec::new(),
    };

    // The root presentation node fills the frame exactly: `hList3`'s own
    // `composite` layout node declares no `w`/`h` of its own, and ECMA's
    // default for a root is the whole extent it was given.
    let frame = (0, 0, frame_ext_emu.0, frame_ext_emu.1);
    let mut placed: Vec<Placed> = Vec::new();
    if !layout_children(
        layout_tree,
        &nodes,
        root,
        frame,
        frame,
        // **`primFontSz` starts at whatever the layout declares, and is
        // resolved once for the whole diagram.** A `lin` whose own stack
        // overflows shrinks it ([`solve_font_emu`]) and passes the reduced
        // value down; nothing ever raises it. Seeding it here rather than
        // at the first `lin` that happens to reference it is what lets
        // `hList1` work at all: that layout's only font-relative lengths
        // are the two band heights INSIDE each column, and the `lin` above
        // them distributes widths, which reference no font size.
        geometry_prim_font_sz_emu(layout_tree),
        &mut placed,
    ) {
        return Vec::new(); // an unimplemented alg/constraint anywhere refuses everything
    }

    // `dgm:shape@zOrderOff` is a *relative* z offset, so a stable sort on
    // it preserves tree order within one offset and only moves the shapes
    // that ask to move. `list1` gives `childText` `zOrderOff="-2"`, and
    // that is load-bearing rather than cosmetic: its `conFgAcc1` fill is
    // `lt1` (opaque white at 90% alpha) and its box overlaps the lower
    // half of the `roundRect` above it, so painting it in tree order
    // erases half of every rounded rectangle on the slide. PowerPoint's
    // own re-materialised drawing part for that fixture emits the three
    // `childText` bands ahead of the three `roundRect`s, which is the
    // same order this produces.
    placed.sort_by_key(|&(idx, _, _)| shape_z_order_off(layout_tree, &nodes[idx].pres_name));

    let mut out = Vec::new();
    for (idx, r#box, parent_box) in placed {
        let node = &nodes[idx];
        // A container (`presStyleCnt="0"`, no `presStyleLbl`) exists only
        // to position its children; it has no shape of its own. Skipping
        // it is what keeps `composite`/`pillars` from painting two
        // invisible full-frame rectangles over everything.
        let Some(lbl) = node.style_lbl.as_deref() else {
            continue;
        };
        // `dgm:shape@hideGeom="1"` is ECMA's "this node positions
        // something but draws nothing". `list1` sets it on
        // `parentLeftMargin`, the 5%-wide spacer that pushes each rounded
        // rectangle right — and that node carries `presStyleLbl="node1"`,
        // the *same* label as the rectangle itself, so honoring the flag
        // is what keeps three accent1 slabs off the left margin where
        // PowerPoint's own export is white.
        if shape_hide_geom(layout_tree, &node.pres_name) {
            continue;
        }
        // The shape this layout node declares. **Read, not assumed** —
        // and a preset with no path in this engine paints NOTHING rather
        // than falling back to a rectangle: a 32x147px outlined
        // rectangle where PowerPoint draws a brace is exactly the
        // confidently-wrong output this module's gate exists to prevent.
        // Such a node still takes part in the layout, so its siblings
        // land where they belong; only its ink is withheld.
        let Some((kind, custom_path)) = shape_kind(layout_tree, &node.pres_name, r#box) else {
            continue;
        };
        let cidx = node.style_idx;
        // `quickStyle1.xml`'s `a:fillRef@idx="0"` is ECMA's "no fill"
        // style-matrix slot, the exact mirror of the `a:lnRef` check
        // below. `BracketList+Icon` uses it for both `revTx` (an
        // invisible box that exists only to position a label) and
        // `parChTrans1D1` (the brace, which is a stroke and nothing
        // else), and `colors1.xml` still names a `fillClrLst` colour for
        // each — so without this check both would paint a solid
        // rectangle PowerPoint does not draw.
        let fill = if style_label_fill_ref_idx(quick_style_tree, lbl) == Some(0) {
            None
        } else {
            style_label_color(colors_tree, lbl, b"fillClrLst", cidx, clr_map, scheme)
        };
        // `quickStyle1.xml`'s `a:lnRef@idx="0"` is ECMA's "no line" slot.
        // `hList3` uses it for `dkBgShp` (the roof and base bands, which
        // really do paint edge to edge with no outline) and `idx="2"` for
        // `node1`, so this single check is what keeps the roof from
        // gaining an outline PowerPoint does not draw.
        let ln_ref_idx = style_label_line_ref_idx(quick_style_tree, lbl);
        let line = if ln_ref_idx == Some(0) {
            None
        } else {
            style_label_color(colors_tree, lbl, b"linClrLst", cidx, clr_map, scheme)
        };
        // ...and that same `a:lnRef@idx` also names the theme
        // `a:lnStyleLst` entry the stroke's WIDTH comes from -- exactly
        // the two-step an ordinary `p:style/a:lnRef` already takes
        // through `line_style_slot_width`. `idx="2"` on every stroked
        // label of all four verified layouts resolves to `w="25400"`, and
        // 25400 is the width PowerPoint bakes into the `dsp:sp` it writes
        // when it re-materialises each of those fixtures' drawing parts
        // -- so the value is confirmed against PowerPoint's own output on
        // four files, not merely derived.
        let line_width_emu = line.and_then(|_| {
            let idx = u32::try_from(ln_ref_idx?).ok()?;
            line_style_slot_width(theme_tree?, idx)
        });
        // Text color: `colors1.xml`'s own `dgm:txFillClrLst` when it names
        // one, else `quickStyle1.xml`'s `a:fontRef` child color. `hList3`
        // authors the first for `dkBgShp` and the second for `node1`, so
        // both paths are exercised by the one fixture.
        let text_color = style_label_color(colors_tree, lbl, b"txFillClrLst", cidx, clr_map, scheme)
            .or_else(|| style_label_font_color(quick_style_tree, lbl, clr_map, scheme));

        // A node whose height was derived from the very font size an
        // autofit would shrink does **not** shrink it: the box was sized
        // to the font, so fitting the font to the box is a loop that only
        // ever shrinks. See [`height_follows_font`] for which nodes that
        // is and the geometry PowerPoint wrote for each.
        let sz = if height_follows_font(layout_tree, &node.pres_name) {
            #[allow(clippy::cast_possible_truncation)]
            prim_font_sz_anywhere(layout_tree, &node.pres_name).map(|v| (v * 100.0).round() as i32)
        } else {
            fit_font_size_centipt(
                layout_tree,
                &node.pres_name,
                r#box.3,
                i64::try_from(node.paragraphs.len()).unwrap_or(1),
            )
        };
        // **The size a margin is a multiple of is the size the text is
        // actually drawn at**, which is the run's own authored
        // `a:rPr@sz` when it has one. `hList1`'s `parTx` is the case that
        // separates the two: the layout would fit 36pt into its band, its
        // runs author 18pt under `custT="1"`, and PowerPoint's own
        // re-materialised `a:bodyPr` reads `lIns="128016"` = `0.56 * 18 *
        // 12700` and `tIns="73152"` = `0.32 * 18 * 12700`. Both are exact
        // at 18 and both are out by a factor of two at 36.
        let text_sz_centipt = node
            .paragraphs
            .iter()
            .flat_map(|p| p.runs.iter())
            .find_map(|r| r.sz_centipt)
            .or(sz);
        #[allow(clippy::cast_precision_loss)]
        let margin_sz_pt = text_sz_centipt.map_or(0.0, |c| f64::from(c) / 100.0);
        // The layout's own `lMarg`/`rMarg`/`tMarg`/`bMarg`, now that a
        // label can be flush to one side rather than centred:
        // `BracketList+Icon`'s `parTx` right-aligns its number against
        // `rMarg` and `list1`'s `parentText` left-aligns its label
        // against `lMarg`, so an inset that is wrong moves visible ink by
        // exactly that much. For a `ctr`-aligned, `ctr`-anchored label --
        // every `hList3` one -- equal opposite insets cancel exactly, so
        // reading them changes nothing there.
        let insets = TextInsets {
            l: margin_emu(layout_tree, &node.pres_name, b"lMarg", margin_sz_pt, parent_box, 4),
            r: margin_emu(layout_tree, &node.pres_name, b"rMarg", margin_sz_pt, parent_box, 4),
            t: margin_emu(layout_tree, &node.pres_name, b"tMarg", margin_sz_pt, parent_box, 4),
            b: margin_emu(layout_tree, &node.pres_name, b"bMarg", margin_sz_pt, parent_box, 4),
            ..TextInsets::default()
        };
        let bullet = paragraph_bullet(layout_tree, &node.pres_name, text_sz_centipt);
        let paragraphs = node
            .paragraphs
            .iter()
            .map(|para| DiagramParagraph {
                align: para.align,
                line_spacing_pct1000: para.line_spacing_pct1000,
                line_spacing_exact_pts100: para.line_spacing_exact_pts100,
                // Carried through from the SAME reader the drawing-part
                // path uses. Every data part in this corpus authors its
                // `a:spcAft` as an exact zero and no `a:spcBef` at all,
                // so this path is measurably unchanged -- but a data
                // part that did author a gap would get it, rather than
                // having it silently dropped on one of the two paths.
                space_before: para.space_before,
                space_after: para.space_after,
                bullet,
                runs: para
                    .runs
                    .iter()
                    .map(|r| DiagramRun {
                        text: r.text.clone(),
                        // A run's own resolved direct color/weight/slant,
                        // carried through verbatim -- the layout path
                        // reads them from the SAME `read_txbody_paragraphs`
                        // the drawing-part path uses, so a `dgm:t` run and a
                        // `dsp:txBody` run are styled by one reader, not two.
                        color: r.color,
                        bold: r.bold,
                        italic: r.italic,
                        // A directly authored `a:rPr@sz` still wins: it is
                        // an explicit size, not something the layout's own
                        // `primFontSz` constraint is entitled to override.
                        sz_centipt: r.sz_centipt.or(sz),
                    })
                    .collect(),
            })
            .collect();

        out.push(ResolvedDiagramShape {
            off_emu: (r#box.0, r#box.1),
            ext_emu: (r#box.2, r#box.3),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
            // `shape_kind` above: the layout node's own `dgm:shape@type`
            // through the one shared preset table, with an unrecognised
            // preset refusing this shape outright rather than becoming a
            // rectangle. `dgm:shape` carries a `dgm:adjLst`, never an
            // `a:avLst`, so every preset takes its own ECMA default guide
            // -- which is why `list1`'s `parentText` gets the same 16667
            // corner radius PowerPoint's own export draws.
            kind,
            custom_path,
            fill,
            fill_image_bytes: None,
            fill_image_grayscale: false,
            gradient: None,
            line,
            line_width_emu,
            // The `dgm:spPr/a:effectLst` this node resolved (its own, or
            // the data point's it presents), through the same reader the
            // drawing-part path uses — `crate::diagram::
            // outer_shadow_in_diagram_sp_pr`.
            shadow: node
                .effect_lst
                .as_deref()
                .and_then(|e| outer_shadow_in_diagram_sp_pr(e, clr_map, scheme)),
            text_color,
            // No drawing part means no `dsp:txXfrm` to read: the node's
            // own box IS its text box here.
            text_box_emu: None,
            // **`anchor: Center`.** Every text node of every verified
            // layout anchors its label vertically centred, and that is
            // not an inference: PowerPoint's own re-materialised
            // `dsp:sp`s for all four fixtures carry `a:bodyPr@anchor=
            // "ctr"` on every one of them -- including
            // `BracketList+Icon`'s `parTx` and `hList3`'s roof, whose
            // `dgm:alg type="tx"` declares no anchoring parameter at all.
            //
            // The four margins are `insets` above, resolved from the
            // layout's own `lMarg`/`rMarg`/`tMarg`/`bMarg` constraints.
            text_insets: TextInsets {
                anchor: AnchorKind::Center,
                ..insets
            },
            // A layout-definition node synthesizes no text rectangle of
            // its own, so there is no `dsp:txXfrm@rot` to read and the
            // text rides the shape, as it always has here.
            text_box_rot_60kdeg: None,
            // A layout-definition node declares its text direction in
            // `dgm:alg`'s own parameters, which this path does not read;
            // no fixture it serves turns its text, so the upright
            // direction here is the pre-existing behaviour unchanged,
            // not a default standing in for an unread one.
            text_vert: crate::table::CellTextDirection::Horz,
            paragraphs,
            text_typeface: None,
            shape3d: None,
        });
    }
    out
}

/// Read `data1.xml`'s presentation tree: every `dgm:pt type="pres"`, wired
/// up by `dgm:cxn type="presParOf"` and given its text by `dgm:cxn
/// type="presOf"`.
///
/// Returns the node arena plus the index of the root — the one
/// presentation node that is never any `presParOf`'s destination. `None`
/// when there are no presentation points at all, or when the connections
/// do not yield exactly one root (a malformed or cyclic tree, which is
/// refused rather than repaired).
fn read_pres_tree(
    data_tree: &RawTree,
    layout_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<(Vec<PresNode>, usize)> {
    let pt_lst = find_first_by_local_name(data_tree, data_tree.root_index(), b"ptLst")?;
    let RawKind::Element { children, .. } = &data_tree.node(pt_lst).kind else {
        return None;
    };

    let mut nodes: Vec<PresNode> = Vec::new();
    // Data points keyed by modelId, so a `presOf` can find the text. The
    // `dgm:t` element is kept UNREAD here: a paragraph that authors no
    // `a:pPr@algn` takes its alignment from the `dgm:alg type="tx"` of
    // the layout node that ends up showing it, and which node that is
    // only becomes known when the `presOf` connections are walked below.
    let mut data_text: Vec<(String, usize)> = Vec::new();
    // The DATA points' own `dgm:spPr/a:effectLst` spans, keyed the same
    // way, for the half of this fixture's shadows that are stored there
    // rather than on the presentation point ([`PresNode::effect_lst`]).
    // Collected for every non-pres point, including ones with no `dgm:t`
    // at all: text and formatting are independent, and a `presOf` may
    // link a point that stores one without the other.
    let mut data_effect: Vec<(String, Vec<u8>)> = Vec::new();

    for &pt in children {
        let RawKind::Element { name, .. } = &data_tree.node(pt).kind else {
            continue;
        };
        if local_tag(name) != b"pt" {
            continue;
        }
        let Some(model_id) = element_attr_utf8(data_tree, pt, b"modelId") else {
            continue;
        };
        let pr_set = direct_child_by_local(data_tree, pt, b"prSet");
        // `dgm:spPr` is an ordinary DrawingML `CT_ShapeProperties`, so its
        // `a:effectLst` is captured whole as a raw span and handed to the
        // shared reader, exactly the way `crate::diagram` captures a
        // `dsp:spPr`'s.
        let effect_lst = direct_child_by_local(data_tree, pt, b"spPr")
            .and_then(|sp_pr| direct_child_by_local(data_tree, sp_pr, b"effectLst"))
            .map(|n| data_tree.node(n).span)
            .map(|span| data_tree.bytes(span).to_vec());
        let is_pres = element_attr_utf8(data_tree, pt, b"type").as_deref() == Some("pres");
        if is_pres {
            let Some(pr_set) = pr_set else { continue };
            let Some(pres_name) = element_attr_utf8(data_tree, pr_set, b"presName") else {
                continue;
            };
            nodes.push(PresNode {
                model_id,
                pres_name,
                style_lbl: element_attr_utf8(data_tree, pr_set, b"presStyleLbl"),
                style_idx: element_attr_utf8(data_tree, pr_set, b"presStyleIdx")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0),
                children: Vec::new(),
                paragraphs: Vec::new(),
                effect_lst,
            });
        } else {
            if let Some(e) = effect_lst {
                data_effect.push((model_id.clone(), e));
            }
            if let Some(t) = direct_child_by_local(data_tree, pt, b"t") {
                data_text.push((model_id, t));
            }
        }
    }
    if nodes.is_empty() {
        return None;
    }

    let index_of = |id: &str, nodes: &[PresNode]| nodes.iter().position(|n| n.model_id == id);

    let cxn_lst = find_first_by_local_name(data_tree, data_tree.root_index(), b"cxnLst")?;
    let RawKind::Element { children, .. } = &data_tree.node(cxn_lst).kind else {
        return None;
    };
    // `(parent, child, srcOrd)` collected first, then sorted: `dgm:cxn`
    // elements are not required to appear in `srcOrd` order, and for
    // `hList3` the ordering is what puts `pillar1` left of `pillarX`.
    let mut links: Vec<(usize, usize, i64)> = Vec::new();
    let mut has_parent = vec![false; nodes.len()];
    for &cxn in children {
        let RawKind::Element { name, .. } = &data_tree.node(cxn).kind else {
            continue;
        };
        if local_tag(name) != b"cxn" {
            continue;
        }
        let ty = element_attr_utf8(data_tree, cxn, b"type");
        let (Some(src), Some(dest)) = (
            element_attr_utf8(data_tree, cxn, b"srcId"),
            element_attr_utf8(data_tree, cxn, b"destId"),
        ) else {
            continue;
        };
        match ty.as_deref() {
            Some("presParOf") => {
                let (Some(p), Some(c)) = (index_of(&src, &nodes), index_of(&dest, &nodes)) else {
                    continue;
                };
                let ord = element_attr_utf8(data_tree, cxn, b"srcOrd")
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                links.push((p, c, ord));
                has_parent[c] = true;
            }
            Some("presOf") => {
                // src is the DATA point, dest is the presentation node.
                let Some(d) = index_of(&dest, &nodes) else {
                    continue;
                };
                // The presented data point's own stored `dgm:spPr`
                // formatting, taken only when the presentation node
                // stores none itself (nearest authoring wins) — see
                // [`PresNode::effect_lst`] for why both sites are real on
                // one fixture. Applied before the text lookup below,
                // which `continue`s past a data point that stores
                // formatting but no `dgm:t`: the two are independent.
                if nodes[d].effect_lst.is_none() {
                    if let Some((_, e)) = data_effect.iter().find(|(id, _)| *id == src) {
                        nodes[d].effect_lst = Some(e.clone());
                    }
                }
                let Some(&(_, t)) = data_text.iter().find(|(id, _)| *id == src) else {
                    continue;
                };
                // `dgm:t` has exactly an `a:bodyPr`/`a:lstStyle`/`a:p*`
                // body — the same grammar `dsp:txBody` has, so it is read
                // by the same reader rather than by a second copy of it.
                //
                // These fixtures' paragraphs are bare `<a:p><a:r>...`
                // with no `a:pPr@algn`, so the default handed in here is
                // what every line of a synthesized diagram gets: the
                // horizontal alignment the `dgm:alg type="tx"` of the
                // layout node showing it resolves to ([`tx_align`]). The
                // layout-derived alignment is the DEFAULT, not an
                // override: a `dgm:t` that authors its own `a:pPr@algn`
                // still wins.
                //
                // The 90% line spacing is a default of the same kind: a
                // `dgm:t` authors no `a:lnSpc` either, and PowerPoint's
                // own diagram engine puts `<a:spcPct val="90000"/>` on
                // every paragraph of every drawing part it generates
                // ([`DiagramParagraph::line_spacing_pct1000`]). Confirmed
                // on `hList3`: at 90% the `ctr`-anchored 65pt pillar
                // label's baseline lands within 0.3px of PowerPoint's own
                // export, where 100% lands 5px low.
                let align = tx_align(layout_tree, &nodes[d].pres_name);
                let paras = read_txbody_paragraphs(data_tree, t, align, 90_000, clr_map, scheme);
                if !paras.iter().all(|p| p.runs.is_empty()) {
                    nodes[d].paragraphs = paras;
                }
            }
            _ => {}
        }
    }
    links.sort_by_key(|&(p, _, ord)| (p, ord));
    for (p, c, _) in links {
        nodes[p].children.push(c);
    }

    let mut roots = (0..nodes.len()).filter(|&i| !has_parent[i]);
    let root = roots.next()?;
    if roots.next().is_some() {
        return None; // more than one root: not a tree this module will guess at
    }
    Some((nodes, root))
}

/// Place `parent`'s children inside `parent_box` and recurse, appending
/// `(node index, own box, containing box)` for `parent` itself and
/// everything under it.
///
/// Returns `false` — refusing the whole diagram — the moment any node
/// uses an algorithm or a constraint form this module does not implement.
/// The caller discards a partial result rather than painting it.
fn layout_children(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent: usize,
    parent_box: Box4,
    grandparent_box: Box4,
    font_emu: i64,
    out: &mut Vec<Placed>,
) -> bool {
    out.push((parent, parent_box, grandparent_box));
    let kids = &nodes[parent].children;
    if kids.is_empty() {
        return true;
    }
    let Some(alg) = layout_alg(layout_tree, &nodes[parent].pres_name) else {
        return false;
    };
    let mut font_emu = font_emu;
    let boxes: Vec<Box4> = match alg {
        Alg::Text | Alg::Space | Alg::Conn => return false, // a leaf with children: unmodelled
        Alg::HierRoot | Alg::HierChild => org_boxes(nodes, parent, parent_box),
        Alg::Composite => layout_composite(layout_tree, nodes, parent_box, kids, font_emu),
        Alg::Linear(axis) => {
            let (boxes, solved) =
                layout_linear(layout_tree, nodes, parent, parent_box, kids, axis, font_emu);
            font_emu = solved;
            boxes
        }
    };
    for (&k, b) in kids.iter().zip(boxes) {
        if !layout_children(layout_tree, nodes, k, b, parent_box, font_emu, out) {
            return false;
        }
    }
    true
}

/// One org-chart node's children, placed.
///
/// `hierRoot` puts its own box on row 0 and each children container
/// below it; `hierChild` hands each sub-tree the offset and row
/// [`org_shape`] packed it at. Rows are a uniform pitch — one box plus
/// one gap — which is what the export shows (124px rows with 85px
/// boxes, every row) and what this slice claims.
///
/// A `conn` child gets a zero box: this places the boxes, not the lines
/// between them.
fn org_boxes(nodes: &[PresNode], parent: usize, parent_box: Box4) -> Vec<Box4> {
    let (px, py, bw, bh) = parent_box;
    let shape = org_shape(nodes, parent);
    let rows = shape.rows.len().max(1) as i64;
    let measured = (
        shape.width().max(ORG_BOX_W),
        rows * ORG_BOX_H + (rows - 1) * ORG_GAP,
    );
    let (num, den) = org_scale(parent_box, measured);
    let s = |u: i64| u * num / den.max(1);
    // Centred in the box it was given, which is a no-op everywhere but
    // the root: every deeper container is handed exactly its own
    // measured size, while the root is handed the whole frame. Without
    // it the chart hangs off the frame's left edge — measured, 96px.
    let ox = px + (bw - s(measured.0)).max(0) / 2 - s(shape.left());
    let oy = py + (bh - s(measured.1)).max(0) / 2;
    let row_y = |r: i64| oy + r * s(ORG_BOX_H + ORG_GAP);
    let kids = &nodes[parent].children;
    let mut out = vec![(0, 0, 0, 0); kids.len()];
    if nodes[parent].pres_name.starts_with("hierRoot") {
        let mut row = 1i64;
        for (i, &k) in kids.iter().enumerate() {
            if nodes[k].pres_name.starts_with("rootComposite") {
                out[i] = (ox + s(shape.own_left), row_y(0), s(ORG_BOX_W), s(ORG_BOX_H));
            } else if nodes[k].pres_name.starts_with("hierChild") {
                let cs = org_shape(nodes, k);
                if cs.rows.is_empty() {
                    continue; // an empty container takes no row
                }
                let n = cs.rows.len() as i64;
                out[i] = (
                    ox + s(cs.left()),
                    row_y(row),
                    s(cs.width().max(ORG_BOX_W)),
                    n * s(ORG_BOX_H) + (n - 1) * s(ORG_GAP),
                );
                row += n;
            }
        }
        return out;
    }
    for (i, &k) in kids.iter().enumerate() {
        let (Some(x), Some(r)) = (shape.child_x[i], shape.child_row[i]) else {
            continue; // a `conn`: zero box, nothing painted
        };
        let cs = org_shape(nodes, k);
        let n = cs.rows.len() as i64;
        out[i] = (
            ox + s(x - cs.own_left + cs.left()),
            row_y(r as i64),
            s(cs.width().max(ORG_BOX_W)),
            n * s(ORG_BOX_H) + (n - 1) * s(ORG_GAP),
        );
    }
    out
}

/// The `lin` algorithm: stack `kids` end to end along one axis inside
/// `parent_box`.
///
/// **Sizes along the axis** come from each child's own `w`/`h` constraint
/// ([`resolved_extent`]). A child that declares none -- `list1`'s
/// `spaceBetweenRectangles`, whose `dgm:forEach` is commented out of that
/// file's own `layout1.xml` even though `data1.xml` still carries its
/// presentation nodes -- gets zero, which is what PowerPoint draws there.
///
/// **When the stack does not fit**, the layout's one free variable moves
/// first: `primFontSz` shrinks in whole units until it does
/// ([`solve_font_emu`]) -- but only when shrinking it *can* make the
/// stack fit, i.e. when the part of the stack that does not scale with
/// the font already does. That qualification is what keeps the two
/// overflow shapes apart, and both are PowerPoint-verified:
///
///   - `list1`'s root is 3.33 `primFontSz` of rows in a 4525963 EMU
///     frame with nothing constant on the axis at all: it shrinks to 37
///     whole units, and every one of that fixture's re-materialised row
///     edges then matches to the EMU.
///   - `BracketList+Icon`'s root stacks rows each constrained to the
///     *frame's own full height* plus a `0.1 * primFontSz` spacer. The
///     constant part alone already overflows, so no font size makes it
///     fit; PowerPoint divides proportionally instead, and shrinking the
///     font here would drive it to the rule's floor of 5 and collapse
///     every band inside every row.
///
/// Overflow that shrinking could not absorb is taken proportionally.
/// `hList3`'s `pillars` row is the pure case -- its two children each
/// declare `w = 1.0 * w`, it overflows 2:1, scales by a half, and
/// PowerPoint puts the split exactly at the row's midpoint. `hList1`'s
/// root is the same shape at 3.28:1, and PowerPoint's OWN resolved
/// geometry confirms the arithmetic to within 0.13 device px.
///
/// Anything left over is centred, ECMA's own `vertAlign`/`horzAlign`
/// default, unless the node names `l`/`t` or `r`/`b`. `list1`'s
/// `parentLin` row is the case that proves centring is not universal: it
/// is 75% full and PowerPoint leaves the right quarter empty, honouring
/// its `horzAlign="l"`.
///
/// **Across the axis**, a child takes its own constraint on the other
/// dimension, or the parent's full extent when it declares none, then
/// grows to fit its own text if its `dgm:ruleLst` releases the height
/// ([`text_height_requirement_emu`]), then rises to any `op="gte"` floor
/// a sibling reference puts under it, and is finally centred in whatever
/// is left over.
#[allow(clippy::too_many_arguments)]
fn layout_linear(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent: usize,
    parent_box: Box4,
    kids: &[usize],
    axis: Axis,
    inherited_font_emu: i64,
) -> (Vec<Box4>, i64) {
    let parent_name = &nodes[parent].pres_name;
    let (extent, cross) = match axis {
        Axis::Horizontal => (parent_box.2, parent_box.3),
        Axis::Vertical => (parent_box.3, parent_box.2),
    };
    let names: Vec<&str> = kids.iter().map(|&k| nodes[k].pres_name.as_str()).collect();

    let along = |font_emu: i64| -> Vec<i64> {
        names
            .iter()
            .map(|n| {
                resolved_extent(layout_tree, n, axis.size_kind(), parent_box, font_emu, 5)
                    .unwrap_or(0)
            })
            .collect()
    };

    let mut font_emu = inherited_font_emu;
    let mut sizes = along(font_emu);
    if sizes.iter().sum::<i64>() > extent && font_emu > 0 {
        // The stack is affine in `primFontSz` -- every size on the axis is
        // either a fraction of the parent (constant in it) or a multiple
        // of it -- so evaluating the whole stack at the declared size and
        // again at zero recovers the two coefficients without a second,
        // parallel implementation of the same arithmetic.
        let zero: i64 = along(0).iter().sum();
        if zero < extent {
            #[allow(clippy::cast_precision_loss)]
            let declared_units = font_emu as f64 / FONT_UNIT_EMU;
            #[allow(clippy::cast_precision_loss)]
            let fact = (sizes.iter().sum::<i64>() - zero) as f64 / font_emu as f64;
            let solved = solve_font_emu(extent, zero, fact, declared_units);
            if solved > 0 {
                font_emu = solved;
                sizes = along(font_emu);
            }
        }
    }

    // Overflow that shrinking the font could not absorb -- because
    // nothing on this axis references it, or because the part that does
    // not already overflows on its own -- is taken proportionally.
    let total: i64 = sizes.iter().sum();
    if total > extent && total > 0 {
        #[allow(clippy::cast_precision_loss)]
        let scale = extent as f64 / total as f64;
        for size in &mut sizes {
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            {
                *size = (*size as f64 * scale).round() as i64;
            }
        }
    }
    let total: i64 = sizes.iter().sum();
    // Offset of the first child from the parent's own leading edge along
    // the axis.
    let mut cursor = match linear_align(layout_tree, parent_name, axis) {
        LinAlign::Start => 0,
        LinAlign::Center => (extent - total) / 2,
        LinAlign::End => extent - total,
    };

    let cross_kind = axis.other().size_kind();
    let mut cross_sizes: Vec<i64> = Vec::with_capacity(kids.len());
    for (i, &k) in kids.iter().enumerate() {
        let name = names[i];
        // The child's size ALONG the axis is already settled, so hand it
        // over rather than letting the constraints re-derive it; see
        // `resolved_extent_in`.
        let own = match axis {
            Axis::Horizontal => (0, 0, sizes[i], cross),
            Axis::Vertical => (0, 0, cross, sizes[i]),
        };
        let mut c = resolved_extent_in(
            layout_tree,
            name,
            cross_kind,
            parent_box,
            Some(own),
            font_emu,
            5,
        )
        .unwrap_or(cross);
        // `<dgm:rule type="h" val="INF"/>`: this node's height constraint
        // yields to its own text. That rule is the whole mechanism by
        // which a list row grows for the label inside it, and it is what
        // separates the verified layouts -- `hList3` declares no `h` rule
        // anywhere, and the two rows that do carry one (`list1`'s
        // `childText`, `hList1`'s bands) are measured along a different
        // axis or placed by `composite`, so nothing about either moves.
        if cross_kind == ConstrKind::Height
            && node_rule_releases(layout_tree, name, ConstrKind::Height)
        {
            c = c.max(text_height_requirement_emu(
                layout_tree,
                &nodes[k],
                parent_box,
            ));
        }
        cross_sizes.push(c);
    }

    // `op="gte"` floors between siblings, swept to a fixed point: a chain
    // of them can be as long as the sibling list, so never assume an
    // order. `BracketList+Icon`'s brace is `>=` both text boxes beside
    // it, and its own descendant band is `>=` the parent band.
    for _ in 0..kids.len() {
        let before = cross_sizes.clone();
        for (i, name) in names.iter().enumerate() {
            for c in node_constraints(layout_tree, name)
                .iter()
                .filter(|c| c.op == Some(Op::Gte) && c.kind == cross_kind)
            {
                let Size::Sibling {
                    of,
                    kind: k,
                    fact,
                } = &c.size
                else {
                    continue;
                };
                let Some(j) = names.iter().position(|n| n == of) else {
                    continue;
                };
                let source = if *k == cross_kind {
                    cross_sizes[j]
                } else {
                    sizes[j]
                };
                #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                let floor = (source as f64 * fact).round() as i64;
                cross_sizes[i] = cross_sizes[i].max(floor);
            }
        }
        if cross_sizes == before {
            break;
        }
    }

    let mut boxes = Vec::with_capacity(kids.len());
    for (i, &size) in sizes.iter().enumerate() {
        let cross_size = cross_sizes[i];
        let cross_off = (cross - cross_size) / 2;
        boxes.push(match axis {
            Axis::Horizontal => (
                parent_box.0 + cursor,
                parent_box.1 + cross_off,
                size,
                cross_size,
            ),
            Axis::Vertical => (
                parent_box.0 + cross_off,
                parent_box.1 + cursor,
                cross_size,
                size,
            ),
        });
        cursor += size;
    }
    (boxes, font_emu)
}

/// The `composite` algorithm: every child placed independently inside
/// `parent_box` by its own `l`/`t`/`w`/`h` constraints.
///
/// Nothing here is distributed, but the constraints may point at each
/// other: `hList1`'s body band takes its width from `w(parTx)` and its top
/// edge from `h(parTx)`, so it starts exactly where the header ends.
/// [`resolved_extent`] follows those references.
fn layout_composite(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent_box: Box4,
    kids: &[usize],
    font_emu: i64,
) -> Vec<Box4> {
    kids.iter()
        .map(|&k| {
            let name = nodes[k].pres_name.as_str();
            let at = |kind: ConstrKind, dflt: i64| {
                resolved_extent(layout_tree, name, kind, parent_box, font_emu, 5).unwrap_or(dflt)
            };
            (
                parent_box.0 + at(ConstrKind::Left, 0),
                parent_box.1 + at(ConstrKind::Top, 0),
                at(ConstrKind::Width, parent_box.2),
                at(ConstrKind::Height, parent_box.3),
            )
        })
        .collect()
}

/// One layout node's resolved `w`/`h`/`t`/`l`, in EMU, against
/// `parent_box`.
///
/// `None` means the layout declares nothing this module can resolve for
/// that quantity, and each caller supplies its own default -- the parent's
/// full extent for a size, zero for an offset, both ECMA's.
///
/// The value is the node's own un-`op`'d constraint, then narrowed by any
/// `lte`/`gte` bound whose reference **also** resolves; see
/// [`constraints_in`] for why that qualification is the load-bearing part.
/// A node that declares no size at all, or declares `val="INF"`, takes its
/// own content's size instead ([`content_extent`]).
fn resolved_extent(
    layout_tree: &RawTree,
    name: &str,
    kind: ConstrKind,
    parent_box: Box4,
    font_emu: i64,
    depth: u8,
) -> Option<i64> {
    resolved_extent_in(layout_tree, name, kind, parent_box, None, font_emu, depth)
}

/// [`resolved_extent`] with the node's OWN box supplied rather than
/// re-derived from its constraints.
///
/// The caller that needs this is a `lin` sizing a child across its axis:
/// by then the child's size ALONG the axis is already known, and it is not
/// the number its own constraint would give. `hList1`'s columns declare
/// `w = 1.0 * w` and end up a third of that after the row is distributed,
/// and the header band inside each one is bounded by `0.4 * w` of the
/// column -- so re-deriving the width from the constraint bounds it at
/// 0.4 of the whole frame instead, and the header comes out 196px rather
/// than 84.
fn resolved_extent_in(
    layout_tree: &RawTree,
    name: &str,
    kind: ConstrKind,
    parent_box: Box4,
    own_box: Option<Box4>,
    font_emu: i64,
    depth: u8,
) -> Option<i64> {
    if depth == 0 {
        return None;
    }
    // **A presentation node whose layout node does not exist contributes
    // nothing.** `data1.xml` is a cache of a previous layout run, and
    // `lo_sd_smartart-linear-rule-vert.pptx` is a file whose two caches
    // disagree: its presentation tree still carries two
    // `spaceBetweenRectangles` points, but the `dgm:forEach` that creates
    // that node is *commented out* of the same file's `layout1.xml` --
    // while the root's `h for="ch" forName="spaceBetweenRectangles"
    // fact="0.15"` constraint is still there, orphaned. PowerPoint runs
    // the layout definition, so it draws no gap: its own re-materialised
    // drawing part puts the three rows at a uniform 1478520 EMU pitch,
    // exactly one row's own height with nothing between them.
    layout_node_by_name(layout_tree, name)?;
    let cs = node_constraints(layout_tree, name);
    let eval = |size: &Size| -> Option<i64> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        match size {
            Size::Frac { dim, fact } => {
                let base = match dim {
                    RefDim::Width => parent_box.2,
                    RefDim::Height => parent_box.3,
                };
                Some((base as f64 * fact).round() as i64)
            }
            Size::SelfFrac { dim, fact } => {
                let own = match (own_box, dim) {
                    (Some(b), RefDim::Width) => b.2,
                    (Some(b), RefDim::Height) => b.3,
                    (None, dim) => resolved_extent(
                        layout_tree,
                        name,
                        match dim {
                            RefDim::Width => ConstrKind::Width,
                            RefDim::Height => ConstrKind::Height,
                        },
                        parent_box,
                        font_emu,
                        depth - 1,
                    )?,
                };
                Some((own as f64 * fact).round() as i64)
            }
            Size::Sibling { of, kind: k, fact } => {
                let v = resolved_extent(layout_tree, of, *k, parent_box, font_emu, depth - 1)?;
                Some((v as f64 * fact).round() as i64)
            }
            Size::Font { fact } => Some((fact * font_emu as f64).round() as i64),
            Size::Inf => None,
        }
    };

    let mut base = cs
        .iter()
        .find(|c| c.kind == kind && c.op.is_none())
        .and_then(|c| eval(&c.size));
    // **A `dgm:rule` on this quantity releases the constraint, and the
    // node takes its own content's size instead.** `hList1`'s `composite`
    // is constrained to the frame's full height and carries
    // `<dgm:rule type="h" val="INF"/>`; PowerPoint draws its columns at
    // their content height -- header plus body, 3660516 EMU of a 4401731
    // frame -- and centres them, which is exactly what its own
    // re-materialised geometry for `lo_sd_fill-color-list.pptx` shows,
    // with the first band's top edge at 370607 = (4401731 - 3660516) / 2.
    //
    // A node with no layout children of its own has no content size, so
    // this changes nothing for the leaves that also carry the rule
    // (`hList1`'s two bands, `list1`'s `childText`): they keep their
    // declared size. A leaf that grows to fit its own *text* is the
    // separate mechanism [`text_height_requirement_emu`] implements, and
    // only on the cross axis of a `lin`, where it is measured.
    if base.is_none() || node_rule_releases(layout_tree, name, kind) {
        if matches!(kind, ConstrKind::Width | ConstrKind::Height) {
            // A node's children are placed inside ITS box, not its
            // parent's, so that is the box their own fractions are of.
            // The dimension being measured is the one that is not known
            // yet; the parent's stands in for it, which no constraint in
            // any supported layout consults.
            let own = own_box.unwrap_or((
                0,
                0,
                resolved_extent(layout_tree, name, ConstrKind::Width, parent_box, font_emu, depth - 1)
                    .unwrap_or(parent_box.2),
                resolved_extent(layout_tree, name, ConstrKind::Height, parent_box, font_emu, depth - 1)
                    .unwrap_or(parent_box.3),
            ));
            if let Some(content) = content_extent(layout_tree, name, kind, own, font_emu, depth - 1)
            {
                base = Some(content);
            }
        }
    }
    let mut value = base?;
    // **A bound applies here only when it references this node's OWN other
    // dimension.** A bound that reaches outside the node needs values this
    // pass does not have yet -- a sibling's own resolved size, which only
    // the `lin` placing them both knows ([`layout_linear`] sweeps those
    // `gte` floors) -- and PowerPoint's own exports show that ignoring the
    // rest is right rather than merely convenient: `list1`'s
    // `negativeSpace` is bounded by `-0.82 * h(parentText)`, a reference
    // into a sibling's subtree, and the plain `-0.41 * primFontSz` is what
    // gets drawn -- its re-materialised rows sit at a 1478520 EMU pitch,
    // which is `0.82 - 0.41 + 0.7` font units exactly and only true at
    // -0.41. `hList1`'s `parTx` is bounded by `h <= 0.4 * w`, its own
    // width, and that bound IS what sets its height: 805716 EMU against a
    // 2014291 column, to the EMU.
    for c in cs.iter().filter(|c| c.kind == kind) {
        if !matches!(c.size, Size::SelfFrac { .. }) {
            continue;
        }
        let (Some(op), Some(bound)) = (c.op, eval(&c.size)) else {
            continue;
        };
        value = match op {
            Op::Lte => value.min(bound),
            Op::Gte => value.max(bound),
        };
    }
    Some(value)
}

/// Whether the node's own `dgm:ruleLst` carries a `dgm:rule` for this
/// quantity — ECMA's "this constraint may be relaxed".
fn node_rule_releases(layout_tree: &RawTree, name: &str, kind: ConstrKind) -> bool {
    let want: &[u8] = match kind {
        ConstrKind::Width => b"w",
        ConstrKind::Height => b"h",
        ConstrKind::Top => b"t",
        ConstrKind::Left => b"l",
    };
    let Some(node) = layout_node_by_name(layout_tree, name) else {
        return false;
    };
    let Some(list) = direct_child_by_local(layout_tree, node, b"ruleLst") else {
        return false;
    };
    let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
        return false;
    };
    children.iter().any(|&c| {
        let RawKind::Element { name: n, .. } = &layout_tree.node(c).kind else {
            return false;
        };
        local_tag(n) == b"rule"
            && element_attr_utf8(layout_tree, c, b"type").as_deref()
                == std::str::from_utf8(want).ok()
    })
}

/// The size a node's own children need along one axis -- what `val="INF"`,
/// and an absent constraint, resolve to.
///
/// A `lin` measured along its own stacking axis sums its children;
/// anything else takes the furthest child edge, offset included. `list1`'s
/// `parentLin` resolves through the second to its one rounded rectangle's
/// `0.82 * primFontSz`; `hList1`'s `composite` resolves through it to its
/// header plus its body, which is what makes that layout's columns
/// shrink-wrap and sit centred in a frame taller than they are.
fn content_extent(
    layout_tree: &RawTree,
    name: &str,
    kind: ConstrKind,
    own_box: Box4,
    font_emu: i64,
    depth: u8,
) -> Option<i64> {
    if depth == 0 {
        return None;
    }
    let node = layout_node_by_name(layout_tree, name)?;
    let kids = child_layout_node_names(layout_tree, node);
    if kids.is_empty() {
        return None;
    }
    let axis = match kind {
        ConstrKind::Width => Axis::Horizontal,
        _ => Axis::Vertical,
    };
    let offset_kind = match kind {
        ConstrKind::Width => ConstrKind::Left,
        _ => ConstrKind::Top,
    };
    let sum = layout_alg(layout_tree, name) == Some(Alg::Linear(axis));
    let mut acc = 0i64;
    let mut any = false;
    for kid in kids {
        let Some(size) = resolved_extent(layout_tree, &kid, kind, own_box, font_emu, depth) else {
            continue;
        };
        any = true;
        if sum {
            acc += size;
        } else {
            let off = resolved_extent(layout_tree, &kid, offset_kind, own_box, font_emu, depth)
                .unwrap_or(0);
            acc = acc.max(off + size);
        }
    }
    any.then_some(acc)
}

/// The height this node's own text needs: its top and bottom margins
/// plus one line box per paragraph.
///
/// The line box is the **same** model
/// [`crate::render::diagram_shape_glyph_runs`] already places text with —
/// `lnSpc% * (winAscent + winDescent) * size`, the bundled font's own
/// OS/2 metrics — so a box sized here is a box that box's own text
/// exactly fills. Measured against PowerPoint's own re-materialised
/// geometry for `lo_sd_vertical-bracket-list`: predicted 1402221 EMU for
/// the `desTx` band against PowerPoint's 1407656, a gap of 0.57 device
/// px at 96 dpi.
///
/// **No wrapping.** Every paragraph counts as exactly one line: this
/// module measures no glyph, so it cannot know a run is too wide for its
/// box. PowerPoint answers that by *shrinking the font* (a probe with
/// ten digits in place of one drops 65pt to 19pt), which is the metric
/// half of autofit [`fit_font_size_centipt`] already discloses it does
/// not implement.
fn text_height_requirement_emu(
    layout_tree: &RawTree,
    node: &PresNode,
    parent_box: Box4,
) -> i64 {
    let lines = i64::try_from(node.paragraphs.len()).unwrap_or(0);
    if lines == 0 {
        return 0;
    }
    // The layout's declared size, not a fitted one: this is the branch
    // where the BOX follows the FONT ([`height_follows_font`]), so the
    // font is the input.
    let Some(sz_pt) = prim_font_sz_anywhere(layout_tree, &node.pres_name) else {
        return 0;
    };
    let margins = margin_emu(layout_tree, &node.pres_name, b"tMarg", sz_pt, parent_box, 4)
        + margin_emu(layout_tree, &node.pres_name, b"bMarg", sz_pt, parent_box, 4);
    let Some((asc, desc)) = win_ascent_descent_ratios_pct1000(CARLITO_REGULAR) else {
        return margins;
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let size_emu = (sz_pt * EMU_PER_POINT).round() as i64;
    // `DiagramParagraph::line_spacing_pct1000`'s own 90% default: every
    // `a:pPr` in every SmartArt drawing part in this corpus authors it,
    // and a `dgm:t` that authors none gets the same engine default.
    let line = i128::from(size_emu) * i128::from(asc + desc) * 90_000 / 100_000 / 100_000;
    margins + i64::try_from(i128::from(lines) * line).unwrap_or(0)
}

/// One `dgm:constr type="lMarg"/"rMarg"/"tMarg"/"bMarg"` for the node
/// called `name`, in EMU.
///
/// **A margin is a length in points**, `fact * <reference in points> *
/// 12700`, and what "in points" means for each reference form is
/// measured against geometry PowerPoint itself wrote:
///
///   - `refType="primFontSz"` — the size the text is drawn at (`sz_pt`).
///     `hList3`'s roof declares `0.3` and, at the 56pt this module fits
///     for it, comes back `lIns="213360"` = `0.3 * 56 * 12700`;
///     `BracketList+Icon`'s `desTx` declares `0.3` at 65pt and comes back
///     `247650`; `hList1`'s `parTx` declares `tMarg fact="0.32"` and, at
///     the 18pt its runs author, comes back `tIns="73152"`.
///   - `refType="w"`/`"h"` — the **declaring** node's dimension, first
///     converted out of EMU at the *length* rate
///     ([`EMU_PER_PRIM_FONT_SZ_POINT`]) and then back in at the *margin*
///     rate. `list1`'s `lMarg refType="w" fact="0.075"` on an 8229600
///     frame comes back `lIns="217742"`, and
///     `0.075 * (8229600 / 36000) * 12700` is 217741.5. Three one-variable
///     round-trips pin it: doubling the `fact` returns 435483; halving the
///     frame returns 108871; halving the *constrained node's own* width
///     leaves it at 217742, so it is not that node's dimension.
///   - `refType="lMarg"`/... plus `refForName` — a mirror of another
///     margin, already in EMU. `list1` writes both its `rMarg`s that way.
///   - No `refType` at all — zero. `list1`'s `parentText` declares a bare
///     `<dgm:constr type="tMarg"/>`, and PowerPoint returns `tIns="0"`.
///
/// An undeclared margin falls back to [`DEFAULT_TX_SIDE_MARGIN_FACT`] for
/// `lMarg`/`rMarg` and to zero for `tMarg`/`bMarg`. The two differ because
/// only the first is measured: every node in every verified layout
/// declares its own `tMarg`/`bMarg` or inherits one from an ancestor, so
/// an undeclared one has no measurement behind it and stays zero rather
/// than becoming a fabricated number.
fn margin_emu(
    layout_tree: &RawTree,
    name: &str,
    side: &[u8],
    sz_pt: f64,
    parent_box: Box4,
    depth: u8,
) -> i64 {
    if depth == 0 {
        return 0;
    }
    let Some(c) = margin_constr(layout_tree, name, side) else {
        #[allow(clippy::cast_possible_truncation)]
        return if side == b"lMarg" || side == b"rMarg" {
            (DEFAULT_TX_SIDE_MARGIN_FACT * sz_pt * EMU_PER_POINT).round() as i64
        } else {
            0
        };
    };
    let fact = element_attr_utf8(layout_tree, c, b"fact")
        .and_then(|f| f.parse::<f64>().ok())
        .unwrap_or(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    match element_attr_utf8(layout_tree, c, b"refType").as_deref() {
        Some("primFontSz") => (fact * sz_pt * EMU_PER_POINT).round() as i64,
        Some("w") => {
            (fact * (parent_box.2 as f64 / EMU_PER_PRIM_FONT_SZ_POINT) * EMU_PER_POINT).round()
                as i64
        }
        Some("h") => {
            (fact * (parent_box.3 as f64 / EMU_PER_PRIM_FONT_SZ_POINT) * EMU_PER_POINT).round()
                as i64
        }
        Some(mirror @ ("lMarg" | "rMarg" | "tMarg" | "bMarg")) => {
            let of = element_attr_utf8(layout_tree, c, b"refForName").unwrap_or_else(|| name.to_owned());
            let inner = margin_emu(
                layout_tree,
                &of,
                mirror.as_bytes(),
                sz_pt,
                parent_box,
                depth - 1,
            );
            (fact * inner as f64).round() as i64
        }
        // A constraint with no reference is an absolute `@val`, whose own
        // ECMA default is zero -- which is exactly how `list1` switches
        // `parentText`'s top and bottom margins off.
        _ => 0,
    }
}

/// The `<dgm:constr type="{side}">` element that governs `name`'s margin
/// on that side, or `None` when the definition declares none.
///
/// The node's OWN `constrLst` is consulted first (that is where `hList3`,
/// `hList1` and `BracketList+Icon` put every margin they declare), then
/// the whole definition for an ancestor's `for="ch"`/`for="des"` entry
/// naming this node (which is where `list1` puts all four of its). A
/// bounding `op="lte"`/`"gte"` twin is skipped: `list1` declares three
/// `tMarg` constraints for `childText`, of which only the un-`op`'d one
/// assigns.
fn margin_constr(layout_tree: &RawTree, name: &str, side: &[u8]) -> Option<usize> {
    let want = std::str::from_utf8(side).ok()?;
    let assigns = |tree: &RawTree, c: usize| {
        element_attr_utf8(tree, c, b"type").as_deref() == Some(want)
            && !matches!(
                element_attr_utf8(tree, c, b"op").as_deref(),
                Some("lte" | "gte")
            )
    };
    let own = layout_node_by_name(layout_tree, name)
        .and_then(|n| direct_child_by_local(layout_tree, n, b"constrLst"))
        .and_then(|list| {
            let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
                return None;
            };
            children.iter().copied().find(|&c| {
                assigns(layout_tree, c) && element_attr_utf8(layout_tree, c, b"for").is_none()
            })
        });
    if own.is_some() {
        return own;
    }
    fn walk(
        tree: &RawTree,
        node: usize,
        name: &str,
        want: &str,
        out: &mut Option<usize>,
    ) {
        if out.is_some() {
            return;
        }
        let RawKind::Element { name: elem, children, .. } = &tree.node(node).kind else {
            return;
        };
        if local_tag(elem) == b"constr" {
            if element_attr_utf8(tree, node, b"type").as_deref() == Some(want)
                && element_attr_utf8(tree, node, b"forName").as_deref() == Some(name)
                && matches!(
                    element_attr_utf8(tree, node, b"for").as_deref(),
                    Some("ch" | "des")
                )
                && !matches!(
                    element_attr_utf8(tree, node, b"op").as_deref(),
                    Some("lte" | "gte")
                )
            {
                *out = Some(node);
            }
            return;
        }
        for &c in children {
            walk(tree, c, name, want, out);
        }
    }
    let mut out = None;
    walk(layout_tree, layout_tree.root_index(), name, want, &mut out);
    out
}

/// The bullet a text node's paragraphs carry, or `None` for an
/// unbulleted one.
///
/// A `dgm:alg type="tx"` node turns bullets on with `<dgm:param
/// type="stBulletLvl" val="N"/>` — "bullet outline levels N and
/// deeper". `BracketList+Icon`'s `desTx` declares `val="1"` and shows
/// **descendant** text, which PowerPoint writes back at `lvl="1"`, so it
/// is bulleted; its `parTx` declares no such param and comes back
/// `<a:buNone/>`. Raising the same param to `val="9"` in a round-trip
/// turns the mark off while changing nothing else, which is what pins
/// the comparison as `level >= stBulletLvl` rather than mere presence.
///
/// Only a `des`-axis node's own first descendant level (1) is modelled;
/// a deeper outline would need per-point depth this module does not
/// track, and gets no bullet rather than a guessed one.
fn paragraph_bullet(
    layout_tree: &RawTree,
    name: &str,
    sz_centipt: Option<i32>,
) -> Option<DiagramBullet> {
    let node = layout_node_by_name(layout_tree, name)?;
    if direct_child_by_local(layout_tree, node, b"presOf")
        .and_then(|p| element_attr_utf8(layout_tree, p, b"axis"))
        .as_deref()
        != Some("des")
    {
        return None;
    }
    let alg = find_first_by_local_name(layout_tree, node, b"alg")?;
    let start_lvl = alg_param(layout_tree, alg, "stBulletLvl")?
        .parse::<i64>()
        .ok()?;
    if start_lvl > 1 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let sz_pt = f64::from(sz_centipt?) / 100.0;
    #[allow(clippy::cast_possible_truncation)]
    let quantised = ((BULLET_INDENT_FACT * sz_pt * EMU_PER_POINT / BULLET_INDENT_QUANTUM_EMU)
        .round()
        * BULLET_INDENT_QUANTUM_EMU)
        .round() as i64;
    Some(DiagramBullet {
        ch: DIAGRAM_BULLET_CHAR,
        mar_l_emu: quantised.clamp(0, BULLET_INDENT_CAP_EMU),
    })
}

/// Whether this node's own height was derived from the very `primFontSz`
/// an autofit would shrink — in which case it is **not** shrunk, because
/// the box was sized to the font and fitting the font to the box is a
/// loop that only ever shrinks.
///
/// Three conditions, and each is needed by a different fixture:
///
///   - the node's `dgm:ruleLst` releases its height (`<dgm:rule
///     type="h"/>`), ECMA's "this height may be relaxed";
///   - its assigning height constraint is a `primFontSz` multiple;
///   - and nothing bounds that height from above.
///
/// `BracketList+Icon`'s `parTx` and `desTx` satisfy all three, and
/// PowerPoint's own re-materialised `dsp:sp` for each carries `sz="6500"`
/// — the declared 65pt, unshrunk, in a band that is exactly `0.55 * 65 *
/// 36000` tall. `hList1`'s `parTx` fails the third: it declares `h = 0.8
/// * primFontSz` but is capped by `h <= 0.4 * w`, and its band is the
/// cap's 805716 EMU rather than the font's 1872000 — so the font really
/// is the thing that has to give, and PowerPoint fits it. `hList3`
/// declares no `h` rule at all and is unaffected.
fn height_follows_font(layout_tree: &RawTree, name: &str) -> bool {
    if !node_rule_releases(layout_tree, name, ConstrKind::Height) {
        return false;
    }
    let cs = node_constraints(layout_tree, name);
    cs.iter().any(|c| {
        c.kind == ConstrKind::Height && c.op.is_none() && matches!(c.size, Size::Font { .. })
    }) && !cs
        .iter()
        .any(|c| c.kind == ConstrKind::Height && c.op == Some(Op::Lte))
}

/// The resolved `primFontSz`, **as a length in EMU** (i.e. already
/// multiplied by [`FONT_UNIT_EMU`]), for a stack of `fixed + fact *
/// primFontSz` sizes that has `extent` to live in.
///
/// `primFontSz` is the one quantity a `dgm:layoutDef` leaves free. A
/// `dgm:constr type="primFontSz"` declares the starting value — 65 in
/// every supported layout — and a `dgm:rule type="primFontSz" val="5"`
/// lets the engine **shrink** it, never grow it, down to that floor of 5.
///
/// **The search is over whole units.** `list1`'s three rows total
/// `3.33 * primFontSz`, which at the declared 65 is 7.79M EMU against a
/// 4525963 EMU frame, so it shrinks; the largest whole value that fits is
/// 37, and 37 is what PowerPoint used — its own re-materialised drawing
/// part puts that fixture's `childText` band at 932400 EMU against a
/// `h = 0.7 * primFontSz` constraint, i.e. `0.7 * 37 * 36000` exactly,
/// where the same model without the whole-unit floor (37.755, filling the
/// frame exactly) is out by up to 5px.
///
/// `hList1` exercises the other branch: nothing on its root's axis
/// references the font at all, so `fact` is zero and this never fires.
///
/// Returns `0` when nothing references the font size — `hList3`'s
/// behaviour, where every size is its own fraction of the parent and this
/// is never consulted.
fn solve_font_emu(extent: i64, fixed: i64, fact: f64, declared_units: f64) -> i64 {
    if fact <= 0.0 || declared_units <= 0.0 {
        return 0;
    }
    // 5, the floor every `dgm:rule type="primFontSz"` in this corpus
    // declares.
    const MIN_UNITS: f64 = 5.0;
    #[allow(clippy::cast_precision_loss)]
    let room = (extent - fixed) as f64 / (fact * FONT_UNIT_EMU);
    let units = declared_units.min(room.floor()).max(MIN_UNITS);
    #[allow(clippy::cast_possible_truncation)]
    {
        (units * FONT_UNIT_EMU).round() as i64
    }
}

/// The `primFontSz` value the *geometry* constraints of this layout
/// reference, or `None` when none of them do.
///
/// A geometry constraint names its font size indirectly —
/// `refType="primFontSz" refFor="des" refForName="parentText"` — so the
/// value comes from resolving whichever node that names. Every supported
/// layout routes every such reference through a single node (`parentText`
/// for `list1`, `parTx` for `hList1` and `BracketList+Icon`), so one
/// value serves the whole diagram; a layout with two independent font
/// chains is outside what this resolves and would need the value carried
/// per constraint.
fn geometry_prim_font_sz(layout_tree: &RawTree) -> Option<f64> {
    fn walk(tree: &RawTree, node: usize) -> Option<String> {
        let RawKind::Element {
            name: elem,
            children,
            ..
        } = &tree.node(node).kind
        else {
            return None;
        };
        if local_tag(elem) == b"constr"
            && matches!(
                element_attr_utf8(tree, node, b"type").as_deref(),
                Some("w" | "h")
            )
            && element_attr_utf8(tree, node, b"refType").as_deref() == Some("primFontSz")
        {
            return element_attr_utf8(tree, node, b"refForName")
                .or_else(|| element_attr_utf8(tree, node, b"forName"));
        }
        children.iter().find_map(|&c| walk(tree, c))
    }
    let of = walk(layout_tree, layout_tree.root_index())?;
    prim_font_sz_anywhere(layout_tree, &of)
}

/// [`geometry_prim_font_sz`] as a length in EMU, or `0` when this layout's
/// geometry never references a font size — `hList3`'s case, where the
/// value is never consulted.
fn geometry_prim_font_sz_emu(layout_tree: &RawTree) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    geometry_prim_font_sz(layout_tree)
        .map_or(0, |units| (units * FONT_UNIT_EMU).round() as i64)
}

/// Find `<dgm:layoutNode name="{name}">` anywhere in the layout
/// definition. Layout node names are unique within a `dgm:layoutDef`, so
/// a first-match search is exact rather than merely convenient.
fn layout_node_by_name(layout_tree: &RawTree, name: &str) -> Option<usize> {
    fn walk(tree: &RawTree, node: usize, name: &str) -> Option<usize> {
        let RawKind::Element {
            name: elem, children, ..
        } = &tree.node(node).kind
        else {
            return None;
        };
        if local_tag(elem) == b"layoutNode"
            && element_attr_utf8(tree, node, b"name").as_deref() == Some(name)
        {
            return Some(node);
        }
        children.iter().find_map(|&c| walk(tree, c, name))
    }
    walk(layout_tree, layout_tree.root_index(), name)
}

/// The `dgm:alg@type` of the layout node called `name`, mapped to the
/// four algorithms this module implements. `None` for any other
/// algorithm — including the `hierRoot`/`hierChild`/`conn` family an
/// org chart needs — which refuses the whole diagram.
///
/// A `dgm:choose`/`dgm:if` wrapper around the algorithm (as `hList3`'s
/// own `pillars` node has, selecting `linDir` by text direction) is
/// searched through: both branches of that particular choice are `lin`,
/// and a first-match search finds the `norm`/left-to-right one, which is
/// the branch this module implements. `linDir` is read off that same
/// selected branch, never off the other one.
fn layout_alg(layout_tree: &RawTree, name: &str) -> Option<Alg> {
    let node = layout_node_by_name(layout_tree, name)?;
    let alg = find_first_by_local_name(layout_tree, node, b"alg")?;
    match element_attr_utf8(layout_tree, alg, b"type")?.as_str() {
        "composite" => Some(Alg::Composite),
        "lin" => match alg_param(layout_tree, alg, "linDir").as_deref() {
            None | Some("fromL") => Some(Alg::Linear(Axis::Horizontal)),
            Some("fromT") => Some(Alg::Linear(Axis::Vertical)),
            _ => None,
        },
        "tx" => Some(Alg::Text),
        "sp" => Some(Alg::Space),
        "hierRoot" => Some(Alg::HierRoot),
        "hierChild" => Some(Alg::HierChild),
        "conn" => Some(Alg::Conn),
        _ => None,
    }
}

/// One box width, in the arbitrary units [`org_measure`] works in. Every
/// other org-chart length below is a fraction of it, so the unit itself
/// cancels: only the ratios reach the device.
const ORG_BOX_W: i64 = 1_000;

/// A node box's height. `orgChart1`'s own `dgm:constrLst` declares
/// `h = 0.5 * w` for every `rootComposite`, and PowerPoint's own export
/// of `lo_sd_smartart-org-chart2.pptx` draws its nine boxes 172x85 px --
/// `0.494`, which is that constraint to within the half pixel an
/// antialiased edge is worth.
const ORG_BOX_H: i64 = ORG_BOX_W / 2;

/// The gap between siblings, and between a node and its children's row.
///
/// **Measured, and it is not the number the layout declares.**
/// `orgChart1` states `sibSp`/`secSibSp`/`sp` as `0.21 * w`. The export
/// disagrees consistently: its rows sit on a 124px pitch with 85px
/// boxes, so the vertical gap is 39px of a 172px box = `0.227`, and
/// `C1`/`C2` are 39px apart horizontally for the same `0.227`. Taking
/// the declared `0.21` instead puts the solved box at 175.2px against
/// PowerPoint's 172 and every row 2-3px low; `0.227` lands the box at
/// 171.7px. The declared figure is recorded here because it is what the
/// file says, and the measured one is what ships, the same order
/// `CHEVRON_DEFAULT_ADJ` already follows.
const ORG_GAP: i64 = 227;

/// How far a hanging child is indented past its parent's own left edge.
/// Measured on the same export: `D1`/`D2` sit 44px right of `C2`, and
/// `C3`/`C4` 44px right of `B2` -- `0.256` of a 172px box.
const ORG_HANG_INDENT: i64 = 256;

/// Whether this `hierChild`'s own sub-trees hang in a column instead of
/// spreading side by side.
///
/// **PowerPoint mixes the two at the SAME depth**, which is what rules
/// out every depth-based reading: in `lo_sd_smartart-org-chart2`, `B1`
/// spreads its children and `B2`, its sibling, hangs them. What fits all
/// four interior nodes of that chart is whether the children are leaves
/// -- `A` over `{B1, B2}` spreads and `B1` over `{C1, C2}` spreads
/// because those children have children of their own, while `B2` over
/// `{C3, C4}` and `C2` over `{D1, D2}` hang because theirs do not.
///
/// One fixture is one fixture, and this is stated as the rule it is: a
/// hypothesis that reproduces every branch of the only org chart in this
/// corpus, and that also lands the solved box size within `0.3px` of
/// PowerPoint's, which a wrong branch rule would not.
fn org_hangs(nodes: &[PresNode], kids: &[usize]) -> bool {
    let subs = org_subtrees(nodes, kids);
    !subs.is_empty()
        && subs
            .iter()
            .all(|&r| org_child_containers(nodes, r).is_empty())
}

/// The `hierRoot` children of a `hierChild` -- its sub-trees. The rest of
/// its children are `conn` nodes, which occupy nothing.
fn org_subtrees(nodes: &[PresNode], kids: &[usize]) -> Vec<usize> {
    kids.iter()
        .copied()
        .filter(|&k| nodes[k].pres_name.starts_with("hierRoot"))
        .collect()
}

/// The `hierChild` children of a `hierRoot` that actually hold sub-trees.
/// An org chart carries two per node (the ordinary children and the
/// assistants' container); the empty one is skipped rather than given a
/// row of its own.
fn org_child_containers(nodes: &[PresNode], root: usize) -> Vec<usize> {
    nodes[root]
        .children
        .iter()
        .copied()
        .filter(|&c| {
            nodes[c].pres_name.starts_with("hierChild")
                && !org_subtrees(nodes, &nodes[c].children).is_empty()
        })
        .collect()
}

/// A sub-tree's own occupied interval on every row it reaches, plus the
/// node's own box position — all in [`ORG_BOX_W`] units, relative to the
/// sub-tree's own origin.
///
/// **A bounding box is not enough, and the export says so.** PowerPoint
/// packs sibling sub-trees against each other's ROW PROFILE, not their
/// extents: in `lo_sd_smartart-org-chart2`, `B1`'s sub-tree reaches
/// x=577 on its lowest rows while `B2`'s begins at 573, so the two
/// overlap by 4px and the chart is 638px wide. Packing them disjointly
/// makes it 678 and puts the worst box 31px out. Row by row, `B2`'s
/// left edge is pinned by `B1`'s row-4 right edge plus one gap, and that
/// single constraint predicts PowerPoint's own 573 to the pixel.
#[derive(Debug, Clone, Default)]
struct OrgShape {
    /// `(left, right)` on each row this sub-tree reaches, first row first.
    rows: Vec<(i64, i64)>,
    /// This node's own box left edge.
    own_left: i64,
    /// Each `hierRoot` child's own x offset, in `children` order (other
    /// children — the `conn` nodes — carry `None`).
    child_x: Vec<Option<i64>>,
    /// Each `hierRoot` child's own first row, same ordering.
    child_row: Vec<Option<usize>>,
}

impl OrgShape {
    fn width(&self) -> i64 {
        let lo = self.rows.iter().map(|r| r.0).min().unwrap_or(0);
        let hi = self.rows.iter().map(|r| r.1).max().unwrap_or(0);
        hi - lo
    }

    fn left(&self) -> i64 {
        self.rows.iter().map(|r| r.0).min().unwrap_or(0)
    }

    fn merge_at(&mut self, row: usize, seg: (i64, i64)) {
        while self.rows.len() <= row {
            self.rows.push((i64::MAX, i64::MIN));
        }
        self.rows[row] = (self.rows[row].0.min(seg.0), self.rows[row].1.max(seg.1));
    }
}

/// [`OrgShape`] for one sub-tree root (`hierRoot`) or one children
/// container (`hierChild`).
///
/// This is why the org chart needs its own pass rather than
/// [`layout_composite`]/[`layout_linear`]: a node's position depends on
/// its own sub-tree's shape, which no constraint against the parent box
/// can state. Measure bottom-up here, then place top-down in
/// [`org_boxes`].
fn org_shape(nodes: &[PresNode], node: usize) -> OrgShape {
    let mut out = OrgShape::default();
    if nodes[node].pres_name.starts_with("hierRoot") {
        out.merge_at(0, (0, ORG_BOX_W));
        let containers = org_child_containers(nodes, node);
        let mut row = 1usize;
        let mut first_last: Option<(i64, i64)> = None;
        for c in containers {
            let shape = org_shape(nodes, c);
            for (i, &(l, r)) in shape.rows.iter().enumerate() {
                if l <= r {
                    out.merge_at(row + i, (l, r));
                }
            }
            // The first and last CHILD BOXES this container holds, which
            // is what the node above centres on.
            //
            // **Only a spreading container centres its parent.** A
            // hanging one does not: measured, `B2` sits at 573 with its
            // hanging `C3`/`C4` at 617, so the parent stays at the
            // column's left and the children are indented past it.
            // Centring over them instead moves the parent right by the
            // indent and drags the rest of the chart with it -- that was
            // worth +0.432 on this fixture before it was caught.
            let boxes: Vec<i64> = if org_hangs(nodes, &nodes[c].children) {
                Vec::new()
            } else {
                shape.child_x.iter().flatten().copied().collect()
            };
            if let (Some(&f), Some(&l)) = (boxes.first(), boxes.last()) {
                let e = first_last.get_or_insert((f, l));
                e.0 = e.0.min(f);
                e.1 = e.1.max(l);
            }
            row += shape.rows.len();
        }
        // **Centred over its first and last child BOX, not over the
        // sub-tree's extent.** Measured: `B1` sits at 255 in the export,
        // which is the midpoint of `C1`'s and `C2`'s own boxes (236 and
        // 447) and not of the contour those two span -- `C2`'s hanging
        // `D1`/`D2` reach 577, and centring on that puts `B1` 23px right
        // of where PowerPoint draws it. `A` over `{B1, B2}` is the same
        // story at 31px.
        out.own_left = first_last.map_or(0, |(f, l)| (f + l) / 2);
        out.merge_at(0, (out.own_left, out.own_left + ORG_BOX_W));
        out.rows[0] = (out.own_left, out.own_left + ORG_BOX_W);
        return out;
    }
    // a `hierChild`: pack its sub-trees, side by side or hanging
    let kids = &nodes[node].children;
    out.child_x = vec![None; kids.len()];
    out.child_row = vec![None; kids.len()];
    let hang = org_hangs(nodes, kids);
    let mut row = 0usize;
    for (i, &k) in kids.iter().enumerate() {
        if !nodes[k].pres_name.starts_with("hierRoot") {
            continue; // a `conn`: no space of its own
        }
        let shape = org_shape(nodes, k);
        let (dx, at) = if hang {
            (ORG_HANG_INDENT, row)
        } else {
            // Slide this sub-tree left until one of its rows would touch
            // what is already placed, keeping one gap.
            let mut dx = 0i64;
            for (j, &(l, _)) in shape.rows.iter().enumerate() {
                if let Some(&(_, prev_r)) = out.rows.get(j) {
                    if prev_r > i64::MIN {
                        dx = dx.max(prev_r + ORG_GAP - l);
                    }
                }
            }
            (dx, 0)
        };
        for (j, &(l, r)) in shape.rows.iter().enumerate() {
            if l <= r {
                out.merge_at(at + j, (l + dx, r + dx));
            }
        }
        out.child_x[i] = Some(shape.own_left + dx);
        out.child_row[i] = Some(at);
        if hang {
            row += shape.rows.len();
        }
    }
    out
}

/// Scale `units` by `box`'s own ratio to this node's measured size.
///
/// Every box this pass hands down is exactly its own measured size times
/// one scale, so recovering the scale from the box is exact at every
/// level rather than a value that has to be threaded through -- and at
/// the root, where the box IS the frame, taking the smaller of the two
/// ratios is what fits the tree inside it.
fn org_scale(box4: Box4, measured: (i64, i64)) -> (i64, i64) {
    let (_, _, bw, bh) = box4;
    if measured.0 <= 0 || measured.1 <= 0 {
        return (0, 1);
    }
    if bw * measured.1 <= bh * measured.0 {
        (bw, measured.0)
    } else {
        (bh, measured.1)
    }
}

/// `<dgm:param type="{name}" val="...">`'s `@val`, from the direct
/// children of one `dgm:alg` element.
fn alg_param(layout_tree: &RawTree, alg: usize, name: &str) -> Option<String> {
    let RawKind::Element { children, .. } = &layout_tree.node(alg).kind else {
        return None;
    };
    children.iter().copied().find_map(|c| {
        let RawKind::Element { name: n, .. } = &layout_tree.node(c).kind else {
            return None;
        };
        (local_tag(n) == b"param"
            && element_attr_utf8(layout_tree, c, b"type").as_deref() == Some(name))
        .then(|| element_attr_utf8(layout_tree, c, b"val"))
        .flatten()
    })
}

/// Every geometry constraint the whole layout definition declares *for*
/// the node named `name`, wherever it is declared.
///
/// ECMA puts a node's own size in an ANCESTOR's `constrLst`, keyed by
/// `for="ch"` (a direct child) or `for="des"` (any descendant), and
/// `list1` uses both: its root declares `w for="des" forName="parentText"`
/// for a grandchild and `h for="ch" forName="childText"` for a child, in
/// the same list. `dgm:layoutNode@name` is unique within a
/// `dgm:layoutDef`, so scanning the whole definition for the constraints
/// that *name* this node finds exactly the ones an ancestor walk would
/// have found — the same argument [`prim_font_sz_anywhere`] already makes,
/// and without a parent link the raw tree does not carry.
///
/// A `refType="w"`/`"h"` in such a constraint refers to the *declaring*
/// node's own dimension rather than the immediate parent's. This resolves
/// it against the immediate parent, which is exact for every supported
/// layout: every `for="des"` fraction in `list1` is declared on the root
/// `linear` node, and the intermediate `parentLin` rows are constrained to
/// `w="1.0 * w"` of that same root, so the two readings are the same
/// number. A layout where they differ is a disclosed narrowing, not a
/// silent one.
fn node_constraints(layout_tree: &RawTree, name: &str) -> Vec<Constr> {
    fn walk(tree: &RawTree, node: usize, name: &str, out: &mut Vec<Constr>) {
        let RawKind::Element {
            name: elem,
            children,
            ..
        } = &tree.node(node).kind
        else {
            return;
        };
        if local_tag(elem) == b"constrLst" {
            out.extend(constraints_in(tree, node, Some(name)));
            return;
        }
        for &c in children {
            walk(tree, c, name, out);
        }
    }
    let mut out = Vec::new();
    walk(layout_tree, layout_tree.root_index(), name, &mut out);
    // Plus whatever the node declares about ITSELF. `hList1`'s `parTx`
    // carries its whole height rule (`h <= 0.4 * w`) in its own list and
    // nowhere else, and reading only ancestors misses it entirely.
    if let Some(node) = layout_node_by_name(layout_tree, name) {
        if let Some(list) = direct_child_by_local(layout_tree, node, b"constrLst") {
            out.extend(constraints_in(layout_tree, list, None));
        }
    }
    out
}

/// The modelled `<dgm:constr>` children of one `dgm:constrLst`: those that
/// name `child` through `for="ch"`/`for="des"`, or — when `child` is
/// `None` — those a node declares about itself, with neither attribute.
///
/// `op="lte"`/`"gte"` are kept as bounds and applied by
/// [`resolved_extent`] or, for the sibling references it cannot see,
/// by [`layout_linear`]'s own sweep. Which bounds apply where is what
/// PowerPoint's exports settle, on three supported layouts at once:
///
///   - `hList1`'s `parTx` is bounded by `h <= 0.4 * w`, a reference to its
///     OWN width, and that bound is what sets its height — 805716 EMU
///     against a 2014291 EMU column in PowerPoint's own re-materialised
///     geometry, to the EMU.
///   - `BracketList+Icon`'s brace is `h >= h(bracket sibling)` twice
///     over, and that floor is what makes it 1407656 EMU rather than the
///     1287000 its own `0.55 * primFontSz` would give.
///   - `list1`'s `negativeSpace` is bounded by `h <= -0.82 * h(parentText)`
///     — a reference into a *sibling's* subtree, on the axis the `lin`
///     is stacking along rather than across it. PowerPoint ignores it:
///     its plain `h = -0.41 * primFontSz` is what gets drawn, visible as
///     the 1478520 EMU row pitch its own drawing part records.
fn constraints_in(layout_tree: &RawTree, list: usize, child: Option<&str>) -> Vec<Constr> {
    let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &c in children {
        let for_attr = element_attr_utf8(layout_tree, c, b"for");
        let for_name = element_attr_utf8(layout_tree, c, b"forName");
        match child {
            // A constraint an ancestor declares ABOUT a named descendant.
            Some(name) => {
                if !matches!(for_attr.as_deref(), Some("ch" | "des"))
                    || for_name.as_deref() != Some(name)
                {
                    continue;
                }
            }
            // A constraint a node declares about ITSELF: no `for`, no
            // `forName`. `hList1`'s `parTx` carries its whole height rule
            // this way and nowhere else.
            None => {
                if for_attr.is_some() || for_name.is_some() {
                    continue;
                }
            }
        }
        let op = match element_attr_utf8(layout_tree, c, b"op").as_deref() {
            Some("lte") => Some(Op::Lte),
            Some("gte") => Some(Op::Gte),
            // `equ` is an equality, so it assigns like a bare constraint.
            _ => None,
        };
        let Some(kind) = element_attr_utf8(layout_tree, c, b"type").and_then(constr_kind) else {
            continue;
        };
        let fact = element_attr_utf8(layout_tree, c, b"fact")
            .and_then(|f| f.parse::<f64>().ok())
            .unwrap_or(1.0);
        let ref_type = element_attr_utf8(layout_tree, c, b"refType");
        let ref_for_name = element_attr_utf8(layout_tree, c, b"refForName");
        let size = match ref_type.as_deref() {
            // A `refFor`/`refForName` beside `refType="primFontSz"` says
            // WHICH node's font size, not whose box -- and every geometry
            // constraint in `list1`, `hList1` and `BracketList+Icon`
            // carries one, so treating it as a box reference drops all of
            // them and every row comes out zero-high. Which node it names
            // is resolved once for the whole diagram; see
            // `geometry_prim_font_sz`.
            Some("primFontSz") => Size::Font { fact },
            // A `refFor`/`refForName` beside a geometry `refType` DOES
            // retarget the reference at another named node. Reading it as
            // a plain fraction of the parent instead is not a small error:
            // `list1` bounds its negative space by `-0.82 * h(parentText)`,
            // and taking that as -0.82 of the whole frame drives the row
            // cursor backwards and stacks all three rows on top of each
            // other.
            Some(t) if ref_for_name.is_some() => {
                let (Some(of), Some(k)) = (ref_for_name, constr_kind(t.to_owned())) else {
                    continue;
                };
                Size::Sibling { of, kind: k, fact }
            }
            // Otherwise a fraction of a box: the DECLARING node's, which
            // for a constraint an ancestor writes about a descendant is
            // the parent, and for one a node writes about itself is its
            // own.
            Some("w") if child.is_some() => Size::Frac {
                dim: RefDim::Width,
                fact,
            },
            Some("h") if child.is_some() => Size::Frac {
                dim: RefDim::Height,
                fact,
            },
            Some("w") => Size::SelfFrac {
                dim: RefDim::Width,
                fact,
            },
            Some("h") => Size::SelfFrac {
                dim: RefDim::Height,
                fact,
            },
            _ if element_attr_utf8(layout_tree, c, b"val").as_deref() == Some("INF") => Size::Inf,
            _ => continue,
        };
        out.push(Constr { kind, size, op });
    }
    out
}

/// `dgm:constr@type`/`@refType` -> the four geometry quantities this
/// module models. `None` for `primFontSz`, `secFontSz`, the six margin
/// types and everything else, which are read elsewhere ([`margin_emu`],
/// [`prim_font_sz_anywhere`]) or not at all.
fn constr_kind(t: String) -> Option<ConstrKind> {
    match t.as_str() {
        "w" => Some(ConstrKind::Width),
        "h" => Some(ConstrKind::Height),
        "t" => Some(ConstrKind::Top),
        "l" => Some(ConstrKind::Left),
        _ => None,
    }
}

/// The `dgm:layoutNode@name` of every layout node directly under `node`,
/// in document order — searching *through* the `dgm:forEach` and
/// `dgm:choose` wrappers a layout definition puts between a node and its
/// children, but never through a nested `dgm:layoutNode` (those are
/// grandchildren).
fn child_layout_node_names(layout_tree: &RawTree, node: usize) -> Vec<String> {
    fn walk(tree: &RawTree, node: usize, out: &mut Vec<String>) {
        let RawKind::Element { children, .. } = &tree.node(node).kind else {
            return;
        };
        for &c in children {
            let RawKind::Element { name, .. } = &tree.node(c).kind else {
                continue;
            };
            match local_tag(name) {
                b"layoutNode" => {
                    if let Some(n) = element_attr_utf8(tree, c, b"name") {
                        out.push(n);
                    }
                }
                b"forEach" | b"choose" | b"if" | b"else" => walk(tree, c, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(layout_tree, node, &mut out);
    out
}

/// Where a `lin` node puts a stack shorter than its own box: its
/// `vertAlign` when stacking vertically, `horzAlign` when horizontally.
fn linear_align(layout_tree: &RawTree, name: &str, axis: Axis) -> LinAlign {
    let param = match axis {
        Axis::Horizontal => "horzAlign",
        Axis::Vertical => "vertAlign",
    };
    match layout_param(layout_tree, name, param).as_deref() {
        Some("l" | "t") => LinAlign::Start,
        Some("r" | "b") => LinAlign::End,
        _ => LinAlign::Center,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinAlign {
    Start,
    Center,
    End,
}

/// `<dgm:layoutNode name="{name}">/dgm:alg/dgm:param[@type="{ty}"]@val`.
fn layout_param(layout_tree: &RawTree, name: &str, ty: &str) -> Option<String> {
    let node = layout_node_by_name(layout_tree, name)?;
    let alg = find_first_by_local_name(layout_tree, node, b"alg")?;
    alg_param(layout_tree, alg, ty)
}

/// The horizontal alignment a `dgm:alg type="tx"` node gives text that
/// authors none of its own.
///
/// The `tx` algorithm has two separate alignment parameters and which
/// one applies is decided by the node's own `dgm:presOf@axis`:
/// `desTxLTRAlign` (default `l`) for a node showing **descendant** text,
/// `parTxLTRAlign` (default `ctr`) for anything else. Every verified
/// layout confirms the split against PowerPoint's own output:
/// `BracketList+Icon`'s `parTx` (`axis="self"`, explicit
/// `parTxLTRAlign="r"`) comes back `algn="r"` and its `desTx`
/// (`axis="des"`, no param) comes back `algn="l"`; `list1`'s `parentText`
/// (`axis="self"`, `parTxLTRAlign="l"`) comes back `algn="l"`; and every
/// `hList3` and `hList1` label — `axis="self"` and the compound
/// `axis="ch desOrSelf"`, neither of them a plain `des` — comes back
/// centred.
fn tx_align(layout_tree: &RawTree, name: &str) -> AlignKind {
    let Some(node) = layout_node_by_name(layout_tree, name) else {
        return AlignKind::Center;
    };
    let descendant_text = direct_child_by_local(layout_tree, node, b"presOf")
        .and_then(|p| element_attr_utf8(layout_tree, p, b"axis"))
        .as_deref()
        == Some("des");
    let param = find_first_by_local_name(layout_tree, node, b"alg").and_then(|alg| {
        alg_param(
            layout_tree,
            alg,
            if descendant_text {
                "desTxLTRAlign"
            } else {
                "parTxLTRAlign"
            },
        )
    });
    match param.as_deref() {
        Some("l") => AlignKind::Left,
        Some("r") => AlignKind::Right,
        Some("just") => AlignKind::Justify,
        Some("ctr") => AlignKind::Center,
        _ if descendant_text => AlignKind::Left,
        _ => AlignKind::Center,
    }
}

/// The `PathKind` for the layout node called `name`, from its own
/// `<dgm:shape @type>` through the one shared preset table
/// ([`crate::shape_kind::preset_name_kind`]), plus the flattened outline
/// for a preset that has no `PathKind` of its own.
///
/// `None` — paint nothing at all — for a preset name the table does not
/// recognise. [`crate::shape_kind::preset_name_kind`] answers `Rect` for
/// anything unknown, which is the right *fallback* for a `dsp:sp` whose
/// geometry PowerPoint already resolved but the wrong one here: this
/// module is deciding what to draw, and drawing a rectangle where
/// PowerPoint draws a `leftBrace` is a confidently wrong diagram. The
/// test is deliberately "the table returned `Rect` for something not
/// literally named `rect`", so a preset that genuinely *is* a rectangle
/// under another name (`flowChartProcess`) is withheld too — an error in
/// the conservative direction, and one no verified layout reaches.
///
/// A node with no `dgm:shape` at all, or one with no `@type`, keeps
/// `Rect` — the same honest default the drawing-part path documents for
/// an absent `a:prstGeom`.
fn shape_kind(
    layout_tree: &RawTree,
    name: &str,
    r#box: Box4,
) -> Option<(PathKind, Option<CustomPath>)> {
    let Some(shape) = layout_shape(layout_tree, name) else {
        return Some((PathKind::Rect, None));
    };
    let Some(prst) = element_attr_utf8(layout_tree, shape, b"type") else {
        return Some((PathKind::Rect, None));
    };
    if prst == "leftBrace" {
        // `leftBrace` has no `PathKind` of its own: it paints as this
        // shape's own `CustomPolygon`, which only `diagram_paint_additions`
        // can key, because that variant indexes the `custom_paths` side
        // table by an `ObjectId` not assigned until then. `PathKind::Rect`
        // here is inert -- `ResolvedDiagramShape::custom_path` takes
        // precedence wherever it is `Some`, and that field's own doc
        // comment records the contract.
        return left_brace_polyline(layout_tree, shape, r#box)
            .map(|path| (PathKind::Rect, Some(path)));
    }
    match crate::shape_kind::preset_name_kind(&prst, "") {
        PathKind::Rect if prst != "rect" => None,
        kind => Some((kind, None)),
    }
}

/// `<dgm:layoutNode name="{name}">/dgm:shape@hideGeom="1"` — ECMA's "this
/// node positions something but paints nothing".
fn shape_hide_geom(layout_tree: &RawTree, name: &str) -> bool {
    layout_shape(layout_tree, name)
        .and_then(|s| element_attr_utf8(layout_tree, s, b"hideGeom"))
        .as_deref()
        == Some("1")
}

/// `<dgm:layoutNode name="{name}">/dgm:shape@zOrderOff`, `0` when absent.
fn shape_z_order_off(layout_tree: &RawTree, name: &str) -> i64 {
    layout_shape(layout_tree, name)
        .and_then(|s| element_attr_utf8(layout_tree, s, b"zOrderOff"))
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
}

/// The `dgm:shape` of the layout node called `name`, searching through the
/// `dgm:choose`/`dgm:if` wrapper `BracketList+Icon` puts around its brace
/// but never into a nested `dgm:layoutNode`, whose shape belongs to that
/// node rather than this one.
fn layout_shape(layout_tree: &RawTree, name: &str) -> Option<usize> {
    fn walk(tree: &RawTree, node: usize) -> Option<usize> {
        let RawKind::Element { children, .. } = &tree.node(node).kind else {
            return None;
        };
        children.iter().find_map(|&c| {
            let RawKind::Element { name: n, .. } = &tree.node(c).kind else {
                return None;
            };
            match local_tag(n) {
                b"shape" => Some(c),
                b"choose" | b"if" | b"else" => walk(tree, c),
                _ => None,
            }
        })
    }
    walk(layout_tree, layout_node_by_name(layout_tree, name)?)
}

/// How many straight segments each of `leftBrace`'s four quarter-arcs is
/// flattened into. At this fixture's 32x147 device-pixel brace the
/// horizontal radius is 16px, so the worst-case sagitta is
/// `r * (1 - cos(90/8/2 deg))` = 0.08px — under a tenth of a pixel, and
/// well inside the rasteriser's own antialiasing.
const BRACE_ARC_SEGMENTS: usize = 8;

/// ECMA-376's `leftBrace` preset, evaluated for one box and flattened
/// into the stroke-only open polyline [`PathKind::CustomPolygon`]
/// already paints for a callout's leader line.
///
/// The preset is two `a:lnTo`s and four quarter `a:arcTo`s, and its
/// guide list is followed literally:
///
/// ```text
/// a2 = pin 0 adj2 100000     y1 = ss * a1 / 100000
/// q3 = min(100000-a2, a2)/2  y3 = h * a2 / 100000
/// maxAdj1 = q3 * h / ss      y4 = y3 + y1
/// a1 = pin 0 adj1 maxAdj1    ss = min(w, h),  wd2 = w/2
/// ```
///
/// with the path `(r,b)` -> arc -> `(hc,y4)` -> arc -> arc ->
/// `(hc,y1)` -> arc -> `(r,t)`. Each `a:arcTo` is resolved the way
/// ECMA defines it: the ellipse centre is placed so the current point
/// sits at `stAng` on radii `(wR, hR)`, then the sweep runs to
/// `stAng + swAng`.
///
/// **Checked landmark by landmark against PowerPoint's own export of
/// this fixture** rather than trusted from the algebra: at `adj1=0.35`
/// in a 32x147px box that puts the tip on the box's left edge at
/// mid-height, both stems on the vertical centre line `hc` (x 336 in
/// the export, where the brace's own stroke reads x 335..337), and both
/// ends on the box's top-right and bottom-right corners (x 352, the
/// rightmost brace ink in the export).
///
/// `dgm:adj@val` is a **fraction** where DrawingML's `a:gd` is per
/// 100000: this layout's `val="0.35"` is the `adj1="35000"` PowerPoint
/// writes into the `a:prstGeom` when it re-materialises the drawing
/// part.
fn left_brace_polyline(layout_tree: &RawTree, shape: usize, r#box: Box4) -> Option<CustomPath> {
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (r#box.2 as f64, r#box.3 as f64);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let adj = |idx: &str, default: f64| -> f64 {
        direct_child_by_local(layout_tree, shape, b"adjLst")
            .and_then(|lst| {
                let RawKind::Element { children, .. } = &layout_tree.node(lst).kind else {
                    return None;
                };
                children
                    .iter()
                    .copied()
                    .find(|&c| element_attr_utf8(layout_tree, c, b"idx").as_deref() == Some(idx))
            })
            .and_then(|c| element_attr_utf8(layout_tree, c, b"val"))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(default, |v| v * 100_000.0)
    };
    let a2 = adj("2", 50_000.0).clamp(0.0, 100_000.0);
    let ss = w.min(h);
    let q2 = (100_000.0 - a2).min(a2);
    let max_adj1 = q2 / 2.0 * h / ss;
    let a1 = adj("1", 8_333.0).clamp(0.0, max_adj1);
    let (y1, y3) = (ss * a1 / 100_000.0, h * a2 / 100_000.0);
    let (y4, wd2) = (y3 + y1, w / 2.0);

    // group8 moved `CustomPolygon`'s vertices out of the kind and into
    // the `CustomPath` side table, where they are a `Vec` rather than a
    // fixed `CUSTOM_POLYGON_MAX_POINTS` array -- so this accumulates
    // directly and keeps its own count for the contour `len`.
    let mut pts: Vec<(i32, i32)> = Vec::new();
    let mut n = 0usize;
    let mut push = |x: f64, y: f64, n: &mut usize| {
        #[allow(clippy::cast_possible_truncation)]
        {
            pts.push((
                (x / w * 100_000.0).round() as i32,
                (y / h * 100_000.0).round() as i32,
            ));
        }
        *n += 1;
    };
    // `(cx, cy, start_deg, sweep_deg)` — the four arcs, each already
    // resolved to its own centre by the rule above, in path order.
    let arcs = [
        (w, h - y1, 90.0f64, 90.0f64),
        (0.0, y4, 0.0, -90.0),
        (0.0, y3 - y1, 90.0, -90.0),
        (w, y1, 180.0, 90.0),
    ];
    push(w, h, &mut n); // moveTo (r, b)
    for (i, &(cx, cy, start, sweep)) in arcs.iter().enumerate() {
        // The two `a:lnTo`s sit between arcs 1-2 and 3-4.
        if i == 1 {
            push(wd2, y4, &mut n);
        } else if i == 3 {
            push(wd2, y1, &mut n);
        }
        for s in 1..=BRACE_ARC_SEGMENTS {
            #[allow(clippy::cast_precision_loss)]
            let t = s as f64 / BRACE_ARC_SEGMENTS as f64;
            let a = (start + sweep * t).to_radians();
            push(cx + wd2 * a.cos(), cy + y1 * a.sin(), &mut n);
        }
    }
    let contours = vec![xenon_raster::scene::CustomContour {
        // `len` is a `u32` in the side-table representation.
        len: u32::try_from(n).ok()?,
        sub: 0,
        // The preset's own second `<a:path fill="none">` -- the brace is
        // a stroke and nothing else, which is also why its style label
        // carries `a:fillRef@idx="0"`.
        fill: xenon_raster::scene::PathFillMode::None,
        stroke: true,
        // Open: the first and last points are the box's bottom-right and
        // top-right corners, and a closing edge between them would draw
        // a line down the brace's open side that PowerPoint does not.
        closed: false,
    }];
    Some(CustomPath { pts, contours })
}

/// The font size for the shape named `pres_name`, in hundredths of a
/// point, or `None` when the layout declares no `primFontSz` for it.
///
/// PowerPoint starts from the declared `primFontSz` and shrinks until
/// the text fits its box, down to the `dgm:rule type="primFontSz"
/// val="5"` floor. The bound it shrinks against is the **same** line
/// model [`text_height_requirement_emu`] sizes a text-driven box with,
/// and [`crate::render::diagram_shape_glyph_runs`] paints text with:
/// `n_lines * lnSpc * (winAscent + winDescent) * size` plus the layout's
/// own `tMarg`/`bMarg`, all of which are themselves multiples of the
/// size being solved for — so the fit is one division by a factor, and
/// the answer is **floored to a whole point**.
///
/// **Measured, not assumed.** Driving `lo_sd_table-list`'s graphic frame
/// through six extents and reading back the `sz` PowerPoint itself wrote
/// into the drawing part it re-materialises:
///
/// ```text
///   roof box   this bound   PowerPoint   floor   round
///    48.0pt      28.258        28pt        28      28
///    72.0pt      42.387        42pt        42      42
///    84.0pt      49.452        49pt        49      49
///    96.0pt      56.516        56pt        56      57  <- round is wrong
///   108.0pt      63.581        63pt        63      64  <- round is wrong
///   120.0pt      70.645        65pt (capped at the declared primFontSz)
///   144.0pt      84.774        65pt (capped)
/// ```
///
/// Seven for seven on `floor`, and the declared-size cap confirmed
/// twice.
///
/// Still no glyph is measured, so a run too *wide* for its box is not
/// shrunk (PowerPoint drops 65pt to 19pt for a ten-digit label) — see
/// the module doc comment. The margins this divides by are read through
/// [`margin_emu`]'s own factors rather than its EMU, because the fit is
/// an equation in the FACTORS: they are themselves multiples of the very
/// size being solved for.
fn fit_font_size_centipt(
    layout_tree: &RawTree,
    pres_name: &str,
    box_h_emu: i64,
    lines: i64,
) -> Option<i32> {
    // `primFontSz` for a node is declared by an ANCESTOR of it, as
    // `for="ch"`/`for="des"` plus `forName="<this node>"` -- both forms
    // appear in `hList3`. `dgm:layoutNode@name` is unique within a
    // `dgm:layoutDef`, so the constraint that names this node is unique
    // too, and scanning the whole definition for it finds exactly the
    // one an ancestor walk would have found -- without needing a parent
    // link the raw tree does not carry.
    let declared = prim_font_sz_anywhere(layout_tree, pres_name)?;
    #[allow(clippy::cast_precision_loss)]
    let box_h_pt = box_h_emu as f64 / EMU_PER_POINT;
    let Some((asc, desc)) = win_ascent_descent_ratios_pct1000(CARLITO_REGULAR) else {
        return None;
    };
    // Per point of the size being solved for: two margins plus one line
    // box per paragraph. Only a `primFontSz`-referenced margin scales
    // with the size; one expressed as a fraction of a box does not, and
    // is not part of this equation (no verified layout has one on a
    // vertical side).
    #[allow(clippy::cast_precision_loss)]
    let per_pt = font_margin_fact(layout_tree, pres_name, b"tMarg")
        + font_margin_fact(layout_tree, pres_name, b"bMarg")
        + (lines.max(1) as f64) * 0.9 * ((asc + desc) as f64 / 100_000.0);
    if per_pt <= 0.0 {
        return None;
    }
    let fitted = (box_h_pt / per_pt).floor().min(declared).max(5.0);
    #[allow(clippy::cast_possible_truncation)]
    Some((fitted * 100.0).round() as i32)
}

/// The `@fact` of a margin constraint expressed as a multiple of
/// `primFontSz`, i.e. the part of [`margin_emu`] that scales with the
/// size — `0.0` for a margin that does not (an absolute one, or a
/// fraction of a box), and [`DEFAULT_TX_SIDE_MARGIN_FACT`] for an
/// undeclared `lMarg`/`rMarg`.
fn font_margin_fact(layout_tree: &RawTree, name: &str, side: &[u8]) -> f64 {
    let Some(c) = margin_constr(layout_tree, name, side) else {
        return if side == b"lMarg" || side == b"rMarg" {
            DEFAULT_TX_SIDE_MARGIN_FACT
        } else {
            0.0
        };
    };
    if element_attr_utf8(layout_tree, c, b"refType").as_deref() != Some("primFontSz") {
        return 0.0;
    }
    element_attr_utf8(layout_tree, c, b"fact")
        .and_then(|f| f.parse::<f64>().ok())
        .unwrap_or(1.0)
}

/// The `val` of the one `<dgm:constr type="primFontSz" forName="{name}"
/// val="...">` anywhere in the layout definition.
///
/// A constraint carrying a literal `val` gives its value directly. A
/// constraint carrying `refType="primFontSz" refForName="<other>"
/// op="equ"` instead -- "the same size that other node got" -- is
/// followed to that other node, which is how `hList3` gives every
/// `pillarX` the size it declared once for `pillar1`. Without that hop
/// `pillarX` resolves no size at all and its text renders at the
/// engine's default while `pillar1`'s renders at 65pt, which is exactly
/// what the first render of this fixture showed.
///
/// `depth` bounds the reference chain so a file whose constraints
/// reference each other in a cycle terminates with `None` rather than
/// recursing forever.
fn prim_font_sz_anywhere(layout_tree: &RawTree, for_name: &str) -> Option<f64> {
    prim_font_sz_resolved(layout_tree, for_name, 4)
}

fn prim_font_sz_resolved(layout_tree: &RawTree, for_name: &str, depth: u8) -> Option<f64> {
    if depth == 0 {
        return None;
    }
    let found = find_prim_font_sz_constr(layout_tree, layout_tree.root_index(), for_name)?;
    if let Some(v) = element_attr_utf8(layout_tree, found, b"val").and_then(|v| v.parse::<f64>().ok())
    {
        return Some(v);
    }
    if element_attr_utf8(layout_tree, found, b"refType").as_deref() != Some("primFontSz") {
        return None;
    }
    let target = element_attr_utf8(layout_tree, found, b"refForName")?;
    prim_font_sz_resolved(layout_tree, &target, depth - 1)
}

/// The `<dgm:constr type="primFontSz" forName="{for_name}">` node itself,
/// wherever in the layout definition it is declared.
fn find_prim_font_sz_constr(tree: &RawTree, node: usize, for_name: &str) -> Option<usize> {
    let RawKind::Element { name, children, .. } = &tree.node(node).kind else {
        return None;
    };
    if local_tag(name) == b"constr"
        && element_attr_utf8(tree, node, b"type").as_deref() == Some("primFontSz")
        && element_attr_utf8(tree, node, b"forName").as_deref() == Some(for_name)
    {
        return Some(node);
    }
    children
        .iter()
        .find_map(|&c| find_prim_font_sz_constr(tree, c, for_name))
}

/// `<dgm:styleLbl name="{lbl}">`'s color in the list named `list`
/// (`fillClrLst`/`linClrLst`/`txFillClrLst`), resolved through the same
/// [`resolve_scheme_color_name`] + [`apply_color_transforms`] chain every
/// other color in this engine goes through.
///
/// The entry is chosen by this shape's own `dgm:prSet@presStyleIdx`,
/// wrapped modulo the list's length — ECMA's `meth="repeat"`, which is
/// what every supported layout authors. `hList3`'s, `list1`'s and
/// `BracketList+Icon`'s lists each hold a single color, so every index
/// lands on it and nothing changes; `hList1`'s hold five
/// (accent2..accent6) and its three columns carry indices 0, 1 and 2,
/// which is exactly the red/green/purple PowerPoint's own export shows.
/// `meth="cycle"` and `meth="span"`, which interpolate across the list
/// rather than repeating it, are **not** implemented and would resolve
/// wrongly here; no layout on [`SUPPORTED_LAYOUT_URIS`] uses either.
fn style_label_color(
    colors_tree: &RawTree,
    lbl: &str,
    list: &[u8],
    idx: usize,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let node = style_label_node(colors_tree, lbl)?;
    let lst = direct_child_by_local(colors_tree, node, list)?;
    let RawKind::Element { children, .. } = &colors_tree.node(lst).kind else {
        return None;
    };
    if children.is_empty() {
        return None;
    }
    let pick = *children.get(idx % children.len())?;
    let span = colors_tree.bytes(colors_tree.node(pick).span);
    resolve_color_span(std::str::from_utf8(span).ok()?, clr_map, scheme)
}

/// `<dgm:styleLbl name="{lbl}">/dgm:style/a:fontRef`'s own color child,
/// the fallback text color when `colors1.xml` names none.
fn style_label_font_color(
    quick_style_tree: &RawTree,
    lbl: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let node = style_label_node(quick_style_tree, lbl)?;
    let style = direct_child_by_local(quick_style_tree, node, b"style")?;
    let font_ref = direct_child_by_local(quick_style_tree, style, b"fontRef")?;
    let span = quick_style_tree.bytes(quick_style_tree.node(font_ref).span);
    resolve_color_span(std::str::from_utf8(span).ok()?, clr_map, scheme)
}

/// `<dgm:styleLbl name="{lbl}">/dgm:style/a:fillRef@idx`. `Some(0)` is
/// ECMA's "no fill" style-matrix slot — the fill-side twin of
/// [`style_label_line_ref_idx`].
fn style_label_fill_ref_idx(quick_style_tree: &RawTree, lbl: &str) -> Option<i64> {
    let node = style_label_node(quick_style_tree, lbl)?;
    let style = direct_child_by_local(quick_style_tree, node, b"style")?;
    let fill_ref = direct_child_by_local(quick_style_tree, style, b"fillRef")?;
    element_attr_utf8(quick_style_tree, fill_ref, b"idx")?
        .parse::<i64>()
        .ok()
}

/// `<dgm:styleLbl name="{lbl}">/dgm:style/a:lnRef@idx`. `Some(0)` is
/// ECMA's "no line" style-matrix slot.
fn style_label_line_ref_idx(quick_style_tree: &RawTree, lbl: &str) -> Option<i64> {
    let node = style_label_node(quick_style_tree, lbl)?;
    let style = direct_child_by_local(quick_style_tree, node, b"style")?;
    let ln_ref = direct_child_by_local(quick_style_tree, style, b"lnRef")?;
    element_attr_utf8(quick_style_tree, ln_ref, b"idx")?
        .parse::<i64>()
        .ok()
}

/// `<dgm:styleLbl name="{lbl}">` in a colors or quickStyle part. Both
/// parts key their entries the same way, so one lookup serves both.
fn style_label_node(tree: &RawTree, lbl: &str) -> Option<usize> {
    fn walk(tree: &RawTree, node: usize, lbl: &str) -> Option<usize> {
        let RawKind::Element {
            name: elem,
            children,
            ..
        } = &tree.node(node).kind
        else {
            return None;
        };
        if local_tag(elem) == b"styleLbl"
            && element_attr_utf8(tree, node, b"name").as_deref() == Some(lbl)
        {
            return Some(node);
        }
        children.iter().find_map(|&c| walk(tree, c, lbl))
    }
    walk(tree, tree.root_index(), lbl)
}

/// One color element's raw span -> a resolved color, through
/// [`color_ref_in`]'s existing grammar (base color plus its ordered
/// `a:tint`/`a:shade`/`a:alpha`/... transform chain) and the same
/// [`apply_color_transforms`] every other color site uses.
///
/// A `phClr` — the style-matrix placeholder — resolves to `None` here
/// rather than to a fabricated color: in a diagram the real color always
/// comes from `colors1.xml`, and a `phClr` reaching this function means
/// the caller asked the wrong part.
pub(crate) fn resolve_color_span(span: &str, clr_map: &ClrMap, scheme: &ColorScheme) -> Option<ResolvedColor> {
    let r#ref = color_ref_in(span)?;
    let base = match &r#ref.base {
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
        FillColorRef::Srgb(rgb) => *rgb,
    };
    let ops: Vec<ColorTransformOp> = r#ref.transforms.clone();
    Some(apply_color_transforms((base.r, base.g, base.b), &ops))
}
