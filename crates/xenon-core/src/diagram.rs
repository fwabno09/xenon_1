//! SmartArt (DrawingML diagram) rendering via the **PowerPoint-embedded
//! pre-rendered drawing part** (`dsp:` namespace, MS "diagramDrawing"
//! content type) — the third `p:graphicFrame` sub-kind carved out of
//! [`crate::shape_kind::slide_unpaintable_ids`]'s blanket filter,
//! mirroring [`crate::table`]'s exact precedent (raw extraction here,
//! synthetic-shape paint additions in [`crate::render`], zero new
//! `xenon_raster` API surface).
//!
//! **What a diagram frame actually authors** (confirmed against this
//! slice's own driving fixture, `Test_Examples/pptx/
//! lo_oox_smartart-groupshape.pptx` slide1): the frame's `a:graphicData
//! uri=".../drawingml/2006/diagram"` holds only `dgm:relIds` — four rel
//! ids pointing at the diagram's data/layout/quickStyle/colors parts.
//! Rendering a diagram *from those* means evaluating the `layout1.xml`
//! algorithm graph, a large engine of its own and explicitly **not**
//! this slice. What PowerPoint itself additionally embeds (and this
//! module reads instead) is a pre-rendered fallback: `data1.xml`'s
//! `dgm:extLst/a:ext/dsp:dataModelExt@relId` names a `dsp:drawing` part
//! whose `dsp:spTree` holds ordinary DrawingML shapes (`dsp:sp` with
//! `a:xfrm`/`a:prstGeom`/`a:solidFill`/`a:ln`/`dsp:txBody`) in
//! **frame-relative EMU** — exactly the already-laid-out geometry this
//! engine can paint with machinery it already has.
//!
//! **Disclosed v1 scope** (each limit checked against the fixture, none
//! silent):
//! - **dsp-only**: a diagram frame whose data part has no resolvable
//!   `dsp:dataModelExt` drawing (older producers, stripped files) keeps
//!   today's pre-existing "resolved geometry, never painted" behavior
//!   completely unchanged — no layout-graph evaluation is attempted.
//! - **`@relId` resolves against the SLIDE part's rels** — the part
//!   bearing `dgm:relIds`, which is also where PowerPoint itself authors
//!   the `.../2007/relationships/diagramDrawing` edge (this fixture's
//!   `ppt/diagrams` has no `_rels` directory at all; slide1's own rels
//!   carry `rId6 -> ../diagrams/drawing1.xml`).
//! - **1:1 coordinates**: dsp offsets/extents are authored EMU, added
//!   verbatim to the frame's resolved device top-left corner (the same
//!   "authored EMU, never reconciled" posture [`crate::render`]'s table
//!   cells already take). No rescale for a frame resized after
//!   generation (dsp canvas != frame `ext`) and no composition of a
//!   scaling ancestor group — this fixture's group is identity-mapped
//!   and its dsp canvas equals the frame extent exactly.
//! - **`a:schemeClr` fills/lines only**, resolved through the same
//!   [`crate::theme::resolve_scheme_color_name`] clrMap/scheme chain
//!   every other scheme color uses; the `hueOff`/`satOff`/`lumOff`/
//!   `alphaOff` child transforms dsp shapes carry (all authored `0` in
//!   the fixture) are ignored, and a non-scheme fill (`a:srgbClr`, a
//!   gradient, ...) resolves to `None` — absent, never fabricated.
//! - **Text**: plain per-run text + directly-authored `a:rPr@sz` only,
//!   painted by [`crate::render`]'s diagram paint additions the same
//!   top-left-inset way table cell text is — **not** the authored
//!   `anchor="ctr"`/`algn="ctr"` centering (a disclosed first-slice
//!   simplification, same as tables'). Character color **does** resolve
//!   `dsp:style/a:fontRef`'s own `a:schemeClr` ([`ResolvedDiagramShape::
//!   text_color`]) — the run-level `a:rPr` this fixture authors carries
//!   no direct color at all, so without this the text painted the
//!   engine's plain-black default over PowerPoint's actual `lt1` white.
//! - Only **direct `dsp:sp` children** of `dsp:spTree` are read — a
//!   nested `dsp:grpSp` (none in this fixture) contributes nothing.
//!
//! Same raw-read posture as [`crate::table`]/[`crate::theme`]: the
//! diagram parts are parsed [`RawTree`]s walked by local name (never a
//! re-serialization), and the frame's own `dgm:relIds@r:dm` is scanned
//! out of the already-captured `a:graphic` [`UnknownBag`] entry with the
//! identical raw-span technique
//! [`crate::table::table_in_graphic_frame_bag`] established.

use xenon_layout::color::ResolvedColor;
use xenon_model::tree::{AlignKind, AnchorKind};
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeTree;
use xenon_raster::scene::PathKind;
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::shape_kind::{preset_name_kind, slide_diagram_frames};
use crate::theme::{resolve_scheme_color_name, ClrMap, ColorScheme};

/// One `dsp:sp` of a diagram's embedded drawing part, colors already
/// resolved (the scheme-name -> [`ResolvedColor`] step happens in
/// [`resolve_slide_diagrams`], where the caller's clrMap/scheme are in
/// scope — same "resolve early, paint late" split every other color in
/// [`crate::render::SlideSceneWithFills`] already follows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDiagramShape {
    /// `dsp:spPr/a:xfrm/a:off@x/@y` — frame-relative EMU, verbatim.
    pub off_emu: (i64, i64),
    /// `dsp:spPr/a:xfrm/a:ext@cx/@cy` — EMU, verbatim.
    pub ext_emu: (i64, i64),
    /// `dsp:spPr/a:prstGeom@prst` mapped through the one shared preset
    /// table ([`crate::shape_kind::preset_name_kind`] — `avLst` guide
    /// overrides are not read here, a disclosed narrowing of that
    /// function's own documented empty-span behavior; this fixture
    /// authors `rect` with an empty `avLst`). [`PathKind::Rect`] when
    /// the geometry is absent/unrecognized, the same honest default as
    /// everywhere else.
    pub kind: PathKind,
    /// `dsp:spPr/a:solidFill/a:schemeClr@val`, resolved; `None` for an
    /// absent/non-scheme/unresolvable fill (paints nothing).
    pub fill: Option<ResolvedColor>,
    /// `dsp:spPr/a:ln/a:solidFill/a:schemeClr@val`, resolved; `None`
    /// paints no stroke (the raster default-hairline mechanism only
    /// engages for shapes with a stroke color entry).
    pub line: Option<ResolvedColor>,
    /// `dsp:style/a:fontRef/a:schemeClr@val`, resolved; `None` when the
    /// shape has no `dsp:style`, no `a:fontRef`, a non-scheme color, or
    /// an unresolvable scheme slot — the caller falls back to plain
    /// black in that case (an honest engine default, not a fabricated
    /// theme color), same posture as [`Self::fill`]/[`Self::line`].
    pub text_color: Option<ResolvedColor>,
    /// `dsp:txBody/a:p*`, each paragraph its own `a:r*` runs, document
    /// order — same shape as [`crate::table::RawTableCell::paragraphs`].
    pub paragraphs: Vec<Vec<DiagramRun>>,
    /// `dsp:txBody/a:bodyPr@anchor`, mapped through the same
    /// [`AnchorKind`] every ordinary shape's `a:bodyPr` resolves to.
    /// PowerPoint's own diagram-drawing fallback authors `anchor="ctr"`
    /// on essentially every node shape, so leaving this unread painted
    /// every diagram label hard against its box's top inset -- see
    /// [`crate::render`]'s diagram paint additions for where it applies.
    pub anchor: AnchorKind,
    /// The first paragraph's own `a:pPr@algn` (diagram node labels are
    /// single-paragraph in every real drawing part; a later paragraph's
    /// own differing `algn` is a disclosed narrowing, not read here),
    /// mapped through the same [`AlignKind`] an ordinary `a:pPr`
    /// resolves to. Same motivation as [`Self::anchor`]: the fallback
    /// drawing part authors `algn="ctr"`.
    pub align: AlignKind,
    /// `dsp:txBody/a:bodyPr@lIns/@tIns/@rIns/@bIns`, EMU, each falling
    /// back to ECMA-376's own documented default (91440/45720/91440/
    /// 45720) when absent -- the same four-inset shape
    /// [`crate::text::TextInsets`] carries for an ordinary shape. Real
    /// diagram parts author large explicit insets (247650 EMU on all
    /// four sides in this fixture), which materially move the centered
    /// text box.
    pub insets: (i64, i64, i64, i64),
}

/// One `a:r` of a `dsp:txBody` paragraph — text plus the directly-
/// authored size only, the same narrow scope (and the same caller-side
/// [`crate::text::DEFAULT_SZ_CENTIPT`] fallback) as
/// [`crate::table::RawTableRun`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramRun {
    /// `a:t`'s decoded text content.
    pub text: String,
    /// `a:rPr@sz` (hundredths of a point) when authored, else `None`.
    pub sz_centipt: Option<i32>,
}

/// Scan a diagram-classified `p:graphicFrame`'s own [`UnknownBag`] for
/// `a:graphic/a:graphicData/dgm:relIds@r:dm` — the rel id of the
/// diagram's **data** part, the entry point the whole dsp chain hangs
/// off. Same raw-span scan idiom (and same "caller already classified
/// the URI" precondition posture) as
/// [`crate::table::table_in_graphic_frame_bag`]. The `r:dm` needle is
/// matched with its conventional `r:` relationship-namespace prefix
/// verbatim — the same canonical-serialization assumption every raw
/// scanner in this crate already makes (`xmlns:r` cannot false-match:
/// the needle requires the full `r:dm="` byte run).
#[must_use]
pub fn diagram_data_rel_id_in_graphic_frame_bag(bag: &UnknownBag) -> Option<String> {
    let graphic_bytes = bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"graphic".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(graphic_bytes).ok()?;
    let rel_ids_start = find_tag_start(text, "relIds")?;
    // The tag's attribute span runs to its first `>` -- deliberately NOT
    // `crate::table`'s own `find(['>', '/'])` end-scan: `dgm:relIds`
    // conventionally carries `xmlns` declarations whose URL values are
    // full of `/` bytes, which would truncate the span before `r:dm` is
    // ever reached (a literal `>` inside an attribute value, while
    // XML-legal, is never authored unescaped by any OOXML producer --
    // the same canonical-serialization assumption every raw scanner in
    // this crate already makes).
    let tag_end = text[rel_ids_start..].find('>')? + rel_ids_start;
    let tag_text = &text[rel_ids_start..tag_end];
    let needle = "r:dm=\"";
    let attr_start = tag_text.find(needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// Every diagram frame on `tree` that resolves a paintable dsp drawing:
/// [`crate::shape_kind::slide_diagram_frames`]'s classification, joined
/// against the package's own diagram parts (`r:dm` -> data part ->
/// `dsp:dataModelExt@relId` -> drawing part -> `dsp:spTree` walk), with
/// every scheme color resolved through `clr_map`/`scheme` immediately.
/// A frame whose chain breaks anywhere (dangling rel, missing part,
/// unparseable XML, no `dsp:dataModelExt`, an empty `dsp:spTree`)
/// contributes nothing — it keeps the pre-existing unpaintable-filter
/// behavior, never a half-painted diagram.
#[must_use]
pub fn resolve_slide_diagrams(
    tree: &ShapeTree,
    package: &Package,
    slide_part_name: &str,
    xml_limits: &XmlLimits,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(ObjectId, Vec<ResolvedDiagramShape>)> {
    slide_diagram_frames(tree)
        .into_iter()
        .filter_map(|(frame_id, dm_rid)| {
            let shapes = load_dsp_shapes(package, slide_part_name, &dm_rid, xml_limits)?;
            if shapes.is_empty() {
                return None;
            }
            let resolved = shapes
                .into_iter()
                .map(|s| ResolvedDiagramShape {
                    off_emu: s.off_emu,
                    ext_emu: s.ext_emu,
                    kind: s
                        .prst
                        .as_deref()
                        .map_or(PathKind::Rect, |p| preset_name_kind(p, "")),
                    fill: s
                        .fill_scheme
                        .as_deref()
                        .and_then(|n| resolve_scheme_color_name(n, clr_map, scheme))
                        .map(|rgb| ResolvedColor {
                            r: rgb.r,
                            g: rgb.g,
                            b: rgb.b,
                            a: 255,
                        }),
                    line: s
                        .line_scheme
                        .as_deref()
                        .and_then(|n| resolve_scheme_color_name(n, clr_map, scheme))
                        .map(|rgb| ResolvedColor {
                            r: rgb.r,
                            g: rgb.g,
                            b: rgb.b,
                            a: 255,
                        }),
                    text_color: s
                        .font_scheme
                        .as_deref()
                        .and_then(|n| resolve_scheme_color_name(n, clr_map, scheme))
                        .map(|rgb| ResolvedColor {
                            r: rgb.r,
                            g: rgb.g,
                            b: rgb.b,
                            a: 255,
                        }),
                    paragraphs: s.paragraphs,
                    anchor: s.anchor,
                    align: s.align,
                    insets: s.insets,
                })
                .collect();
            Some((frame_id, resolved))
        })
        .collect()
}

/// The still-raw (scheme names, not colors) form [`load_dsp_shapes`]
/// extracts, private to this module — [`resolve_slide_diagrams`] is the
/// only consumer and resolves it immediately.
struct RawDspShape {
    anchor: AnchorKind,
    align: AlignKind,
    insets: (i64, i64, i64, i64),
    off_emu: (i64, i64),
    ext_emu: (i64, i64),
    prst: Option<String>,
    fill_scheme: Option<String>,
    line_scheme: Option<String>,
    font_scheme: Option<String>,
    paragraphs: Vec<Vec<DiagramRun>>,
}

/// The two-part navigation chain: `(slide part, r:dm)` -> data part ->
/// its `dsp:dataModelExt@relId` -> `(slide part, relId)` -> drawing part
/// -> [`dsp_shapes_in_drawing`]. Both hops use the exact
/// `rel_graph().edge(...).navigable_target()` chain
/// [`crate::image`]'s `resolve_embed_bytes` already uses (dangling/
/// external/self-loop edges all resolve `None` there). `None` anywhere
/// degrades the whole frame to unpainted — see
/// [`resolve_slide_diagrams`]'s own doc comment.
fn load_dsp_shapes(
    package: &Package,
    slide_part_name: &str,
    dm_rid: &str,
    xml_limits: &XmlLimits,
) -> Option<Vec<RawDspShape>> {
    let data_part_name = package
        .rel_graph()
        .edge(slide_part_name, dm_rid)?
        .navigable_target()?;
    let data_tree = package.part(data_part_name)?.xml(xml_limits).ok()?;
    let data_model_ext =
        find_first_by_local_name(data_tree, data_tree.root_index(), b"dataModelExt")?;
    let drawing_rid = element_attr_utf8(data_tree, data_model_ext, b"relId")?;
    let drawing_part_name = package
        .rel_graph()
        .edge(slide_part_name, &drawing_rid)?
        .navigable_target()?;
    let drawing_tree = package.part(drawing_part_name)?.xml(xml_limits).ok()?;
    Some(dsp_shapes_in_drawing(drawing_tree))
}

/// Walk `dsp:drawing/dsp:spTree`'s **direct** `dsp:sp` children (see the
/// module doc comment for why direct-only) into [`RawDspShape`]s. A `sp`
/// with no parseable `a:xfrm` off+ext is skipped entirely — there is
/// nothing to place it with (same "skipped rather than fabricated"
/// posture as every other missing-transform site in this workspace).
fn dsp_shapes_in_drawing(tree: &RawTree) -> Vec<RawDspShape> {
    let Some(sp_tree) = find_first_by_local_name(tree, tree.root_index(), b"spTree") else {
        return Vec::new();
    };
    let RawKind::Element { children, .. } = &tree.node(sp_tree).kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        if local_tag(name) != b"sp" {
            continue;
        }
        if let Some(shape) = read_dsp_sp(tree, child) {
            out.push(shape);
        }
    }
    out
}

/// One `dsp:sp` -> [`RawDspShape`]; `None` without a complete
/// `spPr/a:xfrm` (off **and** ext).
fn read_dsp_sp(tree: &RawTree, sp: usize) -> Option<RawDspShape> {
    let sp_pr = direct_child_by_local(tree, sp, b"spPr")?;
    let xfrm = direct_child_by_local(tree, sp_pr, b"xfrm")?;
    let off = direct_child_by_local(tree, xfrm, b"off")?;
    let ext = direct_child_by_local(tree, xfrm, b"ext")?;
    let off_emu = (
        element_attr_i64(tree, off, b"x")?,
        element_attr_i64(tree, off, b"y")?,
    );
    let ext_emu = (
        element_attr_i64(tree, ext, b"cx")?,
        element_attr_i64(tree, ext, b"cy")?,
    );

    let prst = direct_child_by_local(tree, sp_pr, b"prstGeom")
        .and_then(|n| element_attr_utf8(tree, n, b"prst"));

    // Fill: spPr's own DIRECT solidFill child only -- a recursive search
    // would reach into `a:ln`'s own nested solidFill (the stroke color)
    // whenever the fill choice is absent.
    let fill_scheme = direct_child_by_local(tree, sp_pr, b"solidFill")
        .and_then(|n| scheme_color_name_in(tree, n));
    let line_scheme = direct_child_by_local(tree, sp_pr, b"ln")
        .and_then(|ln| direct_child_by_local(tree, ln, b"solidFill"))
        .and_then(|n| scheme_color_name_in(tree, n));
    // `dsp:sp`'s own `dsp:style/a:fontRef/a:schemeClr@val` -- a run with
    // no direct color (the common case: PowerPoint's diagram-drawing
    // fallback authors `a:rPr` bare, `<a:t>A</a:t>`, no `a:solidFill`
    // anywhere) inherits its character color from here, the same style-
    // matrix mechanism a plain `p:sp`'s `p:style/a:fontRef` already is
    // for `xenon-core::theme::shape_style_font_ref` -- `dsp:style` is a
    // different namespace but the identical local-name shape
    // (`a:fontRef` wraps the color ref directly, no `a:solidFill`
    // wrapper, unlike `spPr`'s fill/line above).
    let font_scheme = direct_child_by_local(tree, sp, b"style")
        .and_then(|style| direct_child_by_local(tree, style, b"fontRef"))
        .and_then(|font_ref| direct_child_by_local(tree, font_ref, b"schemeClr"))
        .and_then(|n| element_attr_utf8(tree, n, b"val"));

    let tx_body = direct_child_by_local(tree, sp, b"txBody");
    let paragraphs = tx_body
        .map(|tx| read_txbody_paragraphs(tree, tx))
        .unwrap_or_default();
    // `dsp:txBody/a:bodyPr`'s own anchor + insets, and the first
    // paragraph's own `a:pPr@algn` -- PowerPoint's diagram-drawing
    // fallback authors `anchor="ctr"`, `algn="ctr"` and explicit large
    // insets on every node shape, and painting them top-left-inset
    // instead was the whole visible defect on
    // `Test_Examples/pptx/lo_oox_smartart-groupshape.pptx` slide1.
    let body_pr = tx_body.and_then(|tx| direct_child_by_local(tree, tx, b"bodyPr"));
    let anchor = body_pr
        .and_then(|n| element_attr_utf8(tree, n, b"anchor"))
        .and_then(|s| anchor_kind_from_str(&s))
        .unwrap_or(AnchorKind::Top);
    let inset = |name: &[u8], default: i64| {
        body_pr
            .and_then(|n| element_attr_i64(tree, n, name))
            .unwrap_or(default)
    };
    let insets = (
        inset(b"lIns", DEFAULT_INS_LR_EMU),
        inset(b"tIns", DEFAULT_INS_TB_EMU),
        inset(b"rIns", DEFAULT_INS_LR_EMU),
        inset(b"bIns", DEFAULT_INS_TB_EMU),
    );
    let align = tx_body
        .and_then(|tx| direct_child_by_local(tree, tx, b"p"))
        .and_then(|para| direct_child_by_local(tree, para, b"pPr"))
        .and_then(|n| element_attr_utf8(tree, n, b"algn"))
        .and_then(|s| align_kind_from_str(&s))
        .unwrap_or(AlignKind::Left);

    Some(RawDspShape {
        anchor,
        align,
        insets,
        off_emu,
        ext_emu,
        prst,
        fill_scheme,
        line_scheme,
        font_scheme,
        paragraphs,
    })
}

/// ECMA-376's own default `a:bodyPr@lIns`/`@rIns` (0.1 inch) and
/// `@tIns`/`@bIns` (0.05 inch), in EMU -- the same two constants
/// [`crate::text`] applies to an ordinary shape's `a:bodyPr`, restated
/// here so the diagram reader has no dependency on that module's own
/// (private) inset defaults.
const DEFAULT_INS_LR_EMU: i64 = 91_440;
const DEFAULT_INS_TB_EMU: i64 = 45_720;

/// `ST_TextAnchoringType` -> [`AnchorKind`]. `just`/`dist` are ECMA's
/// two distributed variants; both behave as top-anchored here, the same
/// collapse [`crate::text`]'s own `a:bodyPr` reader applies.
fn anchor_kind_from_str(s: &str) -> Option<AnchorKind> {
    Some(match s {
        "t" | "just" | "dist" => AnchorKind::Top,
        "ctr" => AnchorKind::Center,
        "b" => AnchorKind::Bottom,
        _ => return None,
    })
}

/// `ST_TextAlignType` -> [`AlignKind`], the full seven-value lexical
/// space (the same mapping `crate::text`'s own private `align_kind_from_
/// str` performs; duplicated across the module boundary for the same
/// reason that one duplicates `xenon_model::lift`'s).
fn align_kind_from_str(s: &str) -> Option<AlignKind> {
    Some(match s {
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

/// A solidFill's own direct `a:schemeClr@val`, when that is the authored
/// choice — `None` for `a:srgbClr`/anything else (see the module doc
/// comment's disclosed scheme-only scope).
fn scheme_color_name_in(tree: &RawTree, solid_fill: usize) -> Option<String> {
    let scheme_clr = direct_child_by_local(tree, solid_fill, b"schemeClr")?;
    element_attr_utf8(tree, scheme_clr, b"val")
}

/// `dsp:txBody`'s direct `a:p` children, each its own direct `a:r` runs
/// (text via [`xenon_xml::text::element_text`]'s entity-decoding read,
/// size via a directly-authored `a:rPr@sz`) — the same paragraph/run
/// shape [`crate::table`]'s cell reader produces, over a parsed tree
/// instead of a raw span. A run with no `a:t` contributes an empty-text
/// entry (structurally present, nothing to shape), mirroring that
/// module's own posture.
fn read_txbody_paragraphs(tree: &RawTree, tx_body: usize) -> Vec<Vec<DiagramRun>> {
    let RawKind::Element { children, .. } = &tree.node(tx_body).kind else {
        return Vec::new();
    };
    let mut paragraphs = Vec::new();
    for &p in children {
        let RawKind::Element {
            name,
            children: p_children,
            ..
        } = &tree.node(p).kind
        else {
            continue;
        };
        if local_tag(name) != b"p" {
            continue;
        }
        let mut runs = Vec::new();
        for &r in p_children {
            let RawKind::Element { name, .. } = &tree.node(r).kind else {
                continue;
            };
            if local_tag(name) != b"r" {
                continue;
            }
            let sz_centipt = direct_child_by_local(tree, r, b"rPr")
                .and_then(|rpr| element_attr_utf8(tree, rpr, b"sz"))
                .and_then(|s| s.parse().ok());
            let text = direct_child_by_local(tree, r, b"t")
                .and_then(|t| xenon_xml::text::element_text(tree, t).ok())
                .unwrap_or_default();
            runs.push(DiagramRun { text, sz_centipt });
        }
        paragraphs.push(runs);
    }
    paragraphs
}

// ---------------------------------------------------------------------
// RawTree local-name helpers — this module's own copies, same tiny
// single-purpose shape as `crate::theme`'s own private ones (kept
// separate rather than shared, per that module's own "a future typed
// read path retires every raw-XML half together" note).
// ---------------------------------------------------------------------

fn find_first_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let n = tree.node(node);
    let RawKind::Element { name, children, .. } = &n.kind else {
        return None;
    };
    if local_tag(name) == local {
        return Some(node);
    }
    for &child in children {
        if let Some(found) = find_first_by_local_name(tree, child, local) {
            return Some(found);
        }
    }
    None
}

/// `node`'s first *direct* element child whose local name is `local` —
/// deliberately not recursive (see each call site's own comment for the
/// specific wrong element a recursive search would find).
fn direct_child_by_local(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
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

/// `node`'s own attribute `attr` (exact byte match, prefix included as
/// written), UTF-8-decoded. Diagram-part attribute values (rel ids,
/// preset names, scheme slot names, sizes) never carry entity
/// references, so a plain `from_utf8` read suffices — the same posture
/// as `crate::theme`'s own attribute reads.
fn element_attr_utf8(tree: &RawTree, node: usize, attr: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let a = attrs.iter().find(|a| a.name.as_slice() == attr)?;
    std::str::from_utf8(&a.value_raw).ok().map(str::to_string)
}

fn element_attr_i64(tree: &RawTree, node: usize, attr: &[u8]) -> Option<i64> {
    element_attr_utf8(tree, node, attr).and_then(|s| s.parse().ok())
}

/// The local element name of one `<tag …>`-starting byte span — same
/// helper as `crate::table`'s/`crate::shape_kind`'s own copies.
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

/// Byte offset just past `<` for a tag whose local name is `tag` — same
/// helper as `crate::table::find_tag_start`.
fn find_tag_start(text: &str, tag: &str) -> Option<usize> {
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find('<') {
        let start = search_from + rel + 1;
        let after = &text[start..];
        let name_end = after.find([' ', '\t', '\n', '\r', '/', '>'])?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(start);
        }
        search_from = start;
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::emit::Anchor;

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    /// Byte-for-byte the driving fixture's own `a:graphic` subtree
    /// (`lo_oox_smartart-groupshape.pptx` slide1, "Diagram 3").
    const FIXTURE_GRAPHIC_XML: &[u8] = br#"<a:graphic>
            <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram">
              <dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:dm="rId2" r:lo="rId3" r:qs="rId4" r:cs="rId5"/>
            </a:graphicData>
          </a:graphic>"#;

    #[test]
    fn diagram_data_rel_id_reads_the_fixtures_r_dm() {
        let bag = bag_with(FIXTURE_GRAPHIC_XML);
        assert_eq!(
            diagram_data_rel_id_in_graphic_frame_bag(&bag),
            Some("rId2".to_string())
        );
    }

    #[test]
    fn diagram_data_rel_id_none_without_a_graphic_entry_or_relids() {
        assert_eq!(
            diagram_data_rel_id_in_graphic_frame_bag(&UnknownBag::new()),
            None
        );
        let no_relids = bag_with(
            br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:graphic>"#,
        );
        assert_eq!(diagram_data_rel_id_in_graphic_frame_bag(&no_relids), None);
        // relIds present but no r:dm attribute at all -- nothing to chase.
        let no_dm = bag_with(
            br#"<a:graphic><a:graphicData uri="u"><dgm:relIds xmlns:r="urn:r" r:lo="rId3"/></a:graphicData></a:graphic>"#,
        );
        assert_eq!(diagram_data_rel_id_in_graphic_frame_bag(&no_dm), None);
    }

    /// A structural miniature of the fixture's own `drawing1.xml` (same
    /// element shapes, shortened values): two `dsp:sp` rects with
    /// scheme fill/line and one centered text run each, plus the
    /// `dsp:txXfrm` sibling that must NOT be misread as the shape xfrm.
    const MINI_DRAWING_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/><dsp:sp modelId="{X}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"><a:hueOff val="0"/></a:schemeClr></a:solidFill><a:ln w="12700"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:style><a:lnRef idx="2"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef><a:fillRef idx="1"><a:scrgbClr r="0" g="0" b="0"/></a:fillRef><a:effectRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dsp:style><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="6500"/><a:t>A</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="999" y="999"/><a:ext cx="9" cy="9"/></dsp:txXfrm></dsp:sp><dsp:sp modelId="{Y}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="100" y="700"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="112233"/></a:solidFill></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>B</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    /// FIDELITY regression (`Test_Examples/pptx/
    /// lo_oox_smartart-groupshape.pptx` slide1): a `dsp:sp`'s own
    /// `dsp:txBody/a:bodyPr@anchor`, `@?Ins` and first `a:pPr@algn` are
    /// read, so `crate::render` can centre the label instead of pinning
    /// it to the box's top-left inset. The sample drawing part's first
    /// shape authors `anchor="ctr"` + `algn="ctr"` and no explicit
    /// insets; its second authors a bare `a:bodyPr` and no `a:pPr`, so
    /// both must fall to the ECMA defaults.
    #[test]
    fn dsp_shapes_read_body_anchor_alignment_and_insets() {
        let tree = RawTree::parse(MINI_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].anchor, AnchorKind::Center);
        assert_eq!(shapes[0].align, AlignKind::Center);
        assert_eq!(
            shapes[0].insets,
            (91_440, 45_720, 91_440, 45_720),
            "an a:bodyPr with no explicit insets falls to the ECMA defaults"
        );
        assert_eq!(shapes[1].anchor, AnchorKind::Top);
        assert_eq!(shapes[1].align, AlignKind::Left);
    }

    fn dsp_shapes_in_drawing_reads_geometry_colors_and_text() {
        let tree = RawTree::parse(MINI_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        assert_eq!(shapes.len(), 2);

        let a = &shapes[0];
        assert_eq!(a.off_emu, (100, 200), "spPr xfrm off, never dsp:txXfrm's");
        assert_eq!(a.ext_emu, (300, 400));
        assert_eq!(a.prst.as_deref(), Some("rect"));
        assert_eq!(
            a.fill_scheme.as_deref(),
            Some("accent1"),
            "the fill's own schemeClr"
        );
        assert_eq!(
            a.line_scheme.as_deref(),
            Some("lt1"),
            "the a:ln-nested schemeClr, kept distinct from the fill's"
        );
        assert_eq!(
            a.font_scheme.as_deref(),
            Some("lt1"),
            "dsp:style/a:fontRef's own schemeClr, distinct from spPr's fill/line"
        );
        assert_eq!(a.paragraphs.len(), 1);
        assert_eq!(a.paragraphs[0].len(), 1);
        assert_eq!(a.paragraphs[0][0].text, "A");
        assert_eq!(a.paragraphs[0][0].sz_centipt, Some(6500));

        let b = &shapes[1];
        assert_eq!(b.off_emu, (100, 700));
        assert_eq!(b.prst.as_deref(), Some("ellipse"));
        assert_eq!(
            b.fill_scheme, None,
            "srgbClr is not a scheme color -- absent, never fabricated"
        );
        assert_eq!(b.line_scheme, None, "no a:ln authored at all");
        assert_eq!(b.font_scheme, None, "no dsp:style authored at all");
        assert_eq!(b.paragraphs[0][0].text, "B");
        assert_eq!(b.paragraphs[0][0].sz_centipt, None);
    }

    #[test]
    fn dsp_shapes_skip_an_sp_with_no_xfrm() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr/></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        assert!(dsp_shapes_in_drawing(&tree).is_empty());
    }

    #[test]
    fn data_model_ext_rel_id_is_found_in_a_data_part_shaped_tree() {
        // Structural miniature of the fixture's data1.xml extLst.
        let xml = br#"<dgm:dataModel xmlns:dgm="urn:dgm" xmlns:a="urn:a"><dgm:ptLst/><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="urn:dsp" relId="rId6" minVer="urn:m"/></a:ext></dgm:extLst></dgm:dataModel>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let node = find_first_by_local_name(&tree, tree.root_index(), b"dataModelExt")
            .expect("dataModelExt found");
        assert_eq!(
            element_attr_utf8(&tree, node, b"relId").as_deref(),
            Some("rId6")
        );
    }
}
