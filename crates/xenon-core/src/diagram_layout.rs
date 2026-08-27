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
//! algorithm names it uses, and the difference matters. Four of this
//! corpus's five empty-shell diagrams use only `composite`/`lin`/`tx`/`sp`
//! — the same four algorithms `hList3` uses — but each of the other three
//! reaches something the previous entry did not need, and `orgChart1`
//! needs the whole `hierRoot`/`hierChild`/`conn` family. Accepting them on
//! an algorithm-name match would put their shapes in confidently wrong
//! places. A blank frame is an obvious failure; a wrong diagram looks
//! authoritative, so the gate refuses by default and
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
//!     PowerPoint's own export.

use xenon_layout::color::{apply_color_transforms, ColorTransformOp, ResolvedColor};
use xenon_raster::scene::PathKind;
use xenon_xml::rawtree::{RawKind, RawTree};

use xenon_model::tree::{AlignKind, AnchorKind};

use crate::diagram::{
    direct_child_by_local, element_attr_utf8, find_first_by_local_name, local_tag,
    read_txbody_paragraphs, DiagramParagraph, DiagramRun, ResolvedDiagramShape,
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
    /// Child `presParOf` targets, already sorted by the connection's own
    /// `@srcOrd` so document order is layout order.
    children: Vec<usize>,
    /// The text this shape shows, resolved through `presOf` to a data
    /// point's own `dgm:t`. Empty for a shape that shows none.
    paragraphs: Vec<DiagramParagraph>,
}

/// One `dgm:constr` narrowed to the forms `hList3` and `list1` use: a
/// size or an edge offset, expressed against one of the parent's own two
/// dimensions or against the diagram's own resolved `primFontSz`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Constr {
    /// `@type` — `w`/`h`/`t`/`l`.
    kind: ConstrKind,
    /// What `@fact` multiplies.
    size: Size,
}

/// The right-hand side of one size/offset constraint.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Size {
    /// `@refType="w"`/`"h"` — `fact` times one of the parent box's own
    /// two dimensions.
    Frac { dim: RefDim, fact: f64 },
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

    let (nodes, root) = match read_pres_tree(data_tree, layout_tree) {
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
        // `primFontSz` is unresolved until the first `lin` node whose own
        // children's sizes reference it solves for it; see
        // [`solve_font_emu`].
        0,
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
        let fill = style_label_color(colors_tree, lbl, b"fillClrLst", clr_map, scheme);
        // `quickStyle1.xml`'s `a:lnRef@idx="0"` is ECMA's "no line" slot.
        // `hList3` uses it for `dkBgShp` (the roof and base bands, which
        // really do paint edge to edge with no outline) and `idx="2"` for
        // `node1`, so this single check is what keeps the roof from
        // gaining an outline PowerPoint does not draw.
        let line = if style_label_line_ref_idx(quick_style_tree, lbl) == Some(0) {
            None
        } else {
            style_label_color(colors_tree, lbl, b"linClrLst", clr_map, scheme)
        };
        // Text color: `colors1.xml`'s own `dgm:txFillClrLst` when it names
        // one, else `quickStyle1.xml`'s `a:fontRef` child color. `hList3`
        // authors the first for `dkBgShp` and the second for `node1`, so
        // both paths are exercised by the one fixture.
        let text_color = style_label_color(colors_tree, lbl, b"txFillClrLst", clr_map, scheme)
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
                children: Vec::new(),
                paragraphs: Vec::new(),
            });
        } else if let Some(t) = direct_child_by_local(data_tree, pt, b"t") {
            data_text.push((model_id, t));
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
                let paras = read_txbody_paragraphs(data_tree, t, align, 90_000);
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
        Alg::Composite => {
            // Each child independently positioned by the constraints the
            // PARENT declares for it (`for="ch" forName="<child>"`) —
            // ECMA puts a child's own size/offset in its parent's
            // `constrLst`, which is why the lookup is keyed on both names.
            let mut v = Vec::with_capacity(kids.len());
            for &k in kids {
                let cs = child_constraints(layout_tree, &nodes[parent].pres_name, &nodes[k].pres_name);
                v.push(apply_constraints(parent_box, &cs));
            }
            v
        }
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
/// **What the along-axis size of each child is.** Its own `w`/`h`
/// constraint, which comes in the three [`Size`] forms. A child that
/// declares none — `list1`'s `spaceBetweenRectangles`, whose `dgm:forEach`
/// is commented out of this file's own `layout1.xml` even though
/// `data1.xml` still carries its presentation nodes — gets **zero**, which
/// is exactly what PowerPoint's own export of that fixture shows: three
/// rows at a 155px pitch with no gap between them.
///
/// **How the axis is filled.** The one free variable in a layout
/// definition is `primFontSz` ([`Size::Font`]), so when any child's size
/// references it, [`solve_font_emu`] picks the value that makes the stack
/// exactly fill `parent_box` along the axis. When no child does, the sizes
/// are fixed fractions and the stack is scaled down **only if it
/// overflows** — that split is what PowerPoint's own numbers show:
///
///   - `hList3`'s `pillars` row gives both children `w="1.0 * w"`, i.e.
///     twice the row: it overflows, is scaled by 1/2, and PowerPoint puts
///     the split exactly at the row's midpoint.
///   - `list1`'s `parentLin` row holds a `0.05 * w` spacer and a
///     `0.7 * w` rectangle — 75% of the row. It does **not** stretch to
///     fill: PowerPoint leaves the right quarter of that row empty and
///     honors the node's own `horzAlign="l"`.
///   - PowerPoint's *own* resolved geometry for `hList1` (in
///     `poi_customGeo.pptx`, which unlike `lo_sd_fill-color-list.pptx`
///     does ship a drawing part) confirms the overflow case exactly: four
///     `composite` columns at `w="1.0 * w"` plus three `space` gaps at
///     `0.14 * w(composite)` is 4.42 rows' worth, and the columns come out
///     at 1757139 EMU in a 7772400 EMU frame — 4.42 of them to 6 EMU.
///
/// Any leftover is centered, ECMA's own `vertAlign`/`horzAlign` default,
/// unless the node names `l`/`t` (start) or `r`/`b` (end).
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

    // Each child's along-axis size, split into the part that is already
    // in EMU and the part that is a multiple of the unresolved font size.
    let along: Vec<(i64, f64)> = kids
        .iter()
        .map(|&k| natural_size_along(layout_tree, &nodes[k].pres_name, axis, parent_box, 4))
        .collect();
    let fixed: i64 = along.iter().map(|&(f, _)| f).sum();
    let font_fact: f64 = along.iter().map(|&(_, c)| c).sum();

    // **`primFontSz` is resolved once per diagram, not once per node.**
    // The node that resolves it is the first `lin` whose own children's
    // along-axis sizes reference it — `list1`'s root, whose three row
    // heights are all multiples of it — and every node below then uses
    // that same value. Solving it locally instead would give `list1`'s
    // `parentLin` row, whose two children are pure `w` fractions and
    // reference no font size at all, a resolved size of zero, and the
    // rounded rectangle inside it (`h = 0.82 * primFontSz`) would come
    // out zero-height and paint nothing at all.
    let font_emu = if inherited_font_emu > 0 {
        inherited_font_emu
    } else {
        solve_font_emu(
            extent,
            fixed,
            font_fact,
            geometry_prim_font_sz(layout_tree).unwrap_or(0.0),
        )
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let mut sizes: Vec<i64> = along
        .iter()
        .map(|&(f, c)| f + (c * font_emu as f64).round() as i64)
        .collect();

    // Overflow (and only overflow) is absorbed proportionally.
    let total: i64 = sizes.iter().sum();
    if total > extent && total > 0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let scale = extent as f64 / total as f64;
        for s in &mut sizes {
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            {
                *s = (*s as f64 * scale).round() as i64;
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
    for (&k, &size) in kids.iter().zip(sizes.iter()) {
        // The CROSS-axis size is that child's own constraint on the other
        // dimension, defaulting to the parent's full extent — ECMA's own
        // default, and what `list1`'s `childText` (`w="1.0 * w"`) and its
        // unconstrained `negativeSpace` both land on.
        let (cross_fixed, cross_fact) = natural_size_along(
            layout_tree,
            &nodes[k].pres_name,
            axis.other(),
            parent_box,
            4,
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let cross_size = if cross_fixed == 0 && cross_fact == 0.0 {
            cross
        } else {
            cross_fixed + (cross_fact * font_emu as f64).round() as i64
        };
        boxes.push(match axis {
            Axis::Horizontal => (parent_box.0 + cursor, parent_box.1, size, cross_size),
            Axis::Vertical => (parent_box.0, parent_box.1 + cursor, cross_size, size),
        });
        cursor += size;
    }
    (boxes, font_emu)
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

/// One node's size along `axis`, as `(emu, primFontSz multiplier)`.
///
/// `(0, 0.0)` means the node declares no size on that axis at all, which
/// the callers read as "take the default" — the parent's full extent on
/// the cross axis, zero along a `lin`.
///
/// `val="INF"` ([`Size::Inf`]) means "as big as this node's own content",
/// and is resolved by recursing: a `lin` measured along its own stacking
/// axis sums its children, anything else takes the largest. `list1`'s
/// `parentLin` is the only node in either supported layout that uses it,
/// and it resolves through this to its one rounded rectangle's own
/// `0.82 * primFontSz`.
fn natural_size_along(
    layout_tree: &RawTree,
    name: &str,
    axis: Axis,
    parent_box: Box4,
    depth: u8,
) -> (i64, f64) {
    // **A presentation node whose layout node does not exist contributes
    // nothing.** `data1.xml` is a cache of a previous layout run, and
    // `lo_sd_smartart-linear-rule-vert.pptx` is a file whose two caches
    // disagree: its presentation tree still carries two
    // `spaceBetweenRectangles` points, but the `dgm:forEach` that creates
    // that node is *commented out* of the same file's `layout1.xml` —
    // while the root's `h for="ch" forName="spaceBetweenRectangles"
    // fact="0.15"` constraint is still there, orphaned. PowerPoint runs
    // the layout definition, so it draws no gap, and its export shows the
    // three rows at a uniform pitch with none. Honoring the orphaned
    // constraint instead would add 0.3 * primFontSz of empty space and
    // move every row by up to 10px.
    if layout_node_by_name(layout_tree, name).is_none() {
        return (0, 0.0);
    }
    let want = match axis {
        Axis::Horizontal => ConstrKind::Width,
        Axis::Vertical => ConstrKind::Height,
    };
    let declared = node_constraints(layout_tree, name)
        .into_iter()
        .find(|c| c.kind == want)
        .map(|c| c.size);
    match declared {
        Some(Size::Frac { dim, fact }) => {
            let base = match dim {
                RefDim::Width => parent_box.2,
                RefDim::Height => parent_box.3,
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            ((base as f64 * fact).round() as i64, 0.0)
        }
        Some(Size::Font { fact }) => (0, fact),
        Some(Size::Inf) | None if depth > 0 => {
            let Some(node) = layout_node_by_name(layout_tree, name) else {
                return (0, 0.0);
            };
            let kids = child_layout_node_names(layout_tree, node);
            if kids.is_empty() {
                return (0, 0.0);
            }
            let sum_axis = layout_alg(layout_tree, name) == Some(Alg::Linear)
                && linear_axis(layout_tree, name) == axis;
            let mut acc = (0i64, 0f64);
            for kid in kids {
                let s = natural_size_along(layout_tree, &kid, axis, parent_box, depth - 1);
                if sum_axis {
                    acc = (acc.0 + s.0, acc.1 + s.1);
                } else if (s.1, s.0) > (acc.1, acc.0) {
                    acc = s;
                }
            }
            acc
        }
        _ => (0, 0.0),
    }
}

/// `parent_box` narrowed by one child's own constraint set. An absent
/// constraint takes ECMA's own default: full width, full height, flush to
/// the parent's top-left.
///
/// Only [`Size::Frac`] constraints are applied here: this is the
/// `composite` path, and neither supported layout gives a `composite`
/// child a font-relative or `INF` size.
fn apply_constraints(parent_box: Box4, cs: &[Constr]) -> Box4 {
    let (px, py, pw, ph) = parent_box;
    let (mut w, mut h, mut t, mut l) = (pw, ph, 0i64, 0i64);
    for c in cs {
        let Size::Frac { dim, fact } = c.size else {
            continue;
        };
        let base = match dim {
            RefDim::Width => pw,
            RefDim::Height => ph,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let v = (base as f64 * fact).round() as i64;
        match c.kind {
            ConstrKind::Width => w = v,
            ConstrKind::Height => h = v,
            ConstrKind::Top => t = v,
            ConstrKind::Left => l = v,
        }
    }
    (px + l, py + t, w, h)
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

/// The constraints `parent`'s own `dgm:constrLst` declares *for* the child
/// named `child` — every `<dgm:constr for="ch" forName="{child}">` whose
/// `@type` and `@refType` this module models.
///
/// A constraint form outside that set is skipped rather than refused:
/// `hList3`'s `primFontSz` entries live in these same lists and are read
/// separately by [`fit_font_size_centipt`], so treating an unmodelled
/// *geometry* constraint as fatal would refuse the layout this module
/// exists to draw. What is genuinely unmodelled — a whole algorithm — is
/// caught by [`layout_alg`] instead.
fn child_constraints(layout_tree: &RawTree, parent: &str, child: &str) -> Vec<Constr> {
    let Some(node) = layout_node_by_name(layout_tree, parent) else {
        return Vec::new();
    };
    let Some(list) = direct_child_by_local(layout_tree, node, b"constrLst") else {
        return Vec::new();
    };
    constraints_in(layout_tree, list, child)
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
            out.extend(constraints_in(tree, node, name));
            return;
        }
        for &c in children {
            walk(tree, c, name, out);
        }
    }
    let mut out = Vec::new();
    walk(layout_tree, layout_tree.root_index(), name, &mut out);
    out
}

/// The modelled `<dgm:constr>` children of one `dgm:constrLst` that name
/// `child` through `for="ch"`/`for="des"`.
///
/// **A constraint carrying an `@op` is skipped.** `op="lte"`/`"gte"`/
/// `"equ"` turn a constraint into an inequality over the solved system,
/// and this module solves no system. Skipping is what PowerPoint's own
/// export of `list1` shows to be right *there*: that layout gives
/// `negativeSpace` a plain `h = -0.41 * primFontSz` and then two `op`
/// entries pinning it to `-0.82 * h(parentText)`, i.e. `-0.6724 *
/// primFontSz`. The plain value is the one PowerPoint draws — every
/// rounded rectangle's vertical CENTRE lands exactly on the top edge of
/// the outlined box below it, which is `h + (-0.41/0.82) * h = h/2`, on
/// all three rows to within half a pixel. The `op` reading would put it a
/// third of the way down instead.
fn constraints_in(layout_tree: &RawTree, list: usize, child: &str) -> Vec<Constr> {
    let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &c in children {
        if !matches!(
            element_attr_utf8(layout_tree, c, b"for").as_deref(),
            Some("ch" | "des")
        ) || element_attr_utf8(layout_tree, c, b"forName").as_deref() != Some(child)
        {
            continue;
        }
        if element_attr_utf8(layout_tree, c, b"op").is_some() {
            continue;
        }
        let Some(kind) = element_attr_utf8(layout_tree, c, b"type").and_then(|t| match t.as_str() {
            "w" => Some(ConstrKind::Width),
            "h" => Some(ConstrKind::Height),
            "t" => Some(ConstrKind::Top),
            "l" => Some(ConstrKind::Left),
            _ => None,
        }) else {
            continue;
        };
        let fact = element_attr_utf8(layout_tree, c, b"fact")
            .and_then(|f| f.parse::<f64>().ok())
            .unwrap_or(1.0);
        let size = match element_attr_utf8(layout_tree, c, b"refType").as_deref() {
            Some("w") => Size::Frac {
                dim: RefDim::Width,
                fact,
            },
            Some("h") => Size::Frac {
                dim: RefDim::Height,
                fact,
            },
            Some("primFontSz") => Size::Font { fact },
            _ if element_attr_utf8(layout_tree, c, b"val").as_deref() == Some("INF") => Size::Inf,
            _ => continue,
        };
        out.push(Constr { kind, size });
    }
    out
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
/// Only the list's **first** entry is read. ECMA lets a color list cycle
/// across siblings via `meth`/`presStyleIdx`, but every list this layout's
/// own `colors1.xml` authors holds exactly one color with `meth="repeat"`,
/// where every index resolves to that same single color — so the cycling
/// machinery would be untested code. A list with two or more entries
/// would need it; this returns the first, which is what `repeat` gives
/// for index 0 and a disclosed narrowing for anything else.
fn style_label_color(
    colors_tree: &RawTree,
    lbl: &str,
    list: &[u8],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let node = style_label_node(colors_tree, lbl)?;
    let lst = direct_child_by_local(colors_tree, node, list)?;
    let RawKind::Element { children, .. } = &colors_tree.node(lst).kind else {
        return None;
    };
    let first = *children.first()?;
    let span = colors_tree.bytes(colors_tree.node(first).span);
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
fn resolve_color_span(span: &str, clr_map: &ClrMap, scheme: &ColorScheme) -> Option<ResolvedColor> {
    let r#ref = color_ref_in(span)?;
    let base = match &r#ref.base {
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme)?,
        FillColorRef::Srgb(rgb) => *rgb,
    };
    let ops: Vec<ColorTransformOp> = r#ref.transforms.clone();
    Some(apply_color_transforms((base.r, base.g, base.b), &ops))
}
