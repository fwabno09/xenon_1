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

use std::collections::HashMap;

use xenon_layout::color::ResolvedColor;
use xenon_layout::math::round_emu;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeTree;
use xenon_model::tree::{AlignKind, AnchorKind, ShapeNode};
use xenon_raster::scene::PathKind;
use xenon_xml::emit::{Anchor, UnknownBag};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::shape_kind::{preset_name_kind, DIAGRAM_GRAPHIC_DATA_URI};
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
    diagram_frames_with_rel_ids(tree)
        .into_iter()
        .filter_map(|frame_ref| {
            if let Some(shapes) =
                load_dsp_shapes(package, slide_part_name, &frame_ref.dm_rid, xml_limits)
            {
                if !shapes.is_empty() {
                    let resolved = shapes
                        .into_iter()
                        .map(|s| resolve_dsp_shape(s, theme_tree, clr_map, scheme))
                        .collect();
                    return Some((frame_ref.frame_id, resolved));
                }
            }
            // Empty/absent `dsp:spTree` -- try the one computed-layout
            // fallback this engine knows (`hList3`/"Table List"; see that
            // section's own doc comment below). `None` here (any other
            // layout, or a structural precondition this fallback couldn't
            // confirm) keeps the pre-existing "contributes nothing" posture
            // — never a half-painted or fabricated diagram.
            let fallback = hlist3_fallback_shapes(
                package,
                slide_part_name,
                &frame_ref,
                xml_limits,
                theme_tree,
                clr_map,
                scheme,
            )?;
            if fallback.is_empty() {
                return None;
            }
            Some((frame_ref.frame_id, fallback))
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

// ---------------------------------------------------------------------
// Table List (`hList3`) computed-layout fallback.
//
// `resolve_slide_diagrams`'s dsp path (above) leaves a frame unpainted
// whenever the diagram's `.../diagramDrawing` relationship carries a
// `dsp:spTree` with zero `dsp:sp` children -- confirmed by direct
// inspection to be `Test_Examples/pptx/lo_sd_table-list.pptx`'s actual
// case (LibreOffice, this fixture's producer, writes the relationship
// and part but never populates the cached fallback PowerPoint itself
// would write). There is genuinely no pre-computed shape geometry
// anywhere in the file for that fixture; painting it at all means
// evaluating `layout1.xml`'s own algorithm graph -- normally "a large
// engine of its own" (this module's own top doc comment), but this one
// specific layout turned out to be a tractable, honestly-scoped slice of
// that, not the general case:
//
// `urn:microsoft.com/office/officeart/2005/8/layout/hList3` (PowerPoint's
// built-in "Table List" SmartArt gallery item -- a fixed, never-user-
// edited layout definition, byte-identical across every file that uses
// it) defines exactly four algorithm types, all among the simplest ECMA
// offers: a `composite` root that positions three named children (a
// full-width "roof" title band, a "pillars" row, and a thin "base" band)
// at *explicit* `dgm:constrLst` fractions of its own w/h (no implicit
// stacking/defaulting needed -- every one of the three bands' w/h/t is
// directly authored); a `tx` (plain text box, no further layout of its
// own) for the roof/pillar/base leaves; and one `lin` (linear) algorithm
// for the pillars row, whose own children (`pillar1` + a `forEach`-
// repeated `pillarX` per second-level data node) each request exactly
// 100% of the row's own w/h -- i.e. every child asks for an equal share,
// which forces "lin"'s distribution to be pure equal division, not a
// general weighted/proportional case this module would have to guess at.
//
// Every fraction below is *read* from the file's own `layout1.xml` at
// render time (never hardcoded), and the whole geometry model was cross-
// checked against real PowerPoint 16.0's own render of this exact
// fixture (`docs/PROGRESS.md` has the full pixel-measurement account):
// the three composite bands' boundaries matched the authored fractions
// (0.30 / 0.93) to within 1-2px of a 2880px-wide export, and the two-
// pillar 50/50 split (this fixture's own data has exactly two second-
// level children) landed dead-center, with the thin white seams between
// adjacent boxes turning out to be each box's own line stroke (`lnRef`
// idx 2, color `lt1`), not a background gap -- confirming boxes tile
// edge-to-edge with zero gap, exactly what equal division over the full
// row width predicts.
//
// **What this fallback does NOT attempt**: any `hList3`-authored
// deviation from the "every pillar child asks for 100%" precondition
// (impossible for this fixed built-in layout, but checked anyway, see
// [`hlist3_fallback_shapes`]'s own early-return); any other SmartArt
// layout category (cycle/hierarchy/pyramid/matrix/snake/... -- each is
// still its own real algorithm, not attempted here); `dgm:rule`-driven
// autofit font sizing (`primFontSz`/`fontScale` -- text still renders,
// just without PowerPoint's own shrink-to-fit sizing). These are
// disclosed narrowings, not silent gaps.
//
// Every color is resolved through the *same* `crate::theme` resolvers
// [`resolve_dsp_shape`] already uses for the dsp path above -- this
// fallback builds a synthetic `UnknownBag` per shape from `colors1.xml`'s
// own `dgm:colorsDef/dgm:styleLbl` color lists (raw XML bytes, verbatim,
// so any `a:shade`/`a:tint`/`a:alpha` child rides along unread by this
// module) and hands it to [`resolve_shape_fill`]/
// [`resolve_shape_line_color_full`] exactly as if it were a shape's own
// direct `a:solidFill` -- the shade/tint math itself is never
// re-implemented here, only reused.

/// PowerPoint's fixed `dgm:layoutDef@uniqueId` for the built-in
/// "Table List" SmartArt gallery item (App/gallery-assigned, never
/// user-edited -- see this section's own top doc comment).
const HLIST3_LAYOUT_URI: &str = "urn:microsoft.com/office/officeart/2005/8/layout/hList3";

/// One diagram-classified `p:graphicFrame`: all four `dgm:relIds` rel-ids
/// (the dsp path above only ever needed `r:dm`) plus the frame's own
/// authored `a:xfrm/a:ext` -- the hList3 fallback's composite geometry
/// "100%" reference size, read here from the model tree (not the
/// resolved scene) so this module stays independent of `crate::render`'s
/// own resolution order, matching [`ResolvedDiagramShape`]'s own "authored
/// EMU, frame-relative, never rescaled" posture.
struct DiagramFrameRef {
    frame_id: ObjectId,
    dm_rid: String,
    lo_rid: Option<String>,
    qs_rid: Option<String>,
    cs_rid: Option<String>,
    frame_ext_emu: Option<(i64, i64)>,
}

/// [`crate::shape_kind::slide_diagram_frames`]'s own tree walk, extended
/// to capture `r:lo`/`r:qs`/`r:cs` and the frame's own `a:xfrm/a:ext`
/// alongside `r:dm` -- duplicated locally (rather than widening that
/// function's own return type, which several other call sites depend on
/// staying `(ObjectId, String)`) for the same "narrow, local extension"
/// reason [`crate::table`]'s own precedent already established elsewhere
/// in this crate.
fn diagram_frames_with_rel_ids(tree: &ShapeTree) -> Vec<DiagramFrameRef> {
    let mut out = Vec::new();
    collect_diagram_frame_refs(&tree.shapes, &mut out);
    out
}

fn collect_diagram_frame_refs(nodes: &[ShapeNode], out: &mut Vec<DiagramFrameRef>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                let is_diagram = gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == DIAGRAM_GRAPHIC_DATA_URI);
                if is_diagram {
                    if let Some(dm_rid) = diagram_data_rel_id_in_graphic_frame_bag(&gf.unknown) {
                        let (lo_rid, qs_rid, cs_rid) =
                            diagram_lo_qs_cs_rel_ids_in_graphic_frame_bag(&gf.unknown);
                        out.push(DiagramFrameRef {
                            frame_id: gf.id,
                            dm_rid,
                            lo_rid,
                            qs_rid,
                            cs_rid,
                            frame_ext_emu: gf
                                .xfrm
                                .as_ref()
                                .and_then(|x| x.ext.as_ref())
                                .map(|e| (e.cx, e.cy)),
                        });
                    }
                }
            }
            ShapeNode::Group(g) => collect_diagram_frame_refs(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// [`diagram_data_rel_id_in_graphic_frame_bag`]'s sibling: `r:lo`/`r:qs`/
/// `r:cs` out of the same `dgm:relIds` tag span, same raw-span scan idiom
/// (each `None` independently when that attribute is absent).
fn diagram_lo_qs_cs_rel_ids_in_graphic_frame_bag(
    bag: &UnknownBag,
) -> (Option<String>, Option<String>, Option<String>) {
    let none3 = (None, None, None);
    let Some(graphic_bytes) = bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"graphic".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return none3;
    };
    let Ok(text) = std::str::from_utf8(graphic_bytes) else {
        return none3;
    };
    let Some(rel_ids_start) = find_tag_start(text, "relIds") else {
        return none3;
    };
    let Some(tag_end) = text[rel_ids_start..].find('>').map(|i| i + rel_ids_start) else {
        return none3;
    };
    let tag_text = &text[rel_ids_start..tag_end];
    (
        extract_attr_value(tag_text, "r:lo=\""),
        extract_attr_value(tag_text, "r:qs=\""),
        extract_attr_value(tag_text, "r:cs=\""),
    )
}

fn extract_attr_value(tag_text: &str, needle: &str) -> Option<String> {
    let attr_start = tag_text.find(needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// The whole hList3 fallback: `None` for any frame this fallback doesn't
/// (or can't honestly) handle -- absent `r:lo`, absent frame extent, a
/// layout part whose root isn't `hList3`, a pres tree that doesn't match
/// this layout's known composite/roof/pillars/base shape, or pillar
/// children that don't each request the full 100% share this fallback's
/// equal-division math was verified against. Every such `None` leaves the
/// frame exactly as unpainted as before this fallback existed -- never a
/// half-guessed geometry.
fn hlist3_fallback_shapes(
    package: &Package,
    slide_part_name: &str,
    frame_ref: &DiagramFrameRef,
    xml_limits: &XmlLimits,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Vec<ResolvedDiagramShape>> {
    let lo_rid = frame_ref.lo_rid.as_ref()?;
    let frame_ext = frame_ref.frame_ext_emu?;

    let data_part_name = package
        .rel_graph()
        .edge(slide_part_name, &frame_ref.dm_rid)?
        .navigable_target()?;
    let data_tree = package.part(data_part_name)?.xml(xml_limits).ok()?;

    let layout_part_name = package
        .rel_graph()
        .edge(slide_part_name, lo_rid)?
        .navigable_target()?;
    let layout_tree = package.part(layout_part_name)?.xml(xml_limits).ok()?;
    let layout_def = find_first_by_local_name(layout_tree, layout_tree.root_index(), b"layoutDef")?;
    if element_attr_utf8(layout_tree, layout_def, b"uniqueId").as_deref() != Some(HLIST3_LAYOUT_URI)
    {
        return None;
    }
    let composite = direct_child_by_local(layout_tree, layout_def, b"layoutNode")?;

    let roof_geom = layout_node_child_geometry(layout_tree, composite, "roof")?;
    let base_geom = layout_node_child_geometry(layout_tree, composite, "base")?;
    let pillars_geom = layout_node_child_geometry(layout_tree, composite, "pillars")?;
    let pillars_node = find_layout_node_by_name(layout_tree, composite, "pillars")?;

    // Precondition this fallback's equal-division math was actually
    // verified against (see this section's own top doc comment): every
    // pillar child's own ask is *exactly* 100% of the pillars row's w/h
    // (an exact rational check, `num == den` -- see [`Frac::is_one`] --
    // never a float tolerance).
    let pillar1_geom = layout_node_child_geometry(layout_tree, pillars_node, "pillar1")?;
    let pillar_x_geom = layout_node_child_geometry(layout_tree, pillars_node, "pillarX")?;
    let asks_full_share = |g: &ChildGeom| g.w.is_one() && g.h.is_one();
    if !asks_full_share(&pillar1_geom) || !asks_full_share(&pillar_x_geom) {
        return None;
    }

    let pres = parse_pres_index(data_tree);
    let composite_pres = pres_id_by_name(&pres, "composite")?;
    let roof_pres = pres_id_by_name(&pres, "roof")?;
    let pillars_pres = pres_id_by_name(&pres, "pillars")?;
    let base_pres = pres_id_by_name(&pres, "base")?;
    let composite_children = sorted_children(&pres, &composite_pres);
    if !composite_children.contains(&roof_pres)
        || !composite_children.contains(&pillars_pres)
        || !composite_children.contains(&base_pres)
    {
        return None;
    }
    let pillar_ids = sorted_children(&pres, &pillars_pres);
    if pillar_ids.is_empty() {
        return None;
    }
    let n = i64::try_from(pillar_ids.len()).ok()?;

    let colors_tree = frame_ref.cs_rid.as_deref().and_then(|rid| {
        let name = package
            .rel_graph()
            .edge(slide_part_name, rid)?
            .navigable_target()?;
        package.part(name)?.xml(xml_limits).ok()
    });
    let quick_style_tree = frame_ref.qs_rid.as_deref().and_then(|rid| {
        let name = package
            .rel_graph()
            .edge(slide_part_name, rid)?
            .navigable_target()?;
        package.part(name)?.xml(xml_limits).ok()
    });

    // Every EMU value below is produced by `ChildGeom::rect`/one
    // `round_emu` call per boundary -- no `f32`/`f64` anywhere on this
    // geometry path (this engine's own iron rule, `CLAUDE.md`: "Integer
    // EMU everywhere; ONE rounding site: round_emu").
    let roof_rect = roof_geom.rect(frame_ext);
    let base_rect = base_geom.rect(frame_ext);
    let pillars_rect = pillars_geom.rect(frame_ext);

    // "lin" direction: this layout's own `layout1.xml` authors exactly
    // two branches (`dir == "norm"` -> `fromL`, else -> `fromR`) -- the
    // `dir` variable itself is read here, from this file's own
    // `data1.xml` (the composite pres node's own resolved
    // `presLayoutVars/dgm:dir`), not assumed.
    let rtl = composite_pres_dir_is_rtl(data_tree, &composite_pres);

    // Equal division via cumulative `round_emu` boundaries (not a plain
    // `/n` truncation): `boundary(k) = round_emu(pillars_w * k, n)` is a
    // pure function of `k`, so consecutive pillars' `right`/`left` are
    // always byte-identical (no gap, no overlap) regardless of which
    // deterministic rounding rule is used -- this keeps every rounding
    // decision routed through the one sanctioned site.
    let mut pillar_rects = vec![(0i64, 0i64, 0i64, 0i64); pillar_ids.len()];
    for (k, slot) in pillar_rects.iter_mut().enumerate() {
        let k = k as i64;
        let visual_k = if rtl { n - 1 - k } else { k };
        let left = pillars_rect.0
            + round_emu(
                i128::from(pillars_rect.2) * i128::from(visual_k),
                i128::from(n),
            );
        let right = pillars_rect.0
            + round_emu(
                i128::from(pillars_rect.2) * i128::from(visual_k + 1),
                i128::from(n),
            );
        *slot = (left, pillars_rect.1, right - left, pillars_rect.3);
    }

    let mut shapes = Vec::with_capacity(2 + pillar_ids.len());
    shapes.push(build_leaf_shape(
        roof_rect,
        pres.style_lbl_of.get(&roof_pres).map(String::as_str),
        pres_node_paragraphs(data_tree, &pres, &roof_pres),
        colors_tree,
        quick_style_tree,
        theme_tree,
        clr_map,
        scheme,
    ));
    for (k, pillar_pres_id) in pillar_ids.iter().enumerate() {
        shapes.push(build_leaf_shape(
            pillar_rects[k],
            pres.style_lbl_of.get(pillar_pres_id).map(String::as_str),
            pres_node_paragraphs(data_tree, &pres, pillar_pres_id),
            colors_tree,
            quick_style_tree,
            theme_tree,
            clr_map,
            scheme,
        ));
    }
    shapes.push(build_leaf_shape(
        base_rect,
        pres.style_lbl_of.get(&base_pres).map(String::as_str),
        pres_node_paragraphs(data_tree, &pres, &base_pres),
        colors_tree,
        quick_style_tree,
        theme_tree,
        clr_map,
        scheme,
    ));
    Some(shapes)
}

/// One leaf's fully resolved shape: fill/line/text-color all resolved
/// through the exact [`crate::theme`] resolvers [`resolve_dsp_shape`]
/// uses, fed synthetic `UnknownBag`s built from `colors1.xml`/
/// `quickStyle1.xml`'s own raw color bytes (see this section's own top
/// doc comment).
#[allow(clippy::too_many_arguments)]
fn build_leaf_shape(
    rect_emu: (i64, i64, i64, i64),
    style_lbl: Option<&str>,
    paragraphs_text: Vec<Vec<String>>,
    colors_tree: Option<&RawTree>,
    quick_style_tree: Option<&RawTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> ResolvedDiagramShape {
    let (l, t, w, h) = rect_emu;
    let style_colors = style_lbl
        .zip(colors_tree)
        .and_then(|(lbl, ct)| style_lbl_colors(ct, lbl));
    let style_refs = style_lbl
        .zip(quick_style_tree)
        .and_then(|(lbl, qt)| style_lbl_refs(qt, lbl));

    let fill = style_colors
        .as_ref()
        .and_then(|c| c.fill.as_ref())
        .and_then(|bytes| resolve_shape_fill(&solid_fill_bag(bytes), clr_map, scheme));

    // `a:lnRef idx="0"` is the style-matrix convention for "no line" --
    // confirmed against this fixture's own `quickStyle1.xml`, where the
    // roof/base `dkBgShp` label authors idx 0 and the pillar `node1`
    // label authors idx 2.
    let has_line = style_refs.as_ref().is_some_and(|r| r.ln_idx != Some(0));
    let line = if has_line {
        style_colors
            .as_ref()
            .and_then(|c| c.line.as_ref())
            .and_then(|bytes| {
                resolve_shape_line_color_full(
                    &UnknownBag::new(),
                    &line_solid_fill_bag(bytes),
                    theme_tree,
                    clr_map,
                    scheme,
                )
            })
    } else {
        None
    };

    // `colors1.xml`'s own `txFillClrLst` wins when present (the
    // `dkBgShp` roof/base label's own case); an empty one (`node1`'s
    // case) falls to `quickStyle1.xml`'s `a:fontRef` scheme color --
    // the identical two-tier precedence [`resolve_dsp_shape`] itself
    // applies to a real `dsp:sp`'s run-color-vs-`dsp:style/a:fontRef`.
    let text_color_bytes = style_colors
        .as_ref()
        .and_then(|c| c.text_fill.clone())
        .or_else(|| {
            style_refs
                .as_ref()
                .and_then(|r| r.font_scheme_clr_bytes.clone())
        });
    let text_color = text_color_bytes
        .as_ref()
        .and_then(|bytes| resolve_shape_fill(&solid_fill_bag(bytes), clr_map, scheme));

    let paragraphs = paragraphs_text
        .into_iter()
        .map(|runs| {
            runs.into_iter()
                .map(|text| DiagramRun {
                    text,
                    sz_centipt: None,
                    color: None,
                })
                .collect()
        })
        .collect();

    ResolvedDiagramShape {
        off_emu: (l, t),
        ext_emu: (w, h),
        rot_60kdeg: 0,
        kind: PathKind::Rect,
        fill,
        gradient: None,
        line,
        shadow: None,
        text_color,
        tx_off_emu: None,
        paragraphs,
        // PowerPoint's own diagram-drawing fallback authors `anchor="ctr"`/
        // `algn="ctr"` on essentially every node shape (this module's own
        // top doc comment, "Text position"); `data1.xml`'s own pres-node
        // `dgm:t` bodies author neither (both empty `a:bodyPr`), so this
        // fallback applies the same centered default as that established
        // precedent rather than the bare top-left ECMA default.
        anchor: AnchorKind::Center,
        align: AlignKind::Center,
        insets: (
            DEFAULT_INS_LR_EMU,
            DEFAULT_INS_TB_EMU,
            DEFAULT_INS_LR_EMU,
            DEFAULT_INS_TB_EMU,
        ),
    }
}

fn solid_fill_bag(color_bytes: &[u8]) -> UnknownBag {
    let mut bag = UnknownBag::new();
    let mut xml = b"<a:solidFill>".to_vec();
    xml.extend_from_slice(color_bytes);
    xml.extend_from_slice(b"</a:solidFill>");
    bag.push(Anchor::AtEnd, xml);
    bag
}

fn line_solid_fill_bag(color_bytes: &[u8]) -> UnknownBag {
    let mut bag = UnknownBag::new();
    let mut xml = b"<a:ln><a:solidFill>".to_vec();
    xml.extend_from_slice(color_bytes);
    xml.extend_from_slice(b"</a:solidFill></a:ln>");
    bag.push(Anchor::AtEnd, xml);
    bag
}

/// An exact rational (`num / den`, `den > 0`) -- this fallback's own
/// stand-in for `dgm:constr@fact`, which `layout1.xml` authors as a plain
/// decimal string (`"0.3"`, `"0.07"`, ...), never as an ECMA per-mille
/// integer. Parsed once by [`parse_decimal_fraction`] and carried as an
/// exact ratio the whole way to [`round_emu`] -- this engine's own iron
/// rule (`CLAUDE.md`: "Integer EMU everywhere... No f32/f64 on any
/// geometry-, layout-, or output-affecting path... ONE rounding site:
/// round_emu") forbids resolving it through `f64` at any point on this
/// path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frac {
    num: i64,
    den: i64,
}

impl Frac {
    const ZERO: Frac = Frac { num: 0, den: 1 };

    /// `true` for exactly `1` (any `den`, e.g. `3/3`) -- the "asks for
    /// 100% of the parent" precondition [`hlist3_fallback_shapes`] checks
    /// for `pillars`' own children. An *exact* rational check, never a
    /// float tolerance.
    fn is_one(self) -> bool {
        self.den != 0 && self.num == self.den
    }

    /// `round_emu(extent_emu * num, den)` -- the one place this fraction
    /// ever becomes an EMU integer.
    fn apply(self, extent_emu: i64) -> i64 {
        round_emu(
            i128::from(extent_emu) * i128::from(self.num),
            i128::from(self.den),
        )
    }
}

/// One named child's full box, still as exact fractions of its parent's
/// own w/h (not yet resolved against a concrete extent -- see
/// [`Self::rect`]).
#[derive(Debug, Clone, Copy)]
struct ChildGeom {
    l: Frac,
    t: Frac,
    w: Frac,
    h: Frac,
}

impl ChildGeom {
    /// Resolve against `parent_ext_emu` (`(w, h)`), each axis through its
    /// own [`Frac::apply`]/[`round_emu`] call -- frame-relative EMU,
    /// exactly [`ResolvedDiagramShape::off_emu`]/`ext_emu`'s own
    /// convention.
    fn rect(self, parent_ext_emu: (i64, i64)) -> (i64, i64, i64, i64) {
        (
            self.l.apply(parent_ext_emu.0),
            self.t.apply(parent_ext_emu.1),
            self.w.apply(parent_ext_emu.0),
            self.h.apply(parent_ext_emu.1),
        )
    }
}

/// Parse a `dgm:constr@fact`-shaped plain decimal string (`"0.3"`, `"1"`,
/// `"0.07"`, an optional leading `-`) into an exact [`Frac`] -- never
/// `f64` (see [`Frac`]'s own doc comment). `None` for anything that isn't
/// a plain decimal (exponents, whitespace inside the digits, ...) -- this
/// fallback only needs to parse what `layout1.xml` itself actually
/// authors, never a permissive general-purpose numeric grammar.
fn parse_decimal_fraction(s: &str) -> Option<Frac> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let (int_part, den, frac_digits) = match s.split_once('.') {
        None => {
            if s.is_empty() {
                // No dot and nothing else -- not "empty int part defaults
                // to 0" (that leniency is only for a leading-dot form like
                // ".5"), just not a number at all.
                return None;
            }
            (s, 1i64, "")
        }
        Some((int_part, frac_part)) => {
            if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let den = 10i64.checked_pow(u32::try_from(frac_part.len()).ok()?)?;
            (int_part, den, frac_part)
        }
    };
    let int_part = if int_part.is_empty() { "0" } else { int_part };
    if !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = int_part.parse().ok()?;
    let frac: i64 = if frac_digits.is_empty() {
        0
    } else {
        frac_digits.parse().ok()?
    };
    let num = whole.checked_mul(den)?.checked_add(frac)?;
    Some(Frac {
        num: if neg { -num } else { num },
        den,
    })
}

/// A `dgm:layoutNode`'s own direct `dgm:constrLst`, scanned for every
/// `for="ch" forName="{child_name}"` entry, returning that child's
/// `l`/`t`/`w`/`h` as exact [`Frac`]tions of `parent`'s own resolved w/h
/// (`fact`, default exactly `1` when absent -- ECMA's own default; `t`/
/// `l` default exactly `0` when no such constraint is authored at all,
/// correct here because every named child this fallback reads is a
/// full-width band with no independent left offset of its own --
/// confirmed, not assumed, by this exact fixture's own real-PowerPoint
/// pixel measurement, see this section's top doc comment). `None` when
/// the child has no `w`/`h` ask at all (nothing to size it with) or an
/// unparseable `fact`.
fn layout_node_child_geometry(
    layout_tree: &RawTree,
    parent: usize,
    child_name: &str,
) -> Option<ChildGeom> {
    let constr_lst = direct_child_by_local(layout_tree, parent, b"constrLst")?;
    let RawKind::Element { children, .. } = &layout_tree.node(constr_lst).kind else {
        return None;
    };
    let mut w = None;
    let mut h = None;
    let mut t = Frac::ZERO;
    let mut l = Frac::ZERO;
    for &c in children {
        let RawKind::Element { name, .. } = &layout_tree.node(c).kind else {
            continue;
        };
        if local_tag(name) != b"constr" {
            continue;
        }
        if element_attr_utf8(layout_tree, c, b"for").as_deref() != Some("ch") {
            continue;
        }
        if element_attr_utf8(layout_tree, c, b"forName").as_deref() != Some(child_name) {
            continue;
        }
        let Some(ty) = element_attr_utf8(layout_tree, c, b"type") else {
            continue;
        };
        let fact = match element_attr_utf8(layout_tree, c, b"fact") {
            Some(s) => parse_decimal_fraction(&s)?,
            None => Frac { num: 1, den: 1 },
        };
        match ty.as_str() {
            "w" => w = Some(fact),
            "h" => h = Some(fact),
            "t" => t = fact,
            "l" => l = fact,
            _ => {}
        }
    }
    Some(ChildGeom { l, t, w: w?, h: h? })
}

/// The first `dgm:layoutNode@name="{name}"` found anywhere under `node`
/// (depth-first) -- `pillars` sits one level inside `composite`'s own
/// `dgm:forEach`, not as `composite`'s own direct child, so this search
/// must recurse (unlike [`layout_node_child_geometry`]'s own direct-
/// children-only `constrLst` scan).
fn find_layout_node_by_name(layout_tree: &RawTree, node: usize, name: &str) -> Option<usize> {
    let RawKind::Element {
        children,
        name: tag,
        ..
    } = &layout_tree.node(node).kind
    else {
        return None;
    };
    if local_tag(tag) == b"layoutNode"
        && element_attr_utf8(layout_tree, node, b"name").as_deref() == Some(name)
    {
        return Some(node);
    }
    for &c in children {
        if let Some(found) = find_layout_node_by_name(layout_tree, c, name) {
            return Some(found);
        }
    }
    None
}

/// `data1.xml`'s own resolved presentation tree: `dgm:pt[@type="pres"]`'s
/// `presName`/`presStyleLbl`, `dgm:cxn[@type="presParOf"]`'s parent/child
/// edges (ordered by `srcOrd`), and `dgm:cxn[@type="presOf"]`'s
/// pres-node -> source-data-node text mapping. PowerPoint (or, for this
/// fixture, LibreOffice) always writes this tree fully expanded for
/// whatever data is actually present -- reading it needs no
/// `dgm:forEach`/`dgm:choose` evaluation of this fallback's own, unlike
/// `layout1.xml`'s own authored (unexpanded) template.
#[derive(Default)]
struct PresIndex {
    style_lbl_of: HashMap<String, String>,
    name_of: HashMap<String, String>,
    children_of: HashMap<String, Vec<(i64, String)>>,
    text_source_of: HashMap<String, String>,
}

fn parse_pres_index(data_tree: &RawTree) -> PresIndex {
    let mut idx = PresIndex::default();
    let root = data_tree.root_index();
    collect_pres_pts(data_tree, root, &mut idx);
    collect_pres_cxns(data_tree, root, &mut idx);
    idx
}

fn collect_pres_pts(tree: &RawTree, node: usize, idx: &mut PresIndex) {
    let RawKind::Element { children, name, .. } = &tree.node(node).kind else {
        return;
    };
    if local_tag(name) == b"pt" && element_attr_utf8(tree, node, b"type").as_deref() == Some("pres")
    {
        if let Some(id) = element_attr_utf8(tree, node, b"modelId") {
            if let Some(pr_set) = direct_child_by_local(tree, node, b"prSet") {
                if let Some(pres_name) = element_attr_utf8(tree, pr_set, b"presName") {
                    idx.name_of.insert(id.clone(), pres_name);
                }
                if let Some(style_lbl) = element_attr_utf8(tree, pr_set, b"presStyleLbl") {
                    idx.style_lbl_of.insert(id.clone(), style_lbl);
                }
            }
        }
    }
    for &c in children {
        collect_pres_pts(tree, c, idx);
    }
}

fn collect_pres_cxns(tree: &RawTree, node: usize, idx: &mut PresIndex) {
    let RawKind::Element { children, name, .. } = &tree.node(node).kind else {
        return;
    };
    if local_tag(name) == b"cxn" {
        match element_attr_utf8(tree, node, b"type").as_deref() {
            Some("presParOf") => {
                if let (Some(src), Some(dest)) = (
                    element_attr_utf8(tree, node, b"srcId"),
                    element_attr_utf8(tree, node, b"destId"),
                ) {
                    let ord = element_attr_i64(tree, node, b"srcOrd").unwrap_or(0);
                    idx.children_of.entry(src).or_default().push((ord, dest));
                }
            }
            Some("presOf") => {
                if let (Some(src), Some(dest)) = (
                    element_attr_utf8(tree, node, b"srcId"),
                    element_attr_utf8(tree, node, b"destId"),
                ) {
                    idx.text_source_of.insert(dest, src);
                }
            }
            _ => {}
        }
    }
    for &c in children {
        collect_pres_cxns(tree, c, idx);
    }
}

fn pres_id_by_name(idx: &PresIndex, name: &str) -> Option<String> {
    idx.name_of
        .iter()
        .find(|(_, n)| n.as_str() == name)
        .map(|(id, _)| id.clone())
}

fn sorted_children(idx: &PresIndex, parent_id: &str) -> Vec<String> {
    let mut v = idx.children_of.get(parent_id).cloned().unwrap_or_default();
    v.sort_by_key(|(ord, _)| *ord);
    v.into_iter().map(|(_, id)| id).collect()
}

fn composite_pres_dir_is_rtl(data_tree: &RawTree, composite_pres_id: &str) -> bool {
    (|| {
        let pt = find_pt_by_model_id(data_tree, data_tree.root_index(), composite_pres_id)?;
        let pr_set = direct_child_by_local(data_tree, pt, b"prSet")?;
        let vars = direct_child_by_local(data_tree, pr_set, b"presLayoutVars")?;
        let dir = direct_child_by_local(data_tree, vars, b"dir")?;
        element_attr_utf8(data_tree, dir, b"val")
    })()
    .as_deref()
        == Some("rtl")
}

fn find_pt_by_model_id(tree: &RawTree, node: usize, id: &str) -> Option<usize> {
    let RawKind::Element { children, name, .. } = &tree.node(node).kind else {
        return None;
    };
    if local_tag(name) == b"pt" && element_attr_utf8(tree, node, b"modelId").as_deref() == Some(id)
    {
        return Some(node);
    }
    for &c in children {
        if let Some(found) = find_pt_by_model_id(tree, c, id) {
            return Some(found);
        }
    }
    None
}

/// A pres node's own source data node's `dgm:t` text, paragraph-by-
/// paragraph, run-by-run -- plain strings only (this fallback's shapes
/// never need a run's own direct color; `data1.xml`'s own `dgm:t` runs
/// author no `a:rPr/a:solidFill` anywhere in this fixture, and every
/// drawn node in this layout gets its text color from the shape-level
/// style, matched by [`build_leaf_shape`]).
fn pres_node_paragraphs(data_tree: &RawTree, idx: &PresIndex, pres_id: &str) -> Vec<Vec<String>> {
    let Some(data_id) = idx.text_source_of.get(pres_id) else {
        return Vec::new();
    };
    let Some(data_node) = find_pt_by_model_id(data_tree, data_tree.root_index(), data_id) else {
        return Vec::new();
    };
    let Some(t) = direct_child_by_local(data_tree, data_node, b"t") else {
        return Vec::new();
    };
    let RawKind::Element { children, .. } = &data_tree.node(t).kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &p in children {
        let RawKind::Element {
            name,
            children: p_children,
            ..
        } = &data_tree.node(p).kind
        else {
            continue;
        };
        if local_tag(name) != b"p" {
            continue;
        }
        let mut runs = Vec::new();
        for &r in p_children {
            let RawKind::Element { name, .. } = &data_tree.node(r).kind else {
                continue;
            };
            if local_tag(name) != b"r" {
                continue;
            }
            if let Some(t_node) = direct_child_by_local(data_tree, r, b"t") {
                if let Ok(text) = xenon_xml::text::element_text(data_tree, t_node) {
                    runs.push(text);
                }
            }
        }
        if !runs.is_empty() {
            out.push(runs);
        }
    }
    out
}

/// One `dgm:colorsDef/dgm:styleLbl[@name={style_lbl}]`'s three color
/// lists' *first* color child (`fillClrLst`/`linClrLst`/`txFillClrLst`),
/// each captured as its own raw `<a:schemeClr>...</a:schemeClr>` (or
/// `<a:srgbClr>...`) byte span, verbatim -- exactly what
/// [`solid_fill_bag`]/[`line_solid_fill_bag`] wrap, so any `a:shade`/
/// `a:tint`/`a:alpha` child on it is resolved later by the same
/// `crate::theme` machinery every other color in this engine uses, never
/// re-implemented here. This fallback's `meth="repeat"` color lists in
/// this fixture only ever carry one color each -- a real cycling
/// multi-color list (`meth="cycle"`, more than one child) would need
/// `presStyleIdx`/`presStyleCnt`-based selection this function doesn't
/// attempt; the *first* child is still the correct color for a
/// single-entry list, the only case this fallback's own precondition
/// checks allow through.
struct StyleLblColors {
    fill: Option<Vec<u8>>,
    line: Option<Vec<u8>>,
    text_fill: Option<Vec<u8>>,
}

fn style_lbl_colors(colors_tree: &RawTree, style_lbl: &str) -> Option<StyleLblColors> {
    let lbl_node = find_style_lbl(colors_tree, colors_tree.root_index(), style_lbl)?;
    let fill = direct_child_by_local(colors_tree, lbl_node, b"fillClrLst")
        .and_then(|n| first_color_child_bytes(colors_tree, n));
    let line = direct_child_by_local(colors_tree, lbl_node, b"linClrLst")
        .and_then(|n| first_color_child_bytes(colors_tree, n));
    let text_fill = direct_child_by_local(colors_tree, lbl_node, b"txFillClrLst")
        .and_then(|n| first_color_child_bytes(colors_tree, n));
    Some(StyleLblColors {
        fill,
        line,
        text_fill,
    })
}

fn find_style_lbl(tree: &RawTree, node: usize, name: &str) -> Option<usize> {
    let RawKind::Element {
        children,
        name: tag,
        ..
    } = &tree.node(node).kind
    else {
        return None;
    };
    if local_tag(tag) == b"styleLbl"
        && element_attr_utf8(tree, node, b"name").as_deref() == Some(name)
    {
        return Some(node);
    }
    for &c in children {
        if let Some(found) = find_style_lbl(tree, c, name) {
            return Some(found);
        }
    }
    None
}

fn first_color_child_bytes(tree: &RawTree, node: usize) -> Option<Vec<u8>> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    for &c in children {
        if matches!(&tree.node(c).kind, RawKind::Element { .. }) {
            return Some(tree.bytes(tree.node(c).span).to_vec());
        }
    }
    None
}

/// `dgm:styleDef/dgm:styleLbl[@name={style_lbl}]/dgm:style`'s `a:lnRef@idx`
/// (`0` = the style-matrix "no line" convention) and `a:fontRef`'s own
/// first color child (the text-color final fallback tier when
/// `colors1.xml`'s own `txFillClrLst` is empty for this label).
struct StyleLblRefs {
    ln_idx: Option<u32>,
    font_scheme_clr_bytes: Option<Vec<u8>>,
}

fn style_lbl_refs(quick_style_tree: &RawTree, style_lbl: &str) -> Option<StyleLblRefs> {
    let lbl_node = find_style_lbl(quick_style_tree, quick_style_tree.root_index(), style_lbl)?;
    let style_node = direct_child_by_local(quick_style_tree, lbl_node, b"style")?;
    let ln_idx = direct_child_by_local(quick_style_tree, style_node, b"lnRef")
        .and_then(|n| element_attr_utf8(quick_style_tree, n, b"idx"))
        .and_then(|s| s.parse().ok());
    let font_scheme_clr_bytes = direct_child_by_local(quick_style_tree, style_node, b"fontRef")
        .and_then(|n| first_color_child_bytes(quick_style_tree, n));
    Some(StyleLblRefs {
        ln_idx,
        font_scheme_clr_bytes,
    })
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

    // ---- hList3 fallback: the small parsing/geometry building blocks. --

    /// A structural miniature of `layout1.xml`'s own `composite`
    /// `layoutNode` -- same element shapes (nested `dgm:forEach` around
    /// `roof`/`pillars`/`base`, `pillars` itself containing `pillar1`/
    /// `pillarX`), shortened `constrLst` fractions so a hand check is
    /// easy, still real enough to exercise both
    /// [`layout_node_child_geometry`]'s direct-children-only scan and
    /// [`find_layout_node_by_name`]'s recursive one.
    const MINI_COMPOSITE_XML: &[u8] = br#"<dgm:layoutNode xmlns:dgm="urn:dgm" name="composite"><dgm:constrLst><dgm:constr type="w" for="ch" forName="roof" refType="w"/><dgm:constr type="h" for="ch" forName="roof" refType="h" fact="0.25"/><dgm:constr type="w" for="ch" forName="pillars" refType="w"/><dgm:constr type="h" for="ch" forName="pillars" refType="h" fact="0.65"/><dgm:constr type="t" for="ch" forName="pillars" refType="h" fact="0.25"/><dgm:constr type="w" for="ch" forName="base" refType="w"/><dgm:constr type="h" for="ch" forName="base" refType="h" fact="0.1"/><dgm:constr type="t" for="ch" forName="base" refType="h" fact="0.9"/></dgm:constrLst><dgm:forEach><dgm:layoutNode name="roof"/><dgm:layoutNode name="pillars"><dgm:constrLst><dgm:constr type="w" for="ch" forName="pillar1" refType="w"/><dgm:constr type="h" for="ch" forName="pillar1" refType="h"/><dgm:constr type="w" for="ch" forName="pillarX" refType="w"/><dgm:constr type="h" for="ch" forName="pillarX" refType="h"/></dgm:constrLst></dgm:layoutNode><dgm:layoutNode name="base"/></dgm:forEach></dgm:layoutNode>"#;

    fn frac(num: i64, den: i64) -> Frac {
        Frac { num, den }
    }

    #[test]
    fn parse_decimal_fraction_reads_plain_decimals_exactly() {
        assert_eq!(parse_decimal_fraction("0.3"), Some(frac(3, 10)));
        assert_eq!(parse_decimal_fraction("0.07"), Some(frac(7, 100)));
        assert_eq!(parse_decimal_fraction("1"), Some(frac(1, 1)));
        assert_eq!(parse_decimal_fraction("1.0"), Some(frac(10, 10)));
        assert_eq!(parse_decimal_fraction("-0.5"), Some(frac(-5, 10)));
        assert_eq!(parse_decimal_fraction("abc"), None);
        assert_eq!(parse_decimal_fraction("1.2.3"), None);
        assert_eq!(parse_decimal_fraction(""), None);
    }

    #[test]
    fn frac_is_one_is_an_exact_rational_check_not_a_float_tolerance() {
        assert!(frac(1, 1).is_one());
        assert!(frac(3, 3).is_one(), "any den, exact num==den");
        assert!(!frac(999_999, 1_000_000).is_one(), "close to 1 is not 1");
    }

    #[test]
    fn layout_node_child_geometry_reads_authored_fractions_and_defaults_t_l_to_zero() {
        let tree = RawTree::parse(MINI_COMPOSITE_XML, &XmlLimits::default()).expect("parses");
        let composite = tree.root_index();
        let roof =
            layout_node_child_geometry(&tree, composite, "roof").expect("roof has a w/h ask");
        assert_eq!(
            (roof.l, roof.t, roof.w, roof.h),
            (frac(0, 1), frac(0, 1), frac(1, 1), frac(25, 100)),
            "no t/l authored -> both default exactly 0"
        );

        let pillars = layout_node_child_geometry(&tree, composite, "pillars").unwrap();
        assert_eq!(
            (pillars.l, pillars.t, pillars.w, pillars.h),
            (frac(0, 1), frac(25, 100), frac(1, 1), frac(65, 100))
        );

        let base = layout_node_child_geometry(&tree, composite, "base").unwrap();
        assert_eq!(
            (base.l, base.t, base.w, base.h),
            (frac(0, 1), frac(9, 10), frac(1, 1), frac(1, 10))
        );

        assert!(
            layout_node_child_geometry(&tree, composite, "nonexistent").is_none(),
            "no constrLst entry names this child at all"
        );

        // Cross-check the exact-rational geometry against real-world EMU
        // numbers: this fixture's own frame extent (6096000 x 4064000
        // EMU) with the *actual* `hList3` fractions (0.3/0.63/0.93/0.07,
        // not this test's own shortened miniature) reproduces the exact
        // band boundaries this fallback's e2e test pins.
        let real_roof = ChildGeom {
            l: frac(0, 1),
            t: frac(0, 1),
            w: frac(1, 1),
            h: frac(3, 10),
        };
        assert_eq!(
            real_roof.rect((6_096_000, 4_064_000)),
            (0, 0, 6_096_000, 1_219_200)
        );
    }

    #[test]
    fn find_layout_node_by_name_recurses_past_a_foreach_wrapper() {
        let tree = RawTree::parse(MINI_COMPOSITE_XML, &XmlLimits::default()).expect("parses");
        let composite = tree.root_index();
        // "pillars" sits one level inside composite's own `dgm:forEach`,
        // not as a direct child -- exactly why this search must recurse
        // (unlike `layout_node_child_geometry`'s own direct-children-only
        // `constrLst` scan).
        let pillars = find_layout_node_by_name(&tree, composite, "pillars")
            .expect("pillars found under the forEach");
        let pillar1 = layout_node_child_geometry(&tree, pillars, "pillar1").unwrap();
        assert!(
            pillar1.w.is_one() && pillar1.h.is_one(),
            "pillar1 asks for exactly 100% of the pillars row"
        );
        assert!(find_layout_node_by_name(&tree, composite, "no-such-node").is_none());
    }

    /// A structural miniature of `data1.xml`'s own resolved presentation
    /// tree for a *three*-pillar case (this fallback's own real driving
    /// fixture only ever has two -- this miniature's own point is proving
    /// the pres-tree reader generalizes past that one instance, ordering
    /// children by `srcOrd` regardless of document order and mapping
    /// `presOf` text sources correctly).
    const MINI_DATA_XML: &[u8] = br#"<dgm:dataModel xmlns:dgm="urn:dgm" xmlns:a="urn:a"><dgm:ptLst>
        <dgm:pt modelId="d-parent"><dgm:t><a:p><a:r><a:t>Parent</a:t></a:r></a:p></dgm:t></dgm:pt>
        <dgm:pt modelId="d-c1"><dgm:t><a:p><a:r><a:t>Child 1</a:t></a:r></a:p></dgm:t></dgm:pt>
        <dgm:pt modelId="d-c2"><dgm:t><a:p><a:r><a:t>Child 2</a:t></a:r></a:p></dgm:t></dgm:pt>
        <dgm:pt modelId="d-c3"><dgm:t><a:p><a:r><a:t>Child 3</a:t></a:r></a:p></dgm:t></dgm:pt>
        <dgm:pt modelId="p-composite" type="pres"><dgm:prSet presName="composite"/></dgm:pt>
        <dgm:pt modelId="p-roof" type="pres"><dgm:prSet presName="roof" presStyleLbl="dkBgShp"/></dgm:pt>
        <dgm:pt modelId="p-pillars" type="pres"><dgm:prSet presName="pillars"/></dgm:pt>
        <dgm:pt modelId="p-pillar1" type="pres"><dgm:prSet presName="pillar1" presStyleLbl="node1"/></dgm:pt>
        <dgm:pt modelId="p-pillarX-a" type="pres"><dgm:prSet presName="pillarX" presStyleLbl="node1"/></dgm:pt>
        <dgm:pt modelId="p-pillarX-b" type="pres"><dgm:prSet presName="pillarX" presStyleLbl="node1"/></dgm:pt>
        <dgm:pt modelId="p-base" type="pres"><dgm:prSet presName="base" presStyleLbl="dkBgShp"/></dgm:pt>
        </dgm:ptLst><dgm:cxnLst>
        <dgm:cxn type="presParOf" srcId="p-composite" destId="p-roof" srcOrd="0"/>
        <dgm:cxn type="presParOf" srcId="p-composite" destId="p-pillars" srcOrd="1"/>
        <dgm:cxn type="presParOf" srcId="p-composite" destId="p-base" srcOrd="2"/>
        <dgm:cxn type="presParOf" srcId="p-pillars" destId="p-pillarX-b" srcOrd="2"/>
        <dgm:cxn type="presParOf" srcId="p-pillars" destId="p-pillar1" srcOrd="0"/>
        <dgm:cxn type="presParOf" srcId="p-pillars" destId="p-pillarX-a" srcOrd="1"/>
        <dgm:cxn type="presOf" srcId="d-parent" destId="p-roof"/>
        <dgm:cxn type="presOf" srcId="d-c1" destId="p-pillar1"/>
        <dgm:cxn type="presOf" srcId="d-c2" destId="p-pillarX-a"/>
        <dgm:cxn type="presOf" srcId="d-c3" destId="p-pillarX-b"/>
        </dgm:cxnLst></dgm:dataModel>"#;

    #[test]
    fn parse_pres_index_orders_children_by_src_ord_not_document_order() {
        let tree = RawTree::parse(MINI_DATA_XML, &XmlLimits::default()).expect("parses");
        let idx = parse_pres_index(&tree);

        let composite = pres_id_by_name(&idx, "composite").expect("composite pres node");
        let composite_children = sorted_children(&idx, &composite);
        assert_eq!(
            composite_children,
            vec![
                "p-roof".to_string(),
                "p-pillars".to_string(),
                "p-base".to_string()
            ]
        );

        let pillars = pres_id_by_name(&idx, "pillars").expect("pillars pres node");
        // Authored out of srcOrd order in the XML above (pillarX-b at
        // srcOrd 2 comes first) -- the reader must still resolve reading
        // order, not document order.
        assert_eq!(
            sorted_children(&idx, &pillars),
            vec![
                "p-pillar1".to_string(),
                "p-pillarX-a".to_string(),
                "p-pillarX-b".to_string(),
            ],
            "children ordered by srcOrd, not by document order"
        );
    }

    #[test]
    fn pres_node_paragraphs_follows_presof_to_the_source_data_node_text() {
        let tree = RawTree::parse(MINI_DATA_XML, &XmlLimits::default()).expect("parses");
        let idx = parse_pres_index(&tree);
        let pillar1 = pres_id_by_name(&idx, "pillar1").expect("the pillar1-named pres node");
        let paragraphs = pres_node_paragraphs(&tree, &idx, &pillar1);
        assert_eq!(paragraphs, vec![vec!["Child 1".to_string()]]);

        let base = pres_id_by_name(&idx, "base").expect("base pres node");
        assert_eq!(
            pres_node_paragraphs(&tree, &idx, &base),
            Vec::<Vec<String>>::new(),
            "no presOf edge targets the base pres node in this miniature -- \
             matching the real fixture, where base carries no text"
        );
    }

    #[test]
    fn style_lbl_colors_and_refs_read_the_first_color_child_verbatim() {
        let colors_xml = br#"<dgm:colorsDef xmlns:dgm="urn:dgm" xmlns:a="urn:a"><dgm:styleLbl name="dkBgShp"><dgm:fillClrLst><a:schemeClr val="accent1"><a:shade val="80000"/></a:schemeClr></dgm:fillClrLst><dgm:linClrLst/><dgm:txFillClrLst><a:schemeClr val="lt1"/></dgm:txFillClrLst></dgm:styleLbl><dgm:styleLbl name="node1"><dgm:fillClrLst><a:schemeClr val="accent1"/></dgm:fillClrLst><dgm:linClrLst><a:schemeClr val="lt1"/></dgm:linClrLst><dgm:txFillClrLst/></dgm:styleLbl></dgm:colorsDef>"#;
        let colors_tree = RawTree::parse(colors_xml, &XmlLimits::default()).expect("parses");

        let dk = style_lbl_colors(&colors_tree, "dkBgShp").expect("dkBgShp found");
        assert_eq!(
            dk.fill.as_deref(),
            Some(br#"<a:schemeClr val="accent1"><a:shade val="80000"/></a:schemeClr>"#.as_slice())
        );
        assert_eq!(dk.line, None, "empty linClrLst -- no line child at all");
        assert_eq!(
            dk.text_fill.as_deref(),
            Some(br#"<a:schemeClr val="lt1"/>"#.as_slice())
        );

        let node1 = style_lbl_colors(&colors_tree, "node1").expect("node1 found");
        assert_eq!(
            node1.line.as_deref(),
            Some(br#"<a:schemeClr val="lt1"/>"#.as_slice())
        );
        assert_eq!(node1.text_fill, None, "empty txFillClrLst");

        assert!(style_lbl_colors(&colors_tree, "no-such-label").is_none());

        let quick_style_xml = br#"<dgm:styleDef xmlns:dgm="urn:dgm" xmlns:a="urn:a"><dgm:styleLbl name="dkBgShp"><dgm:style><a:lnRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef><a:fontRef idx="minor"/></dgm:style></dgm:styleLbl><dgm:styleLbl name="node1"><dgm:style><a:lnRef idx="2"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dgm:style></dgm:styleLbl></dgm:styleDef>"#;
        let quick_style_tree =
            RawTree::parse(quick_style_xml, &XmlLimits::default()).expect("parses");
        let dk_refs = style_lbl_refs(&quick_style_tree, "dkBgShp").expect("dkBgShp refs found");
        assert_eq!(
            dk_refs.ln_idx,
            Some(0),
            "idx 0 -- the style-matrix 'no line' convention"
        );
        let node1_refs = style_lbl_refs(&quick_style_tree, "node1").expect("node1 refs found");
        assert_eq!(node1_refs.ln_idx, Some(2));
        assert_eq!(
            node1_refs.font_scheme_clr_bytes.as_deref(),
            Some(br#"<a:schemeClr val="lt1"/>"#.as_slice())
        );
    }
}
