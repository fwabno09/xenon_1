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
//! the three supported layouts needed something the previous one did not:
//! `list1` a negative gap, a `hideGeom` spacer and a `zOrderOff`;
//! `hList1` a bound against a node's own width, references between
//! siblings, a shrink-wrapping container and a colour cycle. `orgChart1`
//! needs the whole `hierRoot`/`hierChild`/`conn` family on top. Accepting
//! a layout on an algorithm-name match would put its shapes in
//! confidently wrong places. A blank frame is an obvious failure; a wrong
//! diagram looks authoritative, so the gate refuses by default and
//! `real_world_lo_sd_smartart_org_chart2_is_refused_rather_than_laid_out_wrongly`
//! pins that refusal on a real file.
//!
//! # Disclosed gap: text size
//!
//! `hList3` sizes text through `dgm:constr type="primFontSz"` (65pt there)
//! plus a `dgm:rule type="primFontSz" val="5"` that lets PowerPoint shrink
//! the run until it fits its box — real autofit, resolved iteratively
//! against the box's own margins, which are themselves `0.3 *
//! primFontSz`. This module implements the *constraint* half of that
//! ([`fit_font_size_centipt`]) and not the metric half: it never measures
//! a glyph. Measured against PowerPoint's own export of that fixture, it
//! lands the pillars' 65pt exactly and the roof at 53pt where PowerPoint
//! chose about 47pt. Text is ~1.7% of that slide's pixels, the boxes it
//! sits in are exact, and no other approximation there is load-bearing —
//! see this module's own e2e test, which pins the four box rectangles and
//! their fills against PowerPoint and deliberately does not pin glyphs.
//!
//! `list1` sidesteps the question: every one of its runs authors an
//! explicit `a:rPr@sz` under `dgm:prSet@custT="1"`, and an authored size
//! already wins over anything the layout's constraints would choose.
//!
//! # `primFontSz` as a length
//!
//! A length constraint may be a multiple of `primFontSz` rather than of
//! the parent box — `list1`'s three row heights all are. Two things about
//! that are measured rather than assumed, and both are load-bearing to
//! within a pixel; [`FONT_UNIT_EMU`] and [`solve_font_emu`] carry the
//! evidence:
//!
//!   - **One `primFontSz` unit is 36000 EMU (one millimetre) as a length**,
//!     not the 12700 a point is worth.
//!   - **The `dgm:rule type="primFontSz"` search is over whole units, and
//!     shrinks only.** `list1` needs 37 where filling its frame exactly
//!     would take 37.755; 37 is what PowerPoint used, and it puts all six
//!     of that fixture's outlined-box edges within half a pixel of
//!     PowerPoint's own export. `hList1` is the other side of the same
//!     rule: its column is 384px in a 462px frame, already fits at the
//!     declared 65, and nothing moves.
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
use xenon_raster::scene::PathKind;
use xenon_xml::rawtree::{RawKind, RawTree};

use xenon_model::tree::{AlignKind, AnchorKind};

use crate::diagram::{
    direct_child_by_local, element_attr_utf8, find_first_by_local_name, local_tag,
    outer_shadow_in_diagram_sp_pr, read_txbody_paragraphs, DiagramParagraph, DiagramRun,
    ResolvedDiagramShape,
};
use crate::text::TextInsets;
use crate::theme::{color_ref_in, resolve_scheme_color_name, ClrMap, ColorScheme, FillColorRef};

/// Every `dgm:layoutDef@uniqueId` this module is verified against, each
/// against PowerPoint's own COM export of a real file in `Test_Examples`.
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
];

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

/// One `dgm:constr` narrowed to the forms `hList3` and `list1` use: a
/// size or an edge offset, expressed against one of the parent's own two
/// dimensions or against the diagram's own resolved `primFontSz`.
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
    /// sets its height: PowerPoint's export of
    /// `lo_sd_fill-color-list.pptx` puts it at 84px against a 211.6px
    /// column, and halving the frame's width in a rewritten copy moves it
    /// to 42px against 105.8.
    SelfFrac { dim: RefDim, fact: f64 },
    /// `@refFor="ch" @refForName="X"` — `fact` times sibling `X`'s own
    /// resolved size or offset. `hList1` uses it twice: its inter-column
    /// `space` is `0.14 * w(composite)`, and its body band's top edge is
    /// `h(parTx)`, i.e. it starts exactly where the header ends.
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
    /// one rounded rectangle; see [`natural_size_along`].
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// `linDir="fromL"`/`"fromR"`, and ECMA's own default.
    Horizontal,
    /// `linDir="fromT"`/`"fromB"`.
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
    /// `lin` — children are laid end to end along one axis. `hList3`
    /// gives every child the same `w`/`h` constraints, so this
    /// implements the equal-division case only; see [`layout_children`].
    Linear,
    /// `tx` — a leaf that shows text. No children to place.
    Text,
    /// `sp` — a leaf that is pure shape/space. No children, no text.
    Space,
}

/// Everything this module needs out of the four diagram parts, resolved
/// into one shape per drawable presentation node.
///
/// `frame_ext_emu` is the `p:graphicFrame`'s own `a:ext` — the box the
/// root `composite` node fills, and the thing every `refType="w"`/`"h"`
/// fraction below is ultimately a fraction of. Returned boxes are
/// **frame-relative**, the same convention
/// [`ResolvedDiagramShape::off_emu`] already documents for the drawing
/// part's own `a:xfrm`, so the caller anchors them identically.
///
/// Returns an empty vector — never a partial or approximated diagram —
/// when the layout is not on [`SUPPORTED_LAYOUT_URIS`], when any node uses an
/// algorithm or constraint this module does not implement, or when the
/// data part carries no presentation tree at all.
pub(crate) fn synthesize_diagram_shapes(
    data_tree: &RawTree,
    layout_tree: &RawTree,
    colors_tree: &RawTree,
    quick_style_tree: &RawTree,
    frame_ext_emu: (i64, i64),
    clr_map: &ClrMap,
    scheme: &ColorScheme,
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
    let mut placed: Vec<(usize, Box4)> = Vec::new();
    if !layout_children(
        layout_tree,
        &nodes,
        root,
        (0, 0, frame_ext_emu.0, frame_ext_emu.1),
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
    // erases half of every rounded rectangle on the slide.
    placed.sort_by_key(|&(idx, _)| shape_z_order_off(layout_tree, &nodes[idx].pres_name));

    let mut out = Vec::new();
    for (idx, r#box) in placed {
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
        let idx = node.style_idx;
        let fill = style_label_color(colors_tree, lbl, b"fillClrLst", idx, clr_map, scheme);
        // `quickStyle1.xml`'s `a:lnRef@idx="0"` is ECMA's "no line" slot.
        // `hList3` uses it for `dkBgShp` (the roof and base bands, which
        // really do paint edge to edge with no outline) and `idx="2"` for
        // `node1`, so this single check is what keeps the roof from
        // gaining an outline PowerPoint does not draw.
        let line = if style_label_line_ref_idx(quick_style_tree, lbl) == Some(0) {
            None
        } else {
            style_label_color(colors_tree, lbl, b"linClrLst", idx, clr_map, scheme)
        };
        // Text color: `colors1.xml`'s own `dgm:txFillClrLst` when it names
        // one, else `quickStyle1.xml`'s `a:fontRef` child color. `hList3`
        // authors the first for `dkBgShp` and the second for `node1`, so
        // both paths are exercised by the one fixture.
        let text_color = style_label_color(colors_tree, lbl, b"txFillClrLst", idx, clr_map, scheme)
            .or_else(|| style_label_font_color(quick_style_tree, lbl, clr_map, scheme));

        let sz = fit_font_size_centipt(layout_tree, &node.pres_name, r#box.3);
        let paragraphs = node
            .paragraphs
            .iter()
            .map(|para| DiagramParagraph {
                align: para.align,
                line_spacing_pct1000: para.line_spacing_pct1000,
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
            // Every `hList3` node declares `<dgm:shape type="rect">`;
            // `list1`'s `parentText` declares `type="roundRect"`, and
            // PowerPoint's own export of that fixture really does draw
            // rounded corners. The type is read through the one shared
            // preset table rather than assumed, so a layout node that
            // declares none paints the same honest `Rect` default the
            // drawing-part path already uses. `dgm:shape` carries no
            // `a:avLst`, so `roundRect` takes ECMA's own default corner
            // guide (16667), exactly as an absent `<a:avLst>` does for an
            // ordinary `p:sp`.
            kind: shape_path_kind(layout_tree, &node.pres_name),
            fill,
            fill_image_bytes: None,
            fill_image_grayscale: false,
            gradient: None,
            line,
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
            // **`anchor: Center`, and the four margins left at ECMA's own
            // defaults.** Every `hList3` text node declares `<dgm:alg
            // type="tx"/>` with no `dgm:param` children at all, and the
            // `tx` algorithm's own defaults are `txAnchorVert="mid"` /
            // `parTxLTRAlign="ctr"` -- which is exactly what PowerPoint's
            // own export of this fixture shows (all three labels centered
            // both ways in their bands) and exactly what PowerPoint bakes
            // into `a:bodyPr@anchor="ctr"` on every `dsp:sp` it generates
            // for the decks that DO ship a drawing part.
            //
            // The layout's own `lMarg`/`rMarg`/`tMarg`/`bMarg`
            // constraints (`refType="primFontSz" fact="0.3"` on all four)
            // are deliberately NOT read: a centered anchor places text at
            // `tIns + (h - tIns - bIns - block)/2`, which for any
            // `tIns == bIns` is just `(h - block)/2` -- the margins
            // cancel exactly, horizontally too. Reading them would change
            // no pixel on any fixture, so they stay unread rather than
            // becoming an unverifiable computation.
            text_insets: TextInsets {
                anchor: AnchorKind::Center,
                ..TextInsets::default()
            },
            paragraphs,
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
                // horizontal alignment of the `dgm:alg type="tx"` of the
                // layout node showing it. `hList3` authors no `dgm:param`
                // at all, so its labels take the `tx` algorithm's own
                // default of `ctr` — which is exactly what PowerPoint's
                // export of that fixture shows. `list1`'s `parentText`
                // authors `parTxLTRAlign="l"`, and PowerPoint's export of
                // *that* fixture puts every label hard against the left
                // inset of its rounded rectangle.
                //
                // The 90% line spacing is a default of the same kind: a
                // `dgm:t` authors no `a:lnSpc` either, and PowerPoint's
                // own diagram engine puts `<a:spcPct val="90000"/>` on
                // every paragraph of every drawing part it generates
                // ([`DiagramParagraph::line_spacing_pct1000`]). Confirmed
                // on `hList3`: at 90% the `ctr`-anchored 65pt pillar
                // label's baseline lands within 0.3px of PowerPoint's own
                // export, where 100% lands 5px low.
                let align = text_align(layout_tree, &nodes[d].pres_name);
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
/// `(node index, box)` for `parent` itself and everything under it.
///
/// Returns `false` — refusing the whole diagram — the moment any node
/// uses an algorithm or a constraint form this module does not implement.
/// The caller discards a partial result rather than painting it.
fn layout_children(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent: usize,
    parent_box: Box4,
    font_emu: i64,
    out: &mut Vec<(usize, Box4)>,
) -> bool {
    out.push((parent, parent_box));
    let kids = &nodes[parent].children;
    if kids.is_empty() {
        return true;
    }
    let Some(alg) = layout_alg(layout_tree, &nodes[parent].pres_name) else {
        return false;
    };
    let mut font_emu = font_emu;
    let boxes: Vec<Box4> = match alg {
        Alg::Text | Alg::Space => return false, // a leaf algorithm with children: unmodelled
        Alg::Composite => layout_composite(layout_tree, nodes, parent_box, kids, font_emu),
        Alg::Linear => {
            let (boxes, solved) =
                layout_linear(layout_tree, nodes, parent, parent_box, kids, font_emu);
            font_emu = solved;
            boxes
        }
    };
    for (&k, b) in kids.iter().zip(boxes) {
        if !layout_children(layout_tree, nodes, k, b, font_emu, out) {
            return false;
        }
    }
    true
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
/// ([`solve_font_emu`]). That is `list1`'s case -- its three row heights
/// are all multiples of it. Only when shrinking cannot help, because no
/// size on the axis references the font at all, is the stack scaled
/// proportionally instead. That second branch is `hList3`'s `pillars`
/// row, whose two children each declare `w = 1.0 * w`: it overflows 2:1,
/// scales by a half, and PowerPoint puts the split exactly at the row's
/// midpoint. `hList1`'s root is the same shape at 3.28:1, and
/// PowerPoint's OWN resolved geometry confirms the arithmetic to 6 EMU --
/// `poi_customGeo.pptx` ships that layout WITH a drawing part, and its
/// four columns come out 1757139 EMU wide in a 7772400 EMU frame.
///
/// Anything left over is centred, ECMA's own `vertAlign`/`horzAlign`
/// default, unless the node names `l`/`t` or `r`/`b`. `list1`'s
/// `parentLin` row is the case that proves centring is not universal: it
/// is 75% full and PowerPoint leaves the right quarter empty, honouring
/// its `horzAlign="l"`.
///
/// **Across the axis**, a child takes its own constraint on the other
/// dimension, or the parent's full extent when it declares none, and is
/// centred in whatever is left over.
fn layout_linear(
    layout_tree: &RawTree,
    nodes: &[PresNode],
    parent: usize,
    parent_box: Box4,
    kids: &[usize],
    inherited_font_emu: i64,
) -> (Vec<Box4>, i64) {
    let parent_name = &nodes[parent].pres_name;
    let axis = linear_axis(layout_tree, parent_name);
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

    // Overflow that shrinking the font could not absorb -- because
    // nothing on this axis references it -- is taken proportionally.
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

    let mut boxes = Vec::with_capacity(kids.len());
    for (name, &size) in names.iter().zip(sizes.iter()) {
        // The child's size ALONG the axis is already settled, so hand it
        // over rather than letting the constraints re-derive it; see
        // `resolved_extent_in`.
        let own = match axis {
            Axis::Horizontal => (0, 0, size, cross),
            Axis::Vertical => (0, 0, cross, size),
        };
        let cross_size = resolved_extent_in(
            layout_tree,
            name,
            axis.other().size_kind(),
            parent_box,
            Some(own),
            font_emu,
            5,
        )
        .unwrap_or(cross);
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
    // the layout definition, so it draws no gap, and its export shows the
    // three rows at a uniform pitch with none. Honouring the orphaned
    // constraint instead would add `0.3 * primFontSz` of empty space and
    // move every row by up to 10px.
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
    // their content height -- header plus body, 387px of a 462px frame --
    // and centres them, which is exactly what its export of
    // `lo_sd_fill-color-list.pptx` shows, with 38px of white above the
    // first band and 37px below the last.
    //
    // A node with no layout children of its own has no content size, so
    // this changes nothing for the leaves that also carry the rule
    // (`hList1`'s two bands, `list1`'s `childText`): they keep their
    // declared size. What it does NOT model is a leaf growing to fit its
    // own text, which is how the same layout's columns fill the frame in
    // `poi_customGeo.pptx`; that file ships a drawing part and never
    // reaches this module, and no fixture that does reach it has text in
    // a rule-released box.
    if base.is_none() || node_rule_releases(layout_tree, name, kind) {
        if matches!(kind, ConstrKind::Width | ConstrKind::Height) {
            // A node's children are placed inside ITS box, not its
            // parent's, so that is the box their own fractions are of.
            // The dimension being measured is the one that is not known
            // yet; the parent's stands in for it, which no constraint in
            // either layout consults.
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
    // **A bound applies only when it references this node's OWN other
    // dimension.** A bound that reaches outside the node needs the solved
    // system this module does not build, and PowerPoint's own exports show
    // that ignoring those is right rather than merely convenient:
    // `list1`'s `negativeSpace` is bounded by `-0.82 * h(parentText)`, a
    // reference into a sibling's subtree, and the plain `-0.41 *
    // primFontSz` is what gets drawn -- every rounded rectangle's vertical
    // centre lands on the top edge of the outlined box below it, on all
    // three rows to within half a pixel, which is only true at -0.41.
    // `hList1`'s `parTx` is bounded by `h <= 0.4 * w`, its own width, and
    // that bound IS what sets its height.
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
/// `parentLin` resolves through the first to its one rounded rectangle's
/// `0.82 * primFontSz`; `hList1`'s `composite` resolves through the second
/// to its header plus its body, which is what makes that layout's columns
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
    let sum = layout_alg(layout_tree, name) == Some(Alg::Linear)
        && linear_axis(layout_tree, name) == axis;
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

/// **One `primFontSz` unit is 36000 EMU — one millimetre — when a
/// geometry constraint multiplies it.**
///
/// This is not the 12700 EMU a *point* is worth, and it is not derived: it
/// is measured, on a ladder. `lo_sd_fill-color-list.pptx`'s `hList1` body
/// band is `h = 1.22 * primFontSz` with nothing else touching it, so
/// rewriting that layout's `primFontSz` value and re-rendering plots the
/// conversion directly. Six variants at 20/30/40/50/60/65 give band
/// heights of 92/138/184/229/275/299 device px on a 960x540 export, a
/// straight line of slope `1.22 * 36000 EMU` through the origin to within
/// a quarter of a percent; the un-rewritten file's 299px is PowerPoint's
/// own COM export, so the ladder is anchored on ground truth at its top
/// end rather than only on the tool that drew it.
///
/// It is also what makes `list1` land: its rows come out 114.67 / -57.34 /
/// 97.89 px, and PowerPoint's export reads 114.5 / -57.25 / 98.0.
const FONT_UNIT_EMU: f64 = 36_000.0;

/// The resolved `primFontSz`, **as a length in EMU** (i.e. already
/// multiplied by [`FONT_UNIT_EMU`]), for a stack of `fixed + fact *
/// primFontSz` sizes that has `extent` to live in.
///
/// `primFontSz` is the one quantity a `dgm:layoutDef` leaves free. A
/// `dgm:constr type="primFontSz"` declares the starting value — 65 in both
/// supported layouts — and a `dgm:rule type="primFontSz" val="5"` lets the
/// engine **shrink** it, never grow it, down to that floor of 5.
///
/// **The search is over whole units.** `list1`'s three rows total
/// `3.33 * primFontSz`, which at the declared 65 is 818px against a 475px
/// frame, so it shrinks; the largest whole value that fits is 37, and 37
/// is what PowerPoint used. Its three outlined boxes then land at
/// y 230.1/328.0, 385.3/483.2 and 540.5/638.4, against 230.0/328.0,
/// 385.0/483.0 and 541.0/638.0 in PowerPoint's own export — sub-pixel on
/// all six edges, where the same model without the whole-unit floor
/// (37.755, filling the frame exactly) is out by up to 5px.
///
/// `hList1` exercises the other branch: its column is
/// `0.4 * w + 1.22 * primFontSz` = 384px in a 462px frame, which already
/// fits at the declared 65, so nothing shrinks and the stack is centred.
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
/// value comes from resolving whichever node that names. Both supported
/// layouts route every such reference through a single node (`parentText`
/// for `list1`, `parTx` for `hList1`), so one value serves the whole
/// diagram; a layout with two independent font chains is outside what this
/// resolves and would need the value carried per constraint.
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
/// the branch this module implements.
fn layout_alg(layout_tree: &RawTree, name: &str) -> Option<Alg> {
    let node = layout_node_by_name(layout_tree, name)?;
    let alg = find_first_by_local_name(layout_tree, node, b"alg")?;
    match element_attr_utf8(layout_tree, alg, b"type")?.as_str() {
        "composite" => Some(Alg::Composite),
        "lin" => Some(Alg::Linear),
        "tx" => Some(Alg::Text),
        "sp" => Some(Alg::Space),
        _ => None,
    }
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
/// it against the immediate parent, which is exact for both supported
/// layouts: every `for="des"` fraction in `list1` is declared on the root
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
/// [`resolved_extent`], **but only when the bound's own reference
/// resolves.** That distinction is what PowerPoint's exports show to be
/// the right one, on both supported layouts at once:
///
///   - `hList1`'s `parTx` is bounded by `h <= 0.4 * w`, a reference to its
///     OWN width, and that bound is what sets its height — 84px against a
///     211.6px column in PowerPoint's export, and 42px against 105.8 when
///     the frame's width is halved in a rewritten copy.
///   - `list1`'s `negativeSpace` is bounded by `h <= -0.82 * h(parentText)`
///     — a reference into a *sibling's* subtree, which is not resolvable
///     when the space is being sized. PowerPoint ignores it: its plain
///     `h = -0.41 * primFontSz` is what gets drawn, visible as every
///     rounded rectangle's vertical CENTRE landing on the top edge of the
///     outlined box below it, on all three rows to within half a pixel.
///     Applying the bound would put it a third of the way down instead.
fn constraints_in(
    layout_tree: &RawTree,
    list: usize,
    child: Option<&str>,
) -> Vec<Constr> {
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
            // constraint in both `list1` and `hList1` carries one, so
            // treating it as a box reference drops all of them and every
            // row comes out zero-high. Which node it names is resolved
            // once for the whole diagram; see `geometry_prim_font_sz`.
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
/// types and everything else, which are read elsewhere or not at all.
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

/// The stacking axis of the `lin` node called `name`, from its own
/// `dgm:param type="linDir"`. ECMA's default is `fromL`, i.e. horizontal.
fn linear_axis(layout_tree: &RawTree, name: &str) -> Axis {
    match layout_param(layout_tree, name, "linDir").as_deref() {
        Some("fromT" | "fromB") => Axis::Vertical,
        _ => Axis::Horizontal,
    }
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
    let RawKind::Element { children, .. } = &layout_tree.node(alg).kind else {
        return None;
    };
    children.iter().find_map(|&c| {
        let RawKind::Element { name: n, .. } = &layout_tree.node(c).kind else {
            return None;
        };
        (local_tag(n) == b"param" && element_attr_utf8(layout_tree, c, b"type").as_deref() == Some(ty))
            .then(|| element_attr_utf8(layout_tree, c, b"val"))
            .flatten()
    })
}

/// The paragraph alignment a `dgm:alg type="tx"` node gives text that
/// authors none of its own: its `parTxLTRAlign` param, defaulting to the
/// `tx` algorithm's own `ctr`.
fn text_align(layout_tree: &RawTree, name: &str) -> AlignKind {
    match layout_param(layout_tree, name, "parTxLTRAlign").as_deref() {
        Some("l") => AlignKind::Left,
        Some("r") => AlignKind::Right,
        Some("just") => AlignKind::Justify,
        _ => AlignKind::Center,
    }
}

/// `<dgm:layoutNode name="{name}">/dgm:shape@type`, mapped through the one
/// shared preset table. [`PathKind::Rect`] for a node that declares no
/// type, the same honest default the drawing-part path uses.
fn shape_path_kind(layout_tree: &RawTree, name: &str) -> PathKind {
    let Some(shape) = layout_shape(layout_tree, name) else {
        return PathKind::Rect;
    };
    match element_attr_utf8(layout_tree, shape, b"type") {
        // `dgm:shape` carries a `dgm:adjLst`, never an `a:avLst`, so
        // every preset takes its own ECMA default guide.
        Some(t) => crate::shape_kind::preset_name_kind(&t, ""),
        None => PathKind::Rect,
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
/// `dgm:choose`/`dgm:if` wrapper `vList3`-style layouts put around it but
/// never into a nested `dgm:layoutNode`.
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

/// The font size for the shape named `pres_name`, in hundredths of a
/// point, or `None` when the layout declares no `primFontSz` for it.
///
/// This is the constraint half of `hList3`'s autofit, and only that half.
/// PowerPoint starts from the declared `primFontSz` and shrinks until the
/// text fits, down to the `dgm:rule type="primFontSz" val="5"` floor. The
/// implemented rule is the box arithmetic that bounds the search: one
/// line of text at `1.2` em plus the layout's own `0.3 * primFontSz`
/// top and bottom margins must fit `box_h`, i.e. `1.8 * size <= box_h`.
/// No glyph is measured, so a run that is too *wide* for its box is not
/// shrunk — see the module doc comment for what that costs, measured.
fn fit_font_size_centipt(layout_tree: &RawTree, pres_name: &str, box_h_emu: i64) -> Option<i32> {
    // `primFontSz` for a node is declared by an ANCESTOR of it, as
    // `for="ch"`/`for="des"` plus `forName="<this node>"` -- both forms
    // appear in `hList3`. `dgm:layoutNode@name` is unique within a
    // `dgm:layoutDef`, so the constraint that names this node is unique
    // too, and scanning the whole definition for it finds exactly the
    // one an ancestor walk would have found -- without needing a parent
    // link the raw tree does not carry.
    let declared = prim_font_sz_anywhere(layout_tree, pres_name)?;
    // EMU -> points: 914400 EMU per inch, 72 points per inch.
    #[allow(clippy::cast_precision_loss)]
    let box_h_pt = box_h_emu as f64 / 914_400.0 * 72.0;
    let fitted = (box_h_pt / 1.8).min(declared).max(5.0);
    #[allow(clippy::cast_possible_truncation)]
    Some((fitted * 100.0).round() as i32)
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

/// `<dgm:styleLbl name="{lbl}">`'s first color in the list named `list`
/// (`fillClrLst`/`linClrLst`/`txFillClrLst`), resolved through the same
/// [`resolve_scheme_color_name`] + [`apply_color_transforms`] chain every
/// other color in this engine goes through.
///
/// The entry is chosen by this shape's own `dgm:prSet@presStyleIdx`,
/// wrapped modulo the list's length — ECMA's `meth="repeat"`, which is
/// what all three supported layouts author. `hList3`'s and `list1`'s lists
/// hold a single color, so every index lands on it and nothing changes;
/// `hList1`'s hold five (accent2..accent6) and its three columns carry
/// indices 0, 1 and 2, which is exactly the red/green/purple PowerPoint's
/// own export shows. `meth="cycle"` and `meth="span"`, which interpolate
/// across the list rather than repeating it, are **not** implemented and
/// would resolve wrongly here; no layout on
/// [`SUPPORTED_LAYOUT_URIS`] uses either.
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
