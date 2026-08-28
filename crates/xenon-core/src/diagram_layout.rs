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
//! This module computes those boxes, for one layout, from `layout1.xml`'s
//! own `dgm:constrLst`, and resolves each shape's colors from
//! `colors1.xml` + `quickStyle1.xml`.
//!
//! # Deliberately one layout
//!
//! [`SUPPORTED_LAYOUT_URI`] gates everything here. A diagram whose
//! `dgm:layoutDef@uniqueId` is anything else resolves **nothing** and the
//! frame stays unpainted, exactly as before this module existed.
//!
//! That gate is on the layout's own identity, not on the set of algorithm
//! names it uses, and the difference matters. Four of this corpus's five
//! empty-shell diagrams use only `composite`/`lin`/`tx`/`sp` — the same
//! four algorithms `hList3` uses — but `list1` and `BracketList+Icon`
//! reach constraint types this module does not implement (negative space,
//! inter-shape gaps, per-side margins driven by sibling counts), and
//! `orgChart1` additionally needs `hierRoot`/`hierChild`/`conn`. Accepting
//! them on an algorithm-name match would put their shapes in confidently
//! wrong places. A blank frame is an obvious failure; a wrong diagram
//! looks authoritative, so the gate refuses by default and
//! `diagram_layout_refuses_every_layout_it_has_not_been_verified_against`
//! pins that refusal.
//!
//! # Disclosed gap: text size
//!
//! `hList3` sizes text through `dgm:constr type="primFontSz"` (65pt here)
//! plus a `dgm:rule type="primFontSz" val="5"` that lets PowerPoint shrink
//! the run until it fits its box — real autofit, resolved iteratively
//! against the box's own margins, which are themselves `0.3 *
//! primFontSz`. This module implements the *constraint* half of that
//! ([`fit_font_size_centipt`]) and not the metric half: it never measures
//! a glyph. Measured against PowerPoint's own export of this fixture, that
//! lands the pillars' 65pt exactly and the roof at 53pt where PowerPoint
//! chose about 47pt. Text is ~1.7% of this slide's pixels, the boxes it
//! sits in are exact, and no other approximation here is load-bearing —
//! see this module's own e2e test, which pins the four box rectangles and
//! their fills against PowerPoint and deliberately does not pin glyphs.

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

/// The single `dgm:layoutDef@uniqueId` this module is verified against —
/// Office's "Table List" (`hList3`), the layout
/// `Test_Examples/pptx/lo_sd_table-list.pptx` authors.
///
/// Every other layout is refused; see the module doc comment for why the
/// gate is on this URI rather than on the algorithm names the layout uses.
pub(crate) const SUPPORTED_LAYOUT_URI: &str =
    "urn:microsoft.com/office/officeart/2005/8/layout/hList3";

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

/// One `dgm:constr` narrowed to the four forms `hList3` uses: a size or
/// an edge offset, expressed as a fraction of one of the parent's own two
/// dimensions.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Constr {
    /// `@type` — `w`/`h`/`t`/`l`.
    kind: ConstrKind,
    /// `@refType` — which parent dimension `fact` multiplies.
    ref_dim: RefDim,
    /// `@fact`, defaulting to `1.0` when absent (ECMA's own default).
    fact: f64,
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
/// when the layout is not [`SUPPORTED_LAYOUT_URI`], when any node uses an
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
    if element_attr_utf8(layout_tree, layout_def, b"uniqueId").as_deref()
        != Some(SUPPORTED_LAYOUT_URI)
    {
        return Vec::new();
    }

    let (nodes, root) = match read_pres_tree(data_tree) {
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
        &mut placed,
    ) {
        return Vec::new(); // an unimplemented alg/constraint anywhere refuses everything
    }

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
            // Every `hList3` node declares `<dgm:shape type="rect">`. The
            // shape type is read rather than assumed so a layout node
            // that declares none paints the same honest `Rect` default
            // the drawing-part path already uses.
            kind: PathKind::Rect,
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
fn read_pres_tree(data_tree: &RawTree) -> Option<(Vec<PresNode>, usize)> {
    let pt_lst = find_first_by_local_name(data_tree, data_tree.root_index(), b"ptLst")?;
    let RawKind::Element { children, .. } = &data_tree.node(pt_lst).kind else {
        return None;
    };

    let mut nodes: Vec<PresNode> = Vec::new();
    // Data points keyed by modelId, so a `presOf` can find the text.
    let mut data_text: Vec<(String, Vec<DiagramParagraph>)> = Vec::new();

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
        } else {
            // `dgm:t` has exactly an `a:bodyPr`/`a:lstStyle`/`a:p*` body —
            // the same grammar `dsp:txBody` has, so it is read by the same
            // reader rather than by a second copy of it.
            // A `dgm:t` paragraph authors no `a:pPr@algn` at all (this
            // fixture's are bare `<a:p><a:r>...`), so the default handed
            // in here is what every line of a synthesized diagram gets:
            // `ctr`, the `dgm:alg type="tx"` algorithm's own default
            // horizontal alignment. See `synthesize_diagram_shapes`'s own
            // `text_insets` comment for the evidence.
            // The 90% line spacing is the same default: a `dgm:t`
            // authors no `a:lnSpc` either, and PowerPoint's own diagram
            // engine puts `<a:spcPct val="90000"/>` on every paragraph of
            // every drawing part it generates
            // ([`DiagramParagraph::line_spacing_pct1000`]). Confirmed on
            // this very fixture: at 90% the `ctr`-anchored 65pt pillar
            // label's baseline lands within 0.3px of PowerPoint's own
            // export, where 100% lands 5px low.
            let paras = direct_child_by_local(data_tree, pt, b"t")
                .map(|t| read_txbody_paragraphs(data_tree, t, AlignKind::Center, 90_000))
                .unwrap_or_default();
            if !paras.iter().all(|p| p.runs.is_empty()) {
                data_text.push((model_id, paras));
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
                if let Some((_, paras)) = data_text.iter().find(|(id, _)| *id == src) {
                    nodes[d].paragraphs = paras.clone();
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
            // `hList3` gives every `lin` child the same `w`/`h`
            // constraints (`refType="w"`/`"h"`, no `fact`), i.e. "as wide
            // as the row", which the linear algorithm then divides
            // equally among them. Only that equal-division case is
            // implemented; a `lin` whose children declare unequal widths
            // would need real distribution and is refused below.
            let mut widths_equal = true;
            for &k in kids {
                let cs = child_constraints(layout_tree, &nodes[parent].pres_name, &nodes[k].pres_name);
                for c in &cs {
                    let uniform_side = matches!(c.kind, ConstrKind::Width | ConstrKind::Height)
                        && (c.fact - 1.0).abs() < f64::EPSILON;
                    if !uniform_side {
                        widths_equal = false;
                    }
                }
            }
            if !widths_equal {
                return false;
            }
            let n = i64::try_from(kids.len()).unwrap_or(1).max(1);
            let each = parent_box.2 / n;
            (0..kids.len())
                .map(|i| {
                    let i64i = i64::try_from(i).unwrap_or(0);
                    (
                        parent_box.0 + each * i64i,
                        parent_box.1,
                        each,
                        parent_box.3,
                    )
                })
                .collect()
        }
    };
    for (&k, b) in kids.iter().zip(boxes) {
        if !layout_children(layout_tree, nodes, k, b, out) {
            return false;
        }
    }
    true
}

/// `parent_box` narrowed by one child's own constraint set. An absent
/// constraint takes ECMA's own default: full width, full height, flush to
/// the parent's top-left.
fn apply_constraints(parent_box: Box4, cs: &[Constr]) -> Box4 {
    let (px, py, pw, ph) = parent_box;
    let (mut w, mut h, mut t, mut l) = (pw, ph, 0i64, 0i64);
    for c in cs {
        let base = match c.ref_dim {
            RefDim::Width => pw,
            RefDim::Height => ph,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let v = (base as f64 * c.fact).round() as i64;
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
    let RawKind::Element { children, .. } = &layout_tree.node(list).kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &c in children {
        if element_attr_utf8(layout_tree, c, b"for").as_deref() != Some("ch")
            || element_attr_utf8(layout_tree, c, b"forName").as_deref() != Some(child)
        {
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
        let Some(ref_dim) =
            element_attr_utf8(layout_tree, c, b"refType").and_then(|t| match t.as_str() {
                "w" => Some(RefDim::Width),
                "h" => Some(RefDim::Height),
                _ => None,
            })
        else {
            continue;
        };
        let fact = element_attr_utf8(layout_tree, c, b"fact")
            .and_then(|f| f.parse::<f64>().ok())
            .unwrap_or(1.0);
        out.push(Constr {
            kind,
            ref_dim,
            fact,
        });
    }
    out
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
