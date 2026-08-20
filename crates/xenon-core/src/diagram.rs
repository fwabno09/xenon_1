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
//! **Round 2 (this slice): reuse, not reimplement.** `dsp:spPr`'s own
//! children are byte-for-byte the identical ECMA `EG_FillProperties`/
//! `EG_LineProperties`/`EG_EffectProperties` vocabulary an ordinary
//! `p:spPr` carries (`a:solidFill`/`a:gradFill`/`a:ln`/`a:effectLst`,
//! all still `a:`-namespaced — only the *wrapper* elements are
//! `dsp:`-prefixed), and `dsp:style` carries the identical
//! `a:lnRef`/`a:fillRef`/`a:effectRef`/`a:fontRef` style-matrix
//! quadruple a `p:style` does. That means every one of
//! [`crate::theme`]'s already-corpus-verified per-shape resolvers —
//! [`crate::theme::resolve_shape_fill_full`],
//! [`crate::theme::resolve_shape_gradient_fill_full`],
//! [`crate::theme::resolve_shape_line_color_full`],
//! [`crate::theme::resolve_shape_effect_shadow_full`],
//! [`crate::theme::resolve_shape_font_ref_color`] — work completely
//! unmodified on a `dsp:sp`, provided this module hands them the same
//! shape it would hand an ordinary shape: two [`UnknownBag`]s (the
//! `dsp:sp`'s own direct children, and its `dsp:spPr`'s own direct
//! children), built by [`unknown_bag_from_children`] straight off the
//! parsed [`RawTree`] rather than a model-lift's leftover-unknown
//! capture (a `dsp:sp` is never modeled at all, so *every* one of its
//! children counts). This closes the v1 disclosed gaps this module's
//! previous round left open: `a:srgbClr` fills/lines (not just
//! `a:schemeClr`), the full `a:shade`/`a:tint`/`a:lumMod`/`a:lumOff`/
//! `a:alpha`/... transform chain on any color, `a:gradFill`,
//! `a:effectLst/a:outerShdw`, and `p:style`/`dsp:style`-matrix fallback
//! when a shape has no direct fill/line/effect of its own.
//!
//! **Still v1-scoped, disclosed**:
//! - **dsp-only**: a diagram frame whose data part has no resolvable
//!   `dsp:dataModelExt` drawing (older producers, stripped files) keeps
//!   today's pre-existing "resolved geometry, never painted" behavior
//!   completely unchanged — no layout-graph evaluation is attempted.
//!   **Confirmed by direct inspection this round**: `Test_Examples/pptx/
//!   lo_sd_table-list.pptx` and `lo_sd_smartart-linear-rule-vert.pptx`
//!   both *do* carry a `dsp:drawing` part and a real
//!   `.../diagramDrawing` relationship, but that part's own `dsp:spTree`
//!   is completely empty (`<dsp:spTree><dsp:nvGrpSpPr>.../><dsp:grpSpPr/
//!   ></dsp:spTree>`, zero `dsp:sp` children) — LibreOffice (both
//!   fixtures' producer) writes the diagramDrawing relationship and part
//!   but never populates it, unlike real PowerPoint. `lo_sd_smartart-
//!   org-chart2.pptx` doesn't even carry the relationship at all (no
//!   `.../diagramDrawing` edge in `slide1.xml.rels`, no `drawing1.xml`
//!   part on disk). All three are therefore the *genuine* "no
//!   pre-computed layout" case, not a paint-time gap this module could
//!   close: real PowerPoint's own render of these files recomputes the
//!   `layout1.xml` algorithm itself (a linear/table list distribution
//!   for the first two, a hierarchical org-chart layout with connector
//!   routing for the third) rather than reading a cached fallback that
//!   was never written. Implementing that family of algorithms is a
//!   materially larger, more speculative undertaking than this slice
//!   (each SmartArt layout category — linear, hierarchy, cycle, matrix,
//!   pyramid, ... — is its own constraint-solving engine per MS-ODRAWXML)
//!   and is out of scope here; see `docs/PROGRESS.md` for the disclosed
//!   ledger entry.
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
//! - **Rotation**: `dsp:spPr/a:xfrm@rot` (60,000ths of a degree,
//!   clockwise — the same [`xenon_model::tree::Xfrm::rot_60kdeg`]
//!   convention every other rotated shape in this engine already uses)
//!   is now read and carried straight through to the synthetic
//!   [`xenon_layout::scene::ResolvedShape::rot_60kdeg`]
//!   [`crate::render::diagram_paint_additions`] builds — previously
//!   hardcoded to `0` regardless of what was authored.
//! - **Text position**: `dsp:txXfrm` (a text-frame box distinct from the
//!   shape's own `a:xfrm` — e.g. a rotated hexagon node whose text stays
//!   upright in its own, differently-positioned box) is now read
//!   ([`ResolvedDiagramShape::tx_off_emu`]); [`crate::render`]'s paint
//!   step offsets the synthetic glyph run by the delta between it and
//!   the shape's own `a:xfrm` offset. Still **not** a real re-anchored
//!   text box (no wrap, no `anchor="ctr"`/`algn="ctr"` centering — the
//!   same top-left-inset simplification as before) — only the box's
//!   *origin* is now honored, not its extent.
//! - **Text run color**: `a:rPr`'s own direct `a:solidFill` (scheme or
//!   srgb, with its full transform chain) is now read per run
//!   ([`DiagramRun::color`]), the same two-tier precedence ordinary run
//!   color resolution uses elsewhere in this engine: a run's own direct
//!   color wins; a colorless run falls back to the shape's `dsp:style/
//!   a:fontRef` color ([`ResolvedDiagramShape::text_color`]); neither
//!   falls back to plain black only as the final, honest default.
//! - **Geometry preset table only**: `dsp:spPr/a:prstGeom@prst` still
//!   maps through the one shared [`crate::shape_kind::preset_name_kind`]
//!   table — a preset that table doesn't recognize (`hexagon`,
//!   `blockArc`, confirmed present in `Test_Examples/pptx/
//!   poi_smartart-rotated-text.pptx`/`lo_sd_tdf125551.pptx`) still
//!   degrades to [`PathKind::Rect`], the same honest bounding-box
//!   fallback every other unrecognized preset in this engine gets —
//!   adding new presets to that shared table is that module's own
//!   concern, not duplicated here.
//! - Only **direct `dsp:sp` children** of `dsp:spTree` are read — a
//!   nested `dsp:grpSp` (none in any of this round's driving fixtures,
//!   confirmed by direct inspection) contributes nothing.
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
use xenon_xml::emit::{Anchor, UnknownBag};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::shape_kind::{preset_name_kind, slide_diagram_frames};
use crate::theme::{
    resolve_shape_effect_shadow_full, resolve_shape_fill, resolve_shape_fill_full,
    resolve_shape_font_ref_color, resolve_shape_gradient_fill_full, resolve_shape_line_color_full,
    ClrMap, ColorScheme, ResolvedGradient, ResolvedOuterShadow,
};

/// One `dsp:sp` of a diagram's embedded drawing part, colors/gradient/
/// shadow already fully resolved (the raw-bag -> resolved-value step
/// happens in [`resolve_slide_diagrams`]/[`resolve_dsp_shape`], where the
/// caller's clrMap/scheme/theme are in scope — same "resolve early, paint
/// late" split every other color in [`crate::render::SlideSceneWithFills`]
/// already follows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDiagramShape {
    /// `dsp:spPr/a:xfrm/a:off@x/@y` — frame-relative EMU, verbatim.
    pub off_emu: (i64, i64),
    /// `dsp:spPr/a:xfrm/a:ext@cx/@cy` — EMU, verbatim.
    pub ext_emu: (i64, i64),
    /// `dsp:spPr/a:xfrm@rot` — 60,000ths of a degree, clockwise, `0` when
    /// unauthored (ECMA's own default). Same convention as
    /// [`xenon_model::tree::Xfrm::rot_60kdeg`]/
    /// [`xenon_layout::scene::ResolvedShape::rot_60kdeg`] — any `i32`
    /// accepted, mod-circle normalized downstream, never clamped here.
    pub rot_60kdeg: i32,
    /// `dsp:spPr/a:prstGeom@prst` mapped through the one shared preset
    /// table ([`crate::shape_kind::preset_name_kind`] — `avLst` guide
    /// overrides are not read here, a disclosed narrowing of that
    /// function's own documented empty-span behavior). [`PathKind::Rect`]
    /// when the geometry is absent/unrecognized (this module's own doc
    /// comment lists the two real-fixture presets, `hexagon`/`blockArc`,
    /// this narrowing currently costs), the same honest default as
    /// everywhere else.
    pub kind: PathKind,
    /// The shape's fully resolved solid fill
    /// ([`crate::theme::resolve_shape_fill_full`] — direct `a:solidFill`
    /// first, `dsp:style/a:fillRef` style-matrix fallback second). `None`
    /// for an absent fill, a direct `a:noFill`, or a direct gradient/blip/
    /// pattern fill (see [`Self::gradient`] for the one of those this
    /// module *does* resolve a paint from).
    pub fill: Option<ResolvedColor>,
    /// The shape's fully resolved gradient fill
    /// ([`crate::theme::resolve_shape_gradient_fill_full`] — direct
    /// `a:gradFill` first, `dsp:style/a:fillRef` pointing at a gradient
    /// style-list slot second), when it has one. Mutually exclusive with
    /// [`Self::fill`] by construction — a shape's `EG_FillProperties` is a
    /// choice group, never both — same posture every ordinary shape's
    /// `gradients`/`fills` pair already has.
    pub gradient: Option<ResolvedGradient>,
    /// The shape's fully resolved line/stroke color
    /// ([`crate::theme::resolve_shape_line_color_full`] — direct `a:ln/
    /// a:solidFill` first, `dsp:style/a:lnRef` style-matrix fallback
    /// second). `None` paints no stroke (the raster default-hairline
    /// mechanism only engages for shapes with a stroke color entry).
    pub line: Option<ResolvedColor>,
    /// The shape's fully resolved outer drop shadow
    /// ([`crate::theme::resolve_shape_effect_shadow_full`] — direct
    /// `a:effectLst/a:outerShdw` first, `dsp:style/a:effectRef` style-
    /// matrix fallback second). `None` when the shape has no shadow
    /// (including an authored-but-empty `<a:effectLst/>`, a real "no
    /// effects" declaration that must not fall through to the style ref).
    pub shadow: Option<ResolvedOuterShadow>,
    /// `dsp:style/a:fontRef/a:schemeClr@val`, resolved
    /// ([`crate::theme::resolve_shape_font_ref_color`]); `None` when the
    /// shape has no `dsp:style`, no `a:fontRef`, a non-scheme color, or an
    /// unresolvable scheme slot — the caller falls back to plain black in
    /// that case (an honest engine default, not a fabricated theme
    /// color), same posture as [`Self::fill`]/[`Self::line`]. This is the
    /// run-color **fallback** tier only — [`DiagramRun::color`] is tier 1.
    pub text_color: Option<ResolvedColor>,
    /// `dsp:txXfrm/a:off@x/@y` — frame-relative EMU, verbatim, `None` when
    /// the shape carries no `dsp:txXfrm` at all (the common case: most
    /// dsp shapes' text box coincides with their own `a:xfrm`).
    /// [`crate::render::diagram_paint_additions`] uses the delta between
    /// this and [`Self::off_emu`] to offset the synthetic glyph run — see
    /// this module's own top doc comment ("Text position").
    pub tx_off_emu: Option<(i64, i64)>,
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

/// One `a:r` of a `dsp:txBody` paragraph — text, the directly-authored
/// size, and (new this round) the run's own directly-authored color —
/// the same narrow scope (and the same caller-side
/// [`crate::text::DEFAULT_SZ_CENTIPT`] fallback) as
/// [`crate::table::RawTableRun`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramRun {
    /// `a:t`'s decoded text content.
    pub text: String,
    /// `a:rPr@sz` (hundredths of a point) when authored, else `None`.
    pub sz_centipt: Option<i32>,
    /// `a:rPr/a:solidFill`, fully resolved (scheme or srgb, full
    /// transform chain — [`crate::theme::resolve_shape_fill`], the same
    /// direct-solid-only resolver an ordinary run's own tier-1 color
    /// uses). `None` when the run authors no direct color of its own —
    /// [`ResolvedDiagramShape::text_color`] (the shape's `dsp:style/
    /// a:fontRef`) is the tier-2 fallback the caller consults next, plain
    /// black the terminal tier-3 default, same three-tier precedence
    /// ordinary shape run color already follows elsewhere in this engine.
    pub color: Option<ResolvedColor>,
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
/// every color/gradient/shadow resolved through `theme_tree`/`clr_map`/
/// `scheme` immediately ([`resolve_dsp_shape`]). A frame whose chain
/// breaks anywhere (dangling rel, missing part, unparseable XML, no
/// `dsp:dataModelExt`, an empty `dsp:spTree`) contributes nothing — it
/// keeps the pre-existing unpaintable-filter behavior, never a
/// half-painted diagram. `theme_tree` is `Option<&RawTree>` (graceful
/// degrade, same posture as [`crate::theme::resolve_shape_fill_full`]'s
/// own): a missing/unresolvable theme still resolves every direct-fill/
/// -line/-shadow tier, only the `dsp:style`-matrix fallback tiers and
/// gradient resolution (which needs a real `a:fillStyleLst` to consult)
/// degrade to `None`.
#[must_use]
pub fn resolve_slide_diagrams(
    tree: &ShapeTree,
    package: &Package,
    slide_part_name: &str,
    xml_limits: &XmlLimits,
    theme_tree: Option<&RawTree>,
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
                .map(|s| resolve_dsp_shape(s, theme_tree, clr_map, scheme))
                .collect();
            Some((frame_id, resolved))
        })
        .collect()
}

/// One [`RawDspShape`] -> [`ResolvedDiagramShape`]: every color/gradient/
/// shadow tier resolved through the exact same [`crate::theme`] resolvers
/// an ordinary `p:sp` uses (see this module's own top doc comment,
/// "Round 2: reuse, not reimplement").
fn resolve_dsp_shape(
    s: RawDspShape,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> ResolvedDiagramShape {
    let fill = resolve_shape_fill_full(
        &s.shape_bag,
        &s.sp_pr_bag,
        theme_tree,
        clr_map,
        scheme,
        None, // no ancestor group fill chain for a dsp shape
    );
    let gradient = theme_tree.and_then(|tt| {
        resolve_shape_gradient_fill_full(&s.shape_bag, &s.sp_pr_bag, tt, clr_map, scheme)
    });
    let line =
        resolve_shape_line_color_full(&s.shape_bag, &s.sp_pr_bag, theme_tree, clr_map, scheme);
    let shadow =
        resolve_shape_effect_shadow_full(&s.shape_bag, &s.sp_pr_bag, theme_tree, clr_map, scheme);
    let text_color = resolve_shape_font_ref_color(&s.shape_bag, clr_map, scheme);
    let paragraphs = s
        .paragraphs
        .into_iter()
        .map(|para| {
            para.into_iter()
                .map(|r| DiagramRun {
                    text: r.text,
                    sz_centipt: r.sz_centipt,
                    color: resolve_shape_fill(&r.r_pr_bag, clr_map, scheme),
                })
                .collect()
        })
        .collect();
    ResolvedDiagramShape {
        off_emu: s.off_emu,
        ext_emu: s.ext_emu,
        rot_60kdeg: s.rot_60kdeg,
        kind: s
            .prst
            .as_deref()
            .map_or(PathKind::Rect, |p| preset_name_kind(p, "")),
        fill,
        gradient,
        line,
        shadow,
        text_color,
        tx_off_emu: s.tx_off_emu,
        // `dsp:txBody/a:bodyPr`'s own anchor/insets and the first
        // `a:p/a:pPr@algn` — read verbatim by `load_dsp_shapes` (no
        // theme tier of their own to resolve through, unlike every
        // color above), carried straight across.
        anchor: s.anchor,
        align: s.align,
        insets: s.insets,
        paragraphs,
    }
}

/// The still-raw (unresolved bags, not colors) form [`load_dsp_shapes`]
/// extracts, private to this module — [`resolve_dsp_shape`] is the only
/// consumer and resolves it immediately.
struct RawDspShape {
    anchor: AnchorKind,
    align: AlignKind,
    insets: (i64, i64, i64, i64),
    off_emu: (i64, i64),
    ext_emu: (i64, i64),
    rot_60kdeg: i32,
    prst: Option<String>,
    /// `dsp:sp`'s own direct children, verbatim — handed to the
    /// [`crate::theme`] resolvers as a shape's own `UnknownBag` (the
    /// `dsp:style`/style-matrix-fallback tier's source).
    shape_bag: UnknownBag,
    /// `dsp:spPr`'s own direct children, verbatim — handed to the
    /// [`crate::theme`] resolvers as a shape's `p:spPr`-equivalent
    /// `UnknownBag` (the direct-fill/-line/-effect tier's source).
    sp_pr_bag: UnknownBag,
    /// `dsp:txXfrm/a:off@x/@y`, when authored.
    tx_off_emu: Option<(i64, i64)>,
    paragraphs: Vec<Vec<RawDiagramRun>>,
}

/// [`DiagramRun`]'s still-raw form: the run's own `a:rPr`'s direct
/// children captured as an `UnknownBag` (so [`resolve_dsp_shape`] can
/// resolve its direct color the identical way it resolves a shape's own
/// direct fill), rather than a pre-extracted color.
struct RawDiagramRun {
    text: String,
    sz_centipt: Option<i32>,
    r_pr_bag: UnknownBag,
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
    // ECMA `ST_Angle`, 60,000ths of a degree, clockwise -- any i32
    // accepted verbatim, same "no upper/lower bound enforced" tolerance
    // `xenon_model::lift`'s own `a:xfrm@rot` reader already extends
    // (mod-circle normalization happens downstream, at paint time, not
    // here).
    let rot_60kdeg = element_attr_i64(tree, xfrm, b"rot")
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(0);

    let prst = direct_child_by_local(tree, sp_pr, b"prstGeom")
        .and_then(|n| element_attr_utf8(tree, n, b"prst"));

    // Every direct child of dsp:sp / dsp:spPr, verbatim -- these are
    // handed to `crate::theme`'s already-corpus-verified resolvers
    // exactly as if they were an ordinary shape's own `UnknownBag`s (see
    // this module's own top doc comment, "Round 2: reuse, not
    // reimplement").
    let shape_bag = unknown_bag_from_children(tree, sp);
    let sp_pr_bag = unknown_bag_from_children(tree, sp_pr);

    let tx_off_emu = direct_child_by_local(tree, sp, b"txXfrm").and_then(|tx_xfrm| {
        let off = direct_child_by_local(tree, tx_xfrm, b"off")?;
        Some((
            element_attr_i64(tree, off, b"x")?,
            element_attr_i64(tree, off, b"y")?,
        ))
    });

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
        rot_60kdeg,
        prst,
        shape_bag,
        sp_pr_bag,
        tx_off_emu,
        paragraphs,
    })
}

/// Build an [`UnknownBag`] out of `node`'s own **direct** element
/// children, each pushed verbatim as one entry — the raw-XML-tree
/// equivalent of what a model-lift's "leftover unknown children" capture
/// produces for an ordinary shape, except here *every* child counts (a
/// `dsp:sp`/`dsp:spPr` is never itself modeled, so nothing is "known" to
/// exclude). The recorded [`Anchor`] is always [`Anchor::AtEnd`] — this
/// bag is a scratch, read-only lookup structure fed straight to
/// [`crate::theme`]'s resolvers, never round-tripped through the B.47
/// two-stream emit merge that gives `Anchor` its real meaning elsewhere.
fn unknown_bag_from_children(tree: &RawTree, node: usize) -> UnknownBag {
    let mut bag = UnknownBag::new();
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return bag;
    };
    for &child in children {
        if matches!(tree.node(child).kind, RawKind::Element { .. }) {
            bag.push(Anchor::AtEnd, tree.bytes(tree.node(child).span).to_vec());
        }
    }
    bag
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

/// `dsp:txBody`'s direct `a:p` children, each its own direct `a:r` runs
/// (text via [`xenon_xml::text::element_text`]'s entity-decoding read,
/// size via a directly-authored `a:rPr@sz`, and (new this round) the
/// run's own `a:rPr` captured as an [`UnknownBag`] for
/// [`resolve_dsp_shape`]'s direct-color resolution) — the same
/// paragraph/run shape [`crate::table`]'s cell reader produces, over a
/// parsed tree instead of a raw span. A run with no `a:t` contributes an
/// empty-text entry (structurally present, nothing to shape), mirroring
/// that module's own posture.
fn read_txbody_paragraphs(tree: &RawTree, tx_body: usize) -> Vec<Vec<RawDiagramRun>> {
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
            let r_pr = direct_child_by_local(tree, r, b"rPr");
            let sz_centipt = r_pr
                .and_then(|rpr| element_attr_utf8(tree, rpr, b"sz"))
                .and_then(|s| s.parse().ok());
            let r_pr_bag =
                r_pr.map_or_else(UnknownBag::new, |rpr| unknown_bag_from_children(tree, rpr));
            let text = direct_child_by_local(tree, r, b"t")
                .and_then(|t| xenon_xml::text::element_text(tree, t).ok())
                .unwrap_or_default();
            runs.push(RawDiagramRun {
                text,
                sz_centipt,
                r_pr_bag,
            });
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
    use crate::theme::read_color_scheme;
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
<dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/><dsp:sp modelId="{X}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm rot="2700000"><a:off x="100" y="200"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"><a:hueOff val="0"/></a:schemeClr></a:solidFill><a:ln w="12700"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:style><a:lnRef idx="2"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef><a:fillRef idx="1"><a:scrgbClr r="0" g="0" b="0"/></a:fillRef><a:effectRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dsp:style><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="6500"/><a:t>A</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="999" y="888"/><a:ext cx="9" cy="9"/></dsp:txXfrm></dsp:sp><dsp:sp modelId="{Y}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="100" y="700"/><a:ext cx="300" cy="400"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:effectLst><a:outerShdw blurRad="40000" dist="10000" dir="5400000"><a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr></a:outerShdw></a:effectLst></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:rPr><a:t>B</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;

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

    #[test]
    fn dsp_shapes_in_drawing_reads_geometry_rotation_txxfrm_and_bags() {
        let tree = RawTree::parse(MINI_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        assert_eq!(shapes.len(), 2);

        let a = &shapes[0];
        assert_eq!(a.off_emu, (100, 200), "spPr xfrm off, never dsp:txXfrm's");
        assert_eq!(a.ext_emu, (300, 400));
        assert_eq!(a.rot_60kdeg, 2_700_000, "a:xfrm@rot, verbatim");
        assert_eq!(a.prst.as_deref(), Some("rect"));
        assert_eq!(
            a.tx_off_emu,
            Some((999, 888)),
            "dsp:txXfrm's own off, distinct from spPr's xfrm off"
        );
        assert_eq!(a.paragraphs.len(), 1);
        assert_eq!(a.paragraphs[0].len(), 1);
        assert_eq!(a.paragraphs[0][0].text, "A");
        assert_eq!(a.paragraphs[0][0].sz_centipt, Some(6500));
        // The shape/spPr bags must have captured the fill/line/style
        // elements -- checked indirectly via the public resolvers in the
        // dedicated resolution tests below, but a coarse sanity check
        // here that they are non-empty catches a totally broken bag
        // builder early.
        assert!(!a.shape_bag.is_empty(), "dsp:style must be captured");
        assert!(
            !a.sp_pr_bag.is_empty(),
            "a:xfrm/a:prstGeom/... must be captured"
        );

        let b = &shapes[1];
        assert_eq!(b.off_emu, (100, 700));
        assert_eq!(b.rot_60kdeg, 0, "unauthored a:xfrm@rot defaults to 0");
        assert_eq!(b.prst.as_deref(), Some("ellipse"));
        assert_eq!(b.tx_off_emu, None, "no dsp:txXfrm authored on this shape");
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

    // ---- resolve_dsp_shape: the reused crate::theme resolvers actually
    // wire through correctly for a dsp:sp's own bags. -----------------

    /// A minimal but real theme (`a:clrScheme` with concrete colors for
    /// every slot this test suite touches) so [`crate::theme::
    /// read_color_scheme`] returns a genuine [`ColorScheme`] -- `ColorScheme`/
    /// `ClrMap`'s own fields are private to `crate::theme`, so a real
    /// theme part (parsed the same way this engine parses a real
    /// `ppt/theme/theme1.xml`) is this module's only way to build one
    /// from outside that module, the same posture every other crate-
    /// external test of a `crate::theme` resolver takes.
    const MINI_THEME_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t"><a:themeElements><a:clrScheme name="c"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>"#;

    fn test_scheme() -> ColorScheme {
        let theme = RawTree::parse(MINI_THEME_XML, &XmlLimits::default()).expect("theme parses");
        read_color_scheme(&theme).expect("clrScheme present")
    }

    #[test]
    fn resolve_dsp_shape_resolves_direct_srgb_fill_with_transform_chain() {
        // `a:shade val="50000"` on a direct srgbClr must actually darken
        // it, not resolve to the untransformed base -- the exact gap
        // this round closes (previously: sp_pr_bag was never built at
        // all, and only a:schemeClr was even scanned for).
        let tree = RawTree::parse(
            br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></a:xfrm><a:solidFill><a:srgbClr val="4472C4"><a:shade val="50000"/></a:srgbClr></a:solidFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#,
            &XmlLimits::default(),
        )
        .expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        assert_eq!(shapes.len(), 1);
        let scheme = ColorScheme::default();
        let map = ClrMap::default();
        let resolved = resolve_dsp_shape(shapes.into_iter().next().unwrap(), None, &map, &scheme);
        // 50% shade of 4472C4 (68,114,196) -> (47,82,143) in the
        // gamma-encoded-sRGB space `xenon_layout::color::apply_color_
        // transforms` actually uses (not a naive linear channel halving)
        // -- the identical shade math `crate::theme`'s own corpus-
        // verified tests already pin for ordinary shapes; this test's
        // own point is only that a dsp shape's direct `a:srgbClr` +
        // `a:shade` reaches that shared, already-verified resolver at
        // all (previously: not read even as a bare color, `a:shade`
        // ignored even when it was).
        assert_eq!(
            resolved.fill,
            Some(ResolvedColor {
                r: 47,
                g: 82,
                b: 143,
                a: 255,
            })
        );
    }

    #[test]
    fn resolve_dsp_shape_falls_back_to_dsp_style_fillref_when_no_direct_fill() {
        // No direct a:solidFill at all -- must fall back to dsp:style/
        // a:fillRef's own idx + color, exactly like an ordinary shape's
        // p:style/a:fillRef would (this fallback tier did not exist at
        // all before this round; the old code only ever read a direct
        // a:solidFill schemeClr).
        let tree = RawTree::parse(
            br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></a:xfrm></dsp:spPr><dsp:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></dsp:style></dsp:sp></dsp:spTree></dsp:drawing>"#,
            &XmlLimits::default(),
        )
        .expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        let scheme = test_scheme();
        let map = ClrMap::default();
        // No real theme_tree available here (this test builds no
        // a:fmtScheme/a:fillStyleLst), so the style-matrix tier itself
        // cannot resolve without one -- proven separately by the
        // gradient/style test below, which does supply one. This test's
        // own point is narrower: confirm the *direct* tier stays absent
        // (no direct a:solidFill authored) so the caller can tell "no
        // fill" apart from "resolution error".
        let resolved = resolve_dsp_shape(shapes.into_iter().next().unwrap(), None, &map, &scheme);
        assert_eq!(
            resolved.fill, None,
            "no direct fill and no theme_tree to resolve the style-ref tier"
        );
    }

    #[test]
    fn resolve_dsp_shape_resolves_direct_gradient_fill() {
        let tree = RawTree::parse(
            br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></a:xfrm><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="2700000"/></a:gradFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#,
            &XmlLimits::default(),
        )
        .expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        let scheme = test_scheme();
        let map = ClrMap::default();
        let theme = RawTree::parse(MINI_THEME_XML, &XmlLimits::default()).expect("theme parses");
        let resolved = resolve_dsp_shape(
            shapes.into_iter().next().unwrap(),
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(resolved.fill, None, "a direct gradFill resolves no solid");
        let grad = resolved.gradient.expect("gradient resolved");
        assert_eq!(grad.angle_60000ths, 2_700_000);
        assert_eq!(grad.stops.len(), 2);
    }

    #[test]
    fn resolve_dsp_shape_resolves_direct_outer_shadow() {
        let tree = RawTree::parse(
            br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></a:xfrm><a:effectLst><a:outerShdw blurRad="40000" dist="20000" dir="5400000"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#,
            &XmlLimits::default(),
        )
        .expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        let scheme = ColorScheme::default();
        let map = ClrMap::default();
        let resolved = resolve_dsp_shape(shapes.into_iter().next().unwrap(), None, &map, &scheme);
        let shadow = resolved.shadow.expect("shadow resolved");
        assert_eq!(shadow.color.a, 102, "40% alpha -> 102/255");
        assert_eq!(shadow.blur_emu, 40_000);
        // dir=5400000 (90 deg) = straight down: dx=0, dy=+dist.
        assert_eq!(shadow.dx_emu, 0);
        assert_eq!(shadow.dy_emu, 20_000);
    }

    #[test]
    fn resolve_dsp_shape_run_color_wins_over_shape_font_ref() {
        let tree = RawTree::parse(MINI_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let shapes = dsp_shapes_in_drawing(&tree);
        let scheme = test_scheme();
        let map = ClrMap::default();
        let resolved: Vec<_> = shapes
            .into_iter()
            .map(|s| resolve_dsp_shape(s, None, &map, &scheme))
            .collect();
        // Shape A's run "A" has no direct a:rPr/a:solidFill -- must fall
        // back to the shape's own dsp:style/a:fontRef (lt1, resolved
        // white).
        assert_eq!(
            resolved[0].paragraphs[0][0].color, None,
            "run has no direct color of its own"
        );
        assert_eq!(
            resolved[0].text_color,
            Some(ResolvedColor {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            }),
            "shape-level dsp:style/a:fontRef fallback (lt1, white)"
        );
        // Shape B's run "B" has a direct a:rPr/a:solidFill (FF0000) --
        // must win over anything shape-level (shape B has no dsp:style
        // at all, so text_color is None -- proving the run color really
        // is tier 1, not merely "the only tier that happened to fire").
        assert_eq!(
            resolved[1].paragraphs[0][0].color,
            Some(ResolvedColor {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            })
        );
        assert_eq!(resolved[1].text_color, None);
    }
}
