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
//! - **Fills/lines resolve exactly like every other fill in the engine**:
//!   the colour-bearing element's own source span goes through
//!   [`crate::theme::color_ref_in`] -> [`crate::theme::
//!   resolve_fill_color_ref`] -> [`xenon_layout::color::
//!   apply_color_transforms`], so `a:srgbClr` and `a:schemeClr` are both
//!   real colours and the child transform chain (`a:alpha`, `a:tint`,
//!   `a:shade`, `a:lumOff`, ...) is applied rather than discarded, and
//!   `a:gradFill` resolves through [`crate::theme::
//!   resolve_gradient_fill`] the same way an ordinary `p:sp`'s gradient
//!   already does.
//!
//!   This module originally read `a:schemeClr@val` alone. That is worth
//!   naming precisely, because it looked like a narrow-but-honest scope
//!   and was not: **a diagram's colour lives almost entirely in the
//!   parts that reader threw away.** `poi_smartart-simple`'s three
//!   circles are all `a:schemeClr val="accent4"` — pale yellow, mint
//!   green and a teal-to-purple gradient in PowerPoint — and what
//!   distinguishes them is `a:alpha val="50000"` on one, `a:hueOff
//!   val="6533927"` (a 108.9° hue rotation) on the next, and an
//!   `a:gradFill` on the third. `lo_sd_tdf125551`'s five list bars are
//!   `a:srgbClr val="DBF3F9"` with no `a:schemeClr` anywhere, so all
//!   five painted nothing at all.
//!
//!   Still narrow in one respect: `a:hueOff`/`a:satOff` are not among
//!   the eleven ops [`crate::theme`]'s transform parser recognises
//!   (that module's own doc comment lists the exclusions), so a stop
//!   whose only variation is a hue offset still resolves to its
//!   unrotated base colour.
//! - **`a:blipFill` picture fills** (confirmed against
//!   `Test_Examples/pptx/poi_smartart-simple.pptx` slide 1's own
//!   `ppt/diagrams/drawing1.xml`: one `dsp:sp` ellipse's direct `spPr`
//!   child is `a:blipFill/a:blip@r:embed="rId1"`, not `a:solidFill`):
//!   [`RawDspShape::fill_image_bytes`] is resolved eagerly, inside
//!   [`load_dsp_shapes`], the one place that already holds both the
//!   `Package` and the **drawing part's own name** in scope — the
//!   `r:embed` id resolves against `ppt/diagrams/_rels/drawing1.xml.rels`
//!   (that part's own rels file, confirmed to exist and carry exactly
//!   this `rId1 -> ../media/image1.jpeg` edge), never the slide's, the
//!   same "the part that authors the relationship owns the rels file
//!   that resolves it" posture [`crate::image::resolve_slide_background_
//!   image`] already established for `p:bgRef`. Reuses [`crate::image::
//!   resolve_embed_bytes`] verbatim (made `pub(crate)` for this one new
//!   caller) rather than a fourth copy of the same two-hop rel-graph
//!   chain. `a:blip/a:grayscl` is read too ([`RawDspShape::
//!   fill_image_grayscale`]), the same bit [`crate::theme::
//!   shape_blip_fill_grayscl`] reads for an ordinary shape's own blip.
//!   Still narrow: `a:blipFill`'s own `a:srcRect` crop / `a:stretch/
//!   a:fillRect` insets / `a:tile` are not read (`ImageCrop::NONE` at
//!   the paint-additions call site, [`crate::render::
//!   diagram_paint_additions`]'s own doc comment) — the identical scope
//!   limit [`crate::image::resolve_shape_blip_fill_bytes`]'s own doc
//!   comment already discloses for a plain `p:sp`'s direct `a:blipFill`,
//!   not a new gap this slice introduces.
//! - **Text**: per-run text, size, colour, bold and italic
//!   ([`DiagramRun`]), laid out in the shape's own `dsp:txXfrm` box
//!   ([`ResolvedDiagramShape::text_box_emu`]) with its `a:bodyPr` insets,
//!   `@anchor` and per-paragraph `a:pPr@algn` honoured, and broken at
//!   whitespace to that box's width.
//!
//!   Every one of those mattered on a real fixture, and the earlier
//!   "top-left inset, style colour only" slice was not a simplification
//!   of a diagram's text so much as a different picture of it: the run's
//!   own `a:rPr/a:solidFill` outranks `dsp:style/a:fontRef` (so five of
//!   `lo_sd_tdf125551`'s labels painted white-on-pale-blue and vanished);
//!   `dsp:txXfrm` is HALF the shape's width on `lo_sd_bnc862510_5`'s
//!   first box (so PowerPoint wraps where we ran on) and the top third of
//!   `poi_smartart-simple`'s circles (so `anchor="ctr"` centres somewhere
//!   quite different from the shape's own centre).
//!
//!   Disclosed narrowing: breaking is whitespace-only (no hyphenation, no
//!   CJK per-character breaking, and an over-wide single word overflows
//!   rather than being cut), `a:latin@typeface` is not consulted (every
//!   run shapes against the bundled Carlito weight matching its own
//!   bold/italic), and `algn="just"` and friends resolve to left — the
//!   same scope [`xenon_raster::backend::GlyphRunPaint::
//!   line_start_offset_emu`] already discloses for ordinary text.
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
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeTree;
use xenon_raster::scene::PathKind;
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::image::resolve_embed_bytes;
use crate::shape_kind::{preset_name_kind, slide_diagram_frames};
use crate::text::{
    DEFAULT_INSET_B_EMU, DEFAULT_INSET_L_EMU, DEFAULT_INSET_R_EMU, DEFAULT_INSET_T_EMU,
};
use crate::theme::{
    color_ref_in, parse_gs_lst_and_lin, resolve_fill_color_ref, resolve_gradient_fill,
    shadow_offset_emu, ClrMap, ColorScheme, FillRef, GradientFill, ResolvedGradient,
    ResolvedOuterShadow,
};
use xenon_layout::color::apply_color_transforms;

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
    /// `dsp:spPr/a:xfrm@rot` (1/60000 degree, clockwise), `0` when
    /// unauthored. A diagram lays a great many of its shapes out by
    /// rotating them: every one of `lo_sd_tdf125551`'s second drawing's
    /// six shapes authors `rot="5400000"` (90°), and dropping it left a
    /// 785633 x 3047875 EMU bar standing on end where PowerPoint lays it
    /// flat across the frame.
    pub rot_60kdeg: i32,
    /// `dsp:spPr/a:xfrm@flipH`, OOXML boolean lexical space (`1`/`true`).
    pub flip_h: bool,
    /// `dsp:spPr/a:xfrm@flipV`.
    pub flip_v: bool,
    /// `dsp:spPr/a:prstGeom@prst` mapped through the one shared preset
    /// table ([`crate::shape_kind::preset_name_kind`]), **including the
    /// element's `a:avLst` adjustment guides** — the whole `a:prstGeom`
    /// span is handed to that function, exactly as an ordinary `p:sp`'s
    /// own [`crate::shape_kind::prst_geom_kind`] hands it its captured
    /// bag entry. [`PathKind::Rect`] when the geometry is absent or
    /// unrecognized, the same honest default as everywhere else.
    pub kind: PathKind,
    /// `dsp:spPr/a:solidFill`'s own colour reference, fully resolved
    /// (base + transform chain — `a:srgbClr` as readily as
    /// `a:schemeClr`); `None` for an absent or unresolvable fill (paints
    /// nothing) **and** for a shape whose direct fill is
    /// [`Self::gradient`]/[`Self::fill_image_bytes`] instead (all three
    /// are mutually exclusive per ECMA's `EG_FillProperties` choice
    /// group — a real fixture `dsp:sp` authors at most one of `spPr`'s
    /// `a:solidFill`/`a:gradFill`/`a:blipFill`/... direct children).
    pub fill: Option<ResolvedColor>,
    /// `dsp:spPr/a:gradFill`, fully resolved — the `a:solidFill`/
    /// `a:blipFill` sibling in the same `EG_FillProperties` choice group,
    /// so at most one of [`Self::fill`]/[`Self::fill_image_bytes`]/this
    /// is ever `Some` on one shape. `None` for a shape with no direct
    /// `a:gradFill`, fewer than two parseable stops, an `a:path`
    /// (radial) axis instead of `a:lin`, or an unresolvable stop colour —
    /// the same scope [`crate::theme::shape_grad_fill`]'s own doc comment
    /// already discloses for an ordinary `p:sp`.
    ///
    /// Every gradient in the three driving SmartArt fixtures is `a:lin`
    /// (verified: `lo_sd_tdf125551`'s four drawings all author
    /// `<a:lin ang="16200000" scaled="0"/>`, `poi_smartart-simple`
    /// `ang="2700000" scaled="1"`, `lo_sd_bnc862510_5` `ang="16200000"`),
    /// so no radial path is needed to paint them.
    pub gradient: Option<ResolvedGradient>,
    /// `dsp:spPr/a:blipFill/a:blip@r:embed`, already resolved to the
    /// target media part's raw, still-encoded bytes (via [`crate::image::
    /// resolve_embed_bytes`], against the **drawing part's own** rels —
    /// see the module doc comment). `None` for a shape with no direct
    /// `a:blipFill`, an `r:link`-only blip, or a dangling/external/
    /// self-loop/missing-part rel — same "absent, never fabricated"
    /// posture as [`Self::fill`]. Takes priority over [`Self::fill`] at
    /// paint time exactly the way [`crate::image::resolve_slide_images`]'s
    /// own entries take priority over an ordinary shape's `fills` entry
    /// (`xenon_raster::render::paint_scene`'s own per-shape `images`
    /// lookup, unmodified by this addition).
    pub fill_image_bytes: Option<Vec<u8>>,
    /// `dsp:spPr/a:blipFill/a:blip/a:grayscl` presence, the same bit
    /// [`crate::theme::shape_blip_fill_grayscl`] reads for an ordinary
    /// shape's own blip — `false` (never applied) whenever
    /// [`Self::fill_image_bytes`] is `None`.
    pub fill_image_grayscale: bool,
    /// `dsp:spPr/a:ln/a:solidFill/a:schemeClr@val`, resolved; `None`
    /// paints no stroke (the raster default-hairline mechanism only
    /// engages for shapes with a stroke color entry).
    pub line: Option<ResolvedColor>,
    /// `dsp:spPr/a:effectLst/a:outerShdw`, fully resolved (colour +
    /// transform chain, `dist`/`dir` already decomposed into EMU
    /// `dx`/`dy` by [`crate::theme::shadow_offset_emu`]) -- the same
    /// [`ResolvedOuterShadow`] an ordinary `p:sp`'s own direct
    /// `p:spPr/a:effectLst` resolves to, so the paint side reaches it
    /// through the identical `shadows` table and needs no second
    /// mechanism.
    ///
    /// A diagram's drawing part authors this on nearly every shape, and
    /// it is not decoration: `lo_sd_bnc862510_5`'s panel is `lt1` at
    /// `a:alpha val="90000"`, so PowerPoint's 35%-black drop shadow
    /// shows *through* the panel's own 90%-opaque fill and reads 247 on
    /// white across its whole interior, not 255.
    ///
    /// **Direct tier only** -- `dsp:style/a:effectRef` through the
    /// theme's `a:effectStyleLst` (the tier
    /// [`crate::theme::resolve_shape_effect_shadow_full`] falls through
    /// to for a `p:sp`) is a disclosed scope gap here: a diagram's own
    /// drawing part spells every effect out directly, so no fixture in
    /// this corpus reaches the style-matrix tier.
    pub shadow: Option<ResolvedOuterShadow>,
    /// `dsp:style/a:fontRef/a:schemeClr@val`, resolved; `None` when the
    /// shape has no `dsp:style`, no `a:fontRef`, a non-scheme color, or
    /// an unresolvable scheme slot — the caller falls back to plain
    /// black in that case (an honest engine default, not a fabricated
    /// theme color), same posture as [`Self::fill`]/[`Self::line`].
    pub text_color: Option<ResolvedColor>,
    /// `dsp:txBody/a:bodyPr@lIns/@tIns/@rIns/@bIns` in EMU, each falling
    /// back to its own ECMA default ([`crate::text::DEFAULT_INSET_L_EMU`]
    /// and siblings) when unauthored.
    ///
    /// A diagram authors these far away from the defaults, because the
    /// text has to clear the decoration the layout drew around it:
    /// `lo_sd_tdf125551`'s first drawing authors `lIns="306879"`, 3.4x
    /// ECMA's 91440, to keep each label clear of the circle overlapping
    /// its bar. Ignoring it put every label 2.4mm too far left, on top of
    /// the circle.
    pub body_insets_emu: (i64, i64, i64, i64),
    /// `dsp:txXfrm`'s own `(off, ext)` **relative to this shape's own
    /// `a:off`**, in EMU — the box the text is laid out in, which on a
    /// diagram is routinely NOT the shape's own box. `None` when the
    /// shape authors no `dsp:txXfrm`, and the caller then uses the
    /// shape's own box.
    ///
    /// Two real cases, both from the driving fixtures, both invisible
    /// until you compare the two elements:
    /// - `poi_smartart-simple`'s circles are 488696 EMU square, but their
    ///   `dsp:txXfrm` is 375920 x 155067 offset 65786 EMU down — the top
    ///   third. PowerPoint puts "abc" there, well above the circle's own
    ///   centre, so centring in the shape box lands it ~14px too low.
    /// - `lo_sd_bnc862510_5`'s first box is 5407508 EMU wide and its
    ///   `dsp:txXfrm` is 2703754 — exactly HALF. That is why PowerPoint
    ///   wraps "Text was expanded" onto two lines there, and why its
    ///   text does not run into the shape beside it.
    pub text_box_emu: Option<((i64, i64), (i64, i64))>,
    /// `dsp:txBody/a:bodyPr@anchor` — ECMA's `t`/`ctr`/`b` vertical
    /// text anchoring, defaulting to [`DiagramAnchor::Top`] when
    /// unauthored (ECMA's own terminal default).
    ///
    /// SmartArt authors `anchor="ctr"` on nearly every labelled shape,
    /// because a diagram's text is meant to sit in the middle of the box
    /// its layout drew — `poi_smartart-simple`'s three circles and
    /// `lo_sd_bnc862510_5`'s two boxes all do.
    pub anchor: DiagramAnchor,
    /// `dsp:txBody/a:p*`, each paragraph its own `a:r*` runs plus that
    /// paragraph's own `a:pPr@algn`, document order — same shape as
    /// [`crate::table::RawTableCell::paragraphs`] with the alignment
    /// added.
    pub paragraphs: Vec<DiagramParagraph>,
}

/// One `a:r` of a `dsp:txBody` paragraph: its text plus the character
/// properties its own `a:rPr` authors directly, with the colour already
/// resolved (same "resolve early, paint late" split as
/// [`ResolvedDiagramShape`]'s own colours).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramRun {
    /// `a:t`'s decoded text content.
    pub text: String,
    /// `a:rPr@sz` (hundredths of a point) when authored, else `None`
    /// (the caller falls back to [`crate::text::DEFAULT_SZ_CENTIPT`]).
    pub sz_centipt: Option<i32>,
    /// `a:rPr/a:solidFill`, fully resolved. **Takes precedence over the
    /// shape's [`ResolvedDiagramShape::text_color`]**: that is the
    /// `dsp:style/a:fontRef` style-matrix reference, and ECMA's rule is
    /// that direct run properties override a style reference, not the
    /// other way round.
    ///
    /// The order matters on real files rather than in principle. Every
    /// run of `lo_sd_tdf125551`'s first drawing authors `a:solidFill/
    /// a:srgbClr val="00425E"` (dark blue) while its shape's `a:fontRef`
    /// names `lt1` (white) — so with only the fontRef read, five labels
    /// painted white-on-pale-blue and were effectively invisible.
    pub color: Option<ResolvedColor>,
    /// `a:rPr@b`, OOXML boolean lexical space; `false` when unauthored.
    pub bold: bool,
    /// `a:rPr@i`. Authored `1` on every run of `lo_sd_tdf125551`'s first
    /// drawing, and PowerPoint does slant them.
    pub italic: bool,
}

/// `dsp:txBody/a:bodyPr@anchor` — where the text block sits vertically
/// inside the shape's own box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagramAnchor {
    /// `t`, and ECMA's terminal default for an unauthored `@anchor`.
    #[default]
    Top,
    /// `ctr`.
    Center,
    /// `b`.
    Bottom,
}

/// `dsp:txBody/a:p@algn` — where a line starts horizontally inside the
/// shape's own inset box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagramAlign {
    /// `l`, and the default for an unauthored `@algn`. `just`/`justLow`/
    /// `dist`/`thaiDist` all land here too — the same narrower scope
    /// [`xenon_raster::backend::GlyphRunPaint::line_start_offset_emu`]'s
    /// own doc comment already discloses for ordinary text (a shift of
    /// the line's start, never a re-justification of its word gaps).
    #[default]
    Left,
    /// `ctr`.
    Center,
    /// `r`.
    Right,
}

/// One `a:p` of a `dsp:txBody`: its runs plus its own `a:pPr@algn`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramParagraph {
    /// `a:pPr@algn`.
    pub align: DiagramAlign,
    /// The paragraph's `a:r*` runs, document order.
    pub runs: Vec<DiagramRun>,
}

/// [`DiagramRun`]'s still-raw twin, private to this module — the colour
/// is a [`FillRef`] here because [`read_txbody_paragraphs`] has no
/// `clr_map`/`scheme` in scope; [`resolve_slide_diagrams`] does, and
/// resolves it there.
struct RawDiagramRun {
    text: String,
    sz_centipt: Option<i32>,
    color: Option<FillRef>,
    bold: bool,
    italic: bool,
}

/// [`DiagramParagraph`]'s still-raw twin (see [`RawDiagramRun`]).
struct RawDiagramParagraph {
    align: DiagramAlign,
    runs: Vec<RawDiagramRun>,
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
                    rot_60kdeg: s.rot_60kdeg,
                    flip_h: s.flip_h,
                    flip_v: s.flip_v,
                    kind: s
                        .prst_geom
                        .as_ref()
                        .map_or(PathKind::Rect, |(prst, span)| preset_name_kind(prst, span)),
                    fill: s
                        .fill_ref
                        .as_ref()
                        .and_then(|f| resolve_dsp_color(f, clr_map, scheme)),
                    gradient: s
                        .grad_fill
                        .as_ref()
                        .and_then(|g| resolve_gradient_fill(g, clr_map, scheme)),
                    // Already resolved to bytes back in `load_dsp_shapes`
                    // (needs the drawing part's own name + `package`, not
                    // `clr_map`/`scheme` — a plain field carry, not a
                    // color-resolution step like `fill`/`line`/
                    // `text_color` above/below).
                    fill_image_bytes: s.fill_image_bytes,
                    fill_image_grayscale: s.fill_image_grayscale,
                    line: s
                        .line_ref
                        .as_ref()
                        .and_then(|f| resolve_dsp_color(f, clr_map, scheme)),
                    shadow: s.shadow_raw.as_ref().and_then(|raw| {
                        let (dx_emu, dy_emu) = shadow_offset_emu(raw.dist_emu, raw.dir_60kdeg);
                        Some(ResolvedOuterShadow {
                            color: resolve_dsp_color(&raw.color, clr_map, scheme)?,
                            dx_emu,
                            dy_emu,
                            blur_emu: raw.blur_emu,
                        })
                    }),
                    text_color: s
                        .font_ref
                        .as_ref()
                        .and_then(|f| resolve_dsp_color(f, clr_map, scheme)),
                    body_insets_emu: s.body_insets_emu,
                    text_box_emu: s.text_box_emu,
                    anchor: s.anchor,
                    paragraphs: s
                        .paragraphs
                        .into_iter()
                        .map(|para| DiagramParagraph {
                            align: para.align,
                            runs: para
                                .runs
                                .into_iter()
                                .map(|r| DiagramRun {
                                    text: r.text,
                                    sz_centipt: r.sz_centipt,
                                    color: r
                                        .color
                                        .as_ref()
                                        .and_then(|f| resolve_dsp_color(f, clr_map, scheme)),
                                    bold: r.bold,
                                    italic: r.italic,
                                })
                                .collect(),
                        })
                        .collect(),
                })
                .collect();
            Some((frame_id, resolved))
        })
        .collect()
}

/// The still-raw (scheme names, not colors) form [`load_dsp_shapes`]
/// extracts, private to this module — [`resolve_slide_diagrams`] is the
/// only consumer and resolves it immediately. `fill_image_bytes`/
/// `fill_image_grayscale` are the one exception to "still raw": unlike
/// the scheme-name fields (which need `clr_map`/`scheme`, only in scope
/// in [`resolve_slide_diagrams`]), a blip's `r:embed` needs the
/// **drawing part's own name** plus the `Package` — both already in
/// scope right here in [`load_dsp_shapes`]/[`read_dsp_sp`], so resolving
/// eagerly avoids threading a third context value an extra layer out for
/// no benefit.
struct RawDspShape {
    off_emu: (i64, i64),
    ext_emu: (i64, i64),
    rot_60kdeg: i32,
    flip_h: bool,
    flip_v: bool,
    /// `dsp:spPr/a:prstGeom@prst` plus that element's own verbatim
    /// source span (the `a:avLst` guide scanner's input) -- see
    /// [`read_dsp_sp`]'s own comment for why the span must travel with
    /// the name.
    prst_geom: Option<(String, String)>,
    fill_ref: Option<FillRef>,
    grad_fill: Option<GradientFill>,
    fill_image_bytes: Option<Vec<u8>>,
    fill_image_grayscale: bool,
    line_ref: Option<FillRef>,
    /// `dsp:spPr/a:effectLst/a:outerShdw`, still raw: its colour
    /// reference plus the `blurRad`/`dist`/`dir` triple verbatim, exactly
    /// as [`crate::theme::outer_shadow_attrs`] reads them for a `p:sp`.
    /// Resolved (colour, and `dist`/`dir` -> `dx`/`dy`) in
    /// [`resolve_slide_diagrams`], where `clr_map`/`scheme` are in scope.
    shadow_raw: Option<RawDspShadow>,
    font_ref: Option<FillRef>,
    body_insets_emu: (i64, i64, i64, i64),
    text_box_emu: Option<((i64, i64), (i64, i64))>,
    anchor: DiagramAnchor,
    paragraphs: Vec<RawDiagramParagraph>,
}

/// [`RawDspShape::shadow_raw`]'s payload: one `a:outerShdw`'s colour
/// reference and its three geometry attributes, still unresolved. A
/// named struct rather than a bare tuple purely so the three same-typed
/// `i64`s cannot be transposed at the one construction and one
/// consumption site.
struct RawDspShadow {
    color: FillRef,
    /// `a:outerShdw@blurRad`, EMU (`0` when unauthored -- ECMA's default,
    /// the same one [`crate::theme::outer_shadow_attrs`] applies).
    blur_emu: i64,
    /// `a:outerShdw@dist`, EMU.
    dist_emu: i64,
    /// `a:outerShdw@dir`, sixty-thousandths of a degree clockwise from
    /// +x (so `5400000` is straight down).
    dir_60kdeg: i64,
}

/// The two-part navigation chain: `(slide part, r:dm)` -> data part ->
/// its `dsp:dataModelExt@relId` -> `(slide part, relId)` -> drawing part
/// -> [`dsp_shapes_in_drawing`]. Both hops use the exact
/// `rel_graph().edge(...).navigable_target()` chain
/// [`crate::image`]'s `resolve_embed_bytes` already uses (dangling/
/// external/self-loop edges all resolve `None` there). `None` anywhere
/// degrades the whole frame to unpainted — see
/// [`resolve_slide_diagrams`]'s own doc comment. `drawing_part_name` is
/// threaded into [`dsp_shapes_in_drawing`] so each `dsp:sp`'s own
/// `a:blipFill@r:embed` (if any) resolves against **this part's own**
/// rels file, not the slide's — see the module doc comment's blipFill
/// section.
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
    Some(dsp_shapes_in_drawing(
        drawing_tree,
        package,
        drawing_part_name,
    ))
}

/// Walk `dsp:drawing/dsp:spTree`'s **direct** `dsp:sp` children (see the
/// module doc comment for why direct-only) into [`RawDspShape`]s. A `sp`
/// with no parseable `a:xfrm` off+ext is skipped entirely — there is
/// nothing to place it with (same "skipped rather than fabricated"
/// posture as every other missing-transform site in this workspace).
/// `package`/`drawing_part_name` pass straight through to
/// [`read_dsp_sp`], needed only for that function's own blipFill-bytes
/// resolution.
fn dsp_shapes_in_drawing(
    tree: &RawTree,
    package: &Package,
    drawing_part_name: &str,
) -> Vec<RawDspShape> {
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
        if let Some(shape) = read_dsp_sp(tree, child, package, drawing_part_name) {
            out.push(shape);
        }
    }
    out
}

/// One `dsp:sp` -> [`RawDspShape`]; `None` without a complete
/// `spPr/a:xfrm` (off **and** ext). `package`/`drawing_part_name` are
/// used only for [`RawDspShape::fill_image_bytes`]'s own `r:embed` ->
/// [`resolve_embed_bytes`] lookup.
fn read_dsp_sp(
    tree: &RawTree,
    sp: usize,
    package: &Package,
    drawing_part_name: &str,
) -> Option<RawDspShape> {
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
    // `a:xfrm`'s own rotation/flip, the same three attributes an
    // ordinary `p:sp`'s `a:xfrm` carries and `xenon_model::lift` already
    // reads for it. Unauthored means unrotated/unflipped -- never a
    // fabricated default.
    let rot_60kdeg = element_attr_i64(tree, xfrm, b"rot")
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(0);
    let flip_h = element_attr_bool(tree, xfrm, b"flipH").unwrap_or(false);
    let flip_v = element_attr_bool(tree, xfrm, b"flipV").unwrap_or(false);

    // The preset name AND the `<a:prstGeom>` span it was read from: the
    // span is what `preset_name_kind`'s own `a:avLst` guide extractors
    // scan. Passing `""` here (as this reader used to) silently swapped
    // every authored adjustment for its ECMA default, which is not a
    // small error on a diagram: `lo_sd_bnc862510_5`'s `pie` authors
    // `adj1=5400000`/`adj2=16200000` — a LEFT HALF disc — and defaulted
    // to `0`/`16200000`, three quarters of a circle, painting a whole
    // extra quadrant PowerPoint leaves empty.
    let prst_geom = direct_child_by_local(tree, sp_pr, b"prstGeom").and_then(|n| {
        let name = element_attr_utf8(tree, n, b"prst")?;
        let span = std::str::from_utf8(tree.bytes(tree.node(n).span))
            .ok()?
            .to_string();
        Some((name, span))
    });

    // Fill: spPr's own DIRECT solidFill child only -- a recursive search
    // would reach into `a:ln`'s own nested solidFill (the stroke color)
    // whenever the fill choice is absent.
    let fill_ref = direct_child_by_local(tree, sp_pr, b"solidFill")
        .and_then(|n| color_ref_at(tree, n));
    // Gradient fill: spPr's own DIRECT `a:gradFill` child, the third arm
    // of the same `EG_FillProperties` choice `a:solidFill`/`a:blipFill`
    // sit in. Parsed by handing the node's verbatim source span to the
    // one `a:gsLst`/`a:lin` scanner an ordinary `p:sp`'s own gradient
    // already goes through -- SmartArt's fallback drawing authors
    // gradients constantly (every chevron, sphere and panel in
    // `lo_sd_tdf125551`; `poi_smartart-simple`'s "def" circle;
    // `lo_sd_bnc862510_5`'s pie), and without this each one painted
    // nothing at all.
    let grad_fill = direct_child_by_local(tree, sp_pr, b"gradFill")
        .and_then(|n| std::str::from_utf8(tree.bytes(tree.node(n).span)).ok())
        .and_then(parse_gs_lst_and_lin)
        .map(|(stops, angle_60000ths)| GradientFill {
            stops,
            angle_60000ths,
        });
    // Picture fill: spPr's own DIRECT blipFill child (mutually exclusive
    // with `solidFill` above per ECMA's `EG_FillProperties` choice group —
    // a real `dsp:sp` authors at most one). `a:blip@r:embed` resolves
    // against `drawing_part_name`'s own rels (see this function's own doc
    // comment); an `r:link`-only blip, or an embed rid that does not
    // resolve to a real media part, leaves `fill_image_bytes` `None` —
    // same "absent, never fabricated" posture as `fill_scheme`.
    let blip_fill = direct_child_by_local(tree, sp_pr, b"blipFill");
    let blip = blip_fill.and_then(|bf| direct_child_by_local(tree, bf, b"blip"));
    let fill_image_bytes = blip
        .and_then(|b| element_attr_utf8(tree, b, b"r:embed"))
        .and_then(|rid| resolve_embed_bytes(package, drawing_part_name, &rid));
    // `a:blip/a:grayscl` presence -- the same bit
    // `crate::theme::shape_blip_fill_grayscl` reads for an ordinary
    // shape's own blip, applied only when there is a real resolved image
    // to apply it to.
    let fill_image_grayscale = fill_image_bytes.is_some()
        && blip.is_some_and(|b| direct_child_by_local(tree, b, b"grayscl").is_some());
    let line_ref = direct_child_by_local(tree, sp_pr, b"ln")
        .and_then(|ln| direct_child_by_local(tree, ln, b"solidFill"))
        .and_then(|n| color_ref_at(tree, n));
    // `dsp:spPr`'s own DIRECT `a:effectLst/a:outerShdw` -- direct-child
    // navigation for the same reason the fill above uses it: a recursive
    // search for "outerShdw" would be fine today but a direct-child walk
    // is the one that stays correct if a `dsp:sp` ever nests an effect
    // list somewhere else. The colour comes off the `a:outerShdw` span
    // through the same `color_ref_at` every other colour here uses, so
    // the authored `a:alpha val="35000"` travels with it as a transform
    // op rather than being dropped.
    let shadow_raw = direct_child_by_local(tree, sp_pr, b"effectLst")
        .and_then(|fx| direct_child_by_local(tree, fx, b"outerShdw"))
        .and_then(|sh| {
            Some(RawDspShadow {
                color: color_ref_at(tree, sh)?,
                blur_emu: element_attr_i64(tree, sh, b"blurRad").unwrap_or(0),
                dist_emu: element_attr_i64(tree, sh, b"dist").unwrap_or(0),
                dir_60kdeg: element_attr_i64(tree, sh, b"dir").unwrap_or(0),
            })
        });
    // `dsp:sp`'s own `dsp:style/a:fontRef/a:schemeClr@val` -- a run with
    // no direct color (the common case: PowerPoint's diagram-drawing
    // fallback authors `a:rPr` bare, `<a:t>A</a:t>`, no `a:solidFill`
    // anywhere) inherits its character color from here, the same style-
    // matrix mechanism a plain `p:sp`'s `p:style/a:fontRef` already is
    // for `xenon-core::theme::shape_style_font_ref` -- `dsp:style` is a
    // different namespace but the identical local-name shape
    // (`a:fontRef` wraps the color ref directly, no `a:solidFill`
    // wrapper, unlike `spPr`'s fill/line above).
    let font_ref = direct_child_by_local(tree, sp, b"style")
        .and_then(|style| direct_child_by_local(tree, style, b"fontRef"))
        .and_then(|n| color_ref_at(tree, n));

    let tx_body = direct_child_by_local(tree, sp, b"txBody");
    let body_pr = tx_body.and_then(|tx| direct_child_by_local(tree, tx, b"bodyPr"));
    let inset = |attr: &[u8], default: i64| {
        body_pr
            .and_then(|bp| element_attr_i64(tree, bp, attr))
            .unwrap_or(default)
    };
    let body_insets_emu = (
        inset(b"lIns", DEFAULT_INSET_L_EMU),
        inset(b"tIns", DEFAULT_INSET_T_EMU),
        inset(b"rIns", DEFAULT_INSET_R_EMU),
        inset(b"bIns", DEFAULT_INSET_B_EMU),
    );
    // `dsp:txXfrm` -- the text's own box, stored relative to this
    // shape's `a:off` so the paint side can add it to whatever device
    // origin the shape lands at. Deliberately read as a DIRECT child of
    // `dsp:sp`: it is `dsp:spPr`'s sibling, and a recursive search for
    // an "xfrm" would find `spPr`'s own first.
    let text_box_emu = direct_child_by_local(tree, sp, b"txXfrm").and_then(|tx| {
        let t_off = direct_child_by_local(tree, tx, b"off")?;
        let t_ext = direct_child_by_local(tree, tx, b"ext")?;
        Some((
            (
                element_attr_i64(tree, t_off, b"x")? - off_emu.0,
                element_attr_i64(tree, t_off, b"y")? - off_emu.1,
            ),
            (
                element_attr_i64(tree, t_ext, b"cx")?,
                element_attr_i64(tree, t_ext, b"cy")?,
            ),
        ))
    });
    let anchor = body_pr
        .and_then(|bp| element_attr_utf8(tree, bp, b"anchor"))
        .map_or(DiagramAnchor::Top, |v| match v.as_str() {
            "ctr" => DiagramAnchor::Center,
            "b" => DiagramAnchor::Bottom,
            _ => DiagramAnchor::Top,
        });
    let paragraphs = tx_body
        .map(|tx| read_txbody_paragraphs(tree, tx))
        .unwrap_or_default();

    Some(RawDspShape {
        off_emu,
        ext_emu,
        rot_60kdeg,
        flip_h,
        flip_v,
        prst_geom,
        fill_ref,
        grad_fill,
        fill_image_bytes,
        fill_image_grayscale,
        line_ref,
        shadow_raw,
        font_ref,
        body_insets_emu,
        text_box_emu,
        anchor,
        paragraphs,
    })
}

/// The colour reference a colour-bearing element (`a:solidFill`,
/// `a:fontRef`, an `a:gs` stop) declares: base colour **plus its
/// transform chain**, read by handing that node's own verbatim source
/// span ([`RawTree::bytes`] of [`xenon_xml::rawtree::RawNode::span`] —
/// the whole element, children included) to the one scanner
/// [`crate::theme::color_ref_in`] every other colour in this engine
/// already goes through.
///
/// This module previously read `a:schemeClr@val` alone and discarded
/// everything else, which is not a narrowing of SmartArt colour — it is
/// a removal of it. A diagram's per-node colour variation is authored
/// *entirely* in those discarded children: `poi_smartart-simple`'s three
/// circles are all `a:schemeClr val="accent4"`, distinguished only by
/// `a:alpha val="50000"` on one and `a:hueOff`/`a:satOff`/`a:lumOff` on
/// another, and `lo_sd_tdf125551`'s five list bars are `a:srgbClr
/// val="DBF3F9"` — no `a:schemeClr` at all, so they resolved to `None`
/// and painted nothing.
fn color_ref_at(tree: &RawTree, node: usize) -> Option<FillRef> {
    let text = std::str::from_utf8(tree.bytes(tree.node(node).span)).ok()?;
    color_ref_in(text)
}

/// One [`FillRef`] -> [`ResolvedColor`]: base resolution through
/// [`crate::theme::resolve_fill_color_ref`] then the full LR-A2
/// transform chain through [`apply_color_transforms`] — byte-identical
/// to [`crate::theme::resolve_shape_fill`]'s own two lines, applied to a
/// `dsp:sp`'s colour rather than a `p:sp`'s. `None` for an unresolvable
/// base (an unmapped `a:schemeClr` slot), the same "absent, never
/// fabricated" posture the rest of this module keeps.
fn resolve_dsp_color(
    fill: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let rgb = resolve_fill_color_ref(&fill.base, clr_map, scheme)?;
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &fill.transforms))
}

/// `dsp:txBody`'s direct `a:p` children, each its own direct `a:r` runs
/// (text via [`xenon_xml::text::element_text`]'s entity-decoding read,
/// size via a directly-authored `a:rPr@sz`) — the same paragraph/run
/// shape [`crate::table`]'s cell reader produces, over a parsed tree
/// instead of a raw span. A run with no `a:t` contributes an empty-text
/// entry (structurally present, nothing to shape), mirroring that
/// module's own posture.
fn read_txbody_paragraphs(tree: &RawTree, tx_body: usize) -> Vec<RawDiagramParagraph> {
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
        let align = direct_child_by_local(tree, p, b"pPr")
            .and_then(|ppr| element_attr_utf8(tree, ppr, b"algn"))
            .map_or(DiagramAlign::Left, |v| match v.as_str() {
                "ctr" => DiagramAlign::Center,
                "r" => DiagramAlign::Right,
                _ => DiagramAlign::Left,
            });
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
            // The run's OWN direct colour/bold/italic. `a:rPr`'s direct
            // `a:solidFill` child only -- `a:rPr` also nests colour inside
            // `a:ln`, `a:highlight` and `a:uFill`, none of which is the
            // glyph colour.
            let color = r_pr
                .and_then(|rpr| direct_child_by_local(tree, rpr, b"solidFill"))
                .and_then(|n| color_ref_at(tree, n));
            let bold = r_pr
                .and_then(|rpr| element_attr_bool(tree, rpr, b"b"))
                .unwrap_or(false);
            let italic = r_pr
                .and_then(|rpr| element_attr_bool(tree, rpr, b"i"))
                .unwrap_or(false);
            let text = direct_child_by_local(tree, r, b"t")
                .and_then(|t| xenon_xml::text::element_text(tree, t).ok())
                .unwrap_or_default();
            runs.push(RawDiagramRun {
                text,
                sz_centipt,
                color,
                bold,
                italic,
            });
        }
        paragraphs.push(RawDiagramParagraph { align, runs });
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

/// An attribute in ECMA's boolean lexical space (`1`/`0`/`true`/`false`)
/// -- the same four spellings `xenon_model::lift`'s own `parse_bool`
/// accepts for a `p:sp`'s `a:xfrm@flipH`. `None` for an absent attribute
/// or an unrecognised spelling; the caller treats both as "unauthored".
fn element_attr_bool(tree: &RawTree, node: usize, attr: &[u8]) -> Option<bool> {
    match element_attr_utf8(tree, node, attr)?.as_str() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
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
    use crate::theme::{FillColorRef, Rgb};
    use xenon_xml::emit::Anchor;

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    /// Deterministic stored-only single-disk ZIP -- copied verbatim from
    /// `xenon-model/tests/package_read.rs`'s own `build_zip` (the
    /// established, already-proven pattern every OPC-building test in
    /// this workspace uses; there is no shared `tests/common` module to
    /// import it from, since integration test files are separate crates
    /// -- Rust's own limitation, not a decision to duplicate; the same
    /// note `crate::image`'s own test-module copy already carries).
    fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in members {
            let lho = u32::try_from(out.len()).expect("small archive");
            let size = u32::try_from(data.len()).expect("small member");
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x0021u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0x0021u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&lho.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_offset = u32::try_from(out.len()).expect("small archive");
        let cd_size = u32::try_from(cd.len()).expect("small archive");
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// A real, minimal, in-memory `.pptx`-shaped OPC package whose
    /// **`ppt/diagrams/drawing1.xml`** part (not the slide) owns a rels
    /// file linking `rId1` to a real media part -- opened through the
    /// real `xenon_opc`/`xenon_model` machinery, the same "exercise real
    /// rel-graph edges honestly" posture `crate::image`'s own
    /// `package_with_one_image` test helper already documents. Deliberately
    /// gives the SLIDE part no rels of its own at all (only `_rels/.rels`
    /// exists package-wide besides the drawing's), so any test resolving
    /// `rId1` successfully through this package's slide part name would be
    /// proof of a real bug (resolving against the wrong part's rels) --
    /// the exact confusion the module doc comment's blipFill section
    /// warns against.
    fn package_with_drawing_and_one_image(media_bytes: &[u8]) -> (Package, &'static str) {
        let drawing_rels: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;
        let members: Vec<(&str, &[u8])> = vec![
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", b"<x/>"),
            ("ppt/diagrams/drawing1.xml", b"<x/>"),
            ("ppt/diagrams/_rels/drawing1.xml.rels", drawing_rels),
            ("ppt/media/image1.png", media_bytes),
        ];
        let bytes = build_zip(&members);
        let package = Package::open(
            &bytes,
            &xenon_opc::container::OpcLimits::default(),
            &XmlLimits::default(),
        )
        .expect("a minimal, well-formed package must open");
        (package, "/ppt/diagrams/drawing1.xml")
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
    fn dsp_shapes_in_drawing_reads_geometry_colors_and_text() {
        let tree = RawTree::parse(MINI_DRAWING_XML, &XmlLimits::default()).expect("parses");
        // Neither `dsp:sp` here authors a `blipFill`, so this test needs
        // no real media part -- an empty-media package still exercises
        // the real `package`/`drawing_part_name` plumbing the function
        // signature now requires.
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 2);

        let a = &shapes[0];
        assert_eq!(a.off_emu, (100, 200), "spPr xfrm off, never dsp:txXfrm's");
        assert_eq!(a.ext_emu, (300, 400));
        assert_eq!(a.prst_geom.as_ref().map(|(n, _)| n.as_str()), Some("rect"));
        assert_eq!(
            a.fill_ref.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Scheme("accent1".into())),
            "the fill's own schemeClr"
        );
        assert_eq!(
            a.line_ref.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Scheme("lt1".into())),
            "the a:ln-nested schemeClr, kept distinct from the fill's"
        );
        assert_eq!(
            a.font_ref.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Scheme("lt1".into())),
            "dsp:style/a:fontRef's own schemeClr, distinct from spPr's fill/line"
        );
        assert_eq!(a.paragraphs.len(), 1);
        assert_eq!(a.paragraphs[0].runs.len(), 1);
        assert_eq!(a.paragraphs[0].runs[0].text, "A");
        assert_eq!(a.paragraphs[0].runs[0].sz_centipt, Some(6500));

        let b = &shapes[1];
        assert_eq!(b.off_emu, (100, 700));
        assert_eq!(b.prst_geom.as_ref().map(|(n, _)| n.as_str()), Some("ellipse"));
        // This assertion used to read `fill_scheme == None, "srgbClr is
        // not a scheme color -- absent, never fabricated"`, and it was
        // green for exactly as long as the bug lived: a `dsp:sp` whose
        // fill is a literal `a:srgbClr` painted NOTHING. That is not
        // "absent, never fabricated" -- the colour is right there in the
        // file. `lo_sd_tdf125551`'s five list bars are `a:srgbClr
        // val="DBF3F9"` and PowerPoint paints every one of them.
        assert_eq!(
            b.fill_ref.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Srgb(Rgb {
                r: 0x11,
                g: 0x22,
                b: 0x33
            })),
            "a literal a:srgbClr fill is a real colour, not an absence"
        );
        assert_eq!(b.line_ref, None, "no a:ln authored at all");
        assert_eq!(b.font_ref, None, "no dsp:style authored at all");
        assert_eq!(
            b.fill_image_bytes, None,
            "neither shape here authors a:blipFill at all"
        );
        assert!(!b.fill_image_grayscale);
        assert_eq!(b.paragraphs[0].runs[0].text, "B");
        assert_eq!(b.paragraphs[0].runs[0].sz_centipt, None);
    }

    /// `poi_smartart-simple.pptx` slide 1's own `ppt/diagrams/
    /// drawing1.xml`, second `dsp:sp` (the "def" circle) — its `a:gradFill`
    /// span verbatim, wrapped in the minimum surrounding structure.
    /// PowerPoint paints this circle teal-to-purple; before this read
    /// existed it painted nothing at all, so the shape's own white "def"
    /// text sat on the white slide and vanished with it.
    ///
    /// Two details this fixture pins that a hand-written one would miss:
    /// the stops are authored **out of order** (`pos="100000"` first), and
    /// the `pos=100000` stop carries `a:alpha val="75000"` — so a reader
    /// that trusted document order, or dropped the transform chain, would
    /// still produce two stops and still look plausible.
    const GRAD_FILL_DRAWING_XML: &[u8] = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="691737" y="225551"/><a:ext cx="488696" cy="488696"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:gradFill flip="none" rotWithShape="1"><a:gsLst><a:gs pos="100000"><a:srgbClr val="7D2AE7"><a:alpha val="75000"/></a:srgbClr></a:gs><a:gs pos="0"><a:srgbClr val="01C3CC"/></a:gs></a:gsLst><a:lin ang="2700000" scaled="1"/><a:tileRect/></a:gradFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn dsp_shapes_read_a_grad_fill_with_its_stops_sorted_and_transforms_applied() {
        let tree = RawTree::parse(GRAD_FILL_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 1);
        let s = &shapes[0];
        assert_eq!(
            s.fill_ref, None,
            "a:gradFill is the direct fill child here -- a:solidFill's \
             own reader must not claim it"
        );
        let grad = s.grad_fill.as_ref().expect("the a:gradFill is read");
        assert_eq!(grad.angle_60000ths, 2_700_000, "a:lin@ang, verbatim");
        assert_eq!(grad.stops.len(), 2);

        // Resolution is colour-map-independent here: both stops are
        // literal a:srgbClr, so an empty ClrMap/ColorScheme still resolves
        // them -- which is exactly what isolates the gradient read from
        // the theme chain.
        let resolved = resolve_gradient_fill(grad, &ClrMap::default(), &ColorScheme::default())
            .expect("both stops are literal srgbClr -- always resolvable");
        assert_eq!(
            resolved.stops.iter().map(|s| s.pos).collect::<Vec<_>>(),
            vec![0, 100_000],
            "sorted by pos, NOT the document order the file authors"
        );
        assert_eq!(
            (resolved.stops[0].color.r, resolved.stops[0].color.g, resolved.stops[0].color.b),
            (0x01, 0xC3, 0xCC),
            "pos=0 is the teal stop, the one authored SECOND"
        );
        assert_eq!(resolved.stops[0].color.a, 255, "no alpha op on this stop");
        assert_eq!(
            (resolved.stops[1].color.r, resolved.stops[1].color.g, resolved.stops[1].color.b),
            (0x7D, 0x2A, 0xE7)
        );
        assert_eq!(
            resolved.stops[1].color.a, 191,
            "a:alpha val=75000 -> 75% of 255; dropping the transform \
             chain would leave this opaque and still look like a gradient"
        );
    }

    /// `lo_sd_bnc862510_5.pptx` slide 1's own `ppt/diagrams/drawing1.xml`,
    /// first `dsp:sp` — its `a:prstGeom` verbatim. `adj1`/`adj2` are the
    /// pie's start/end angles; PowerPoint paints the LEFT HALF of the
    /// disc with them, and the whole three-quarter default without them.
    const PIE_ADJ_DRAWING_XML: &[u8] = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2032000" cy="2032000"/></a:xfrm><a:prstGeom prst="pie"><a:avLst><a:gd name="adj1" fmla="val 5400000"/><a:gd name="adj2" fmla="val 16200000"/></a:avLst></a:prstGeom></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn dsp_shapes_keep_the_prst_geom_span_so_av_lst_guides_survive() {
        let tree = RawTree::parse(PIE_ADJ_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 1);
        let (prst, span) = shapes[0].prst_geom.as_ref().expect("prstGeom read");
        assert_eq!(prst, "pie");
        assert!(
            span.contains(r#"<a:gd name="adj1" fmla="val 5400000"/>"#),
            "the guide span must travel with the name -- it is the only \
             thing preset_name_kind has to read an adjustment out of"
        );
        assert_eq!(
            preset_name_kind(prst, span),
            PathKind::Pie {
                st_ang: 5_400_000,
                en_ang: 16_200_000,
            },
            "the AUTHORED left-half angles, not the 0..16_200_000 default"
        );
        assert_ne!(
            preset_name_kind(prst, span),
            preset_name_kind(prst, ""),
            "if these agreed the fixture would not distinguish the fix"
        );
    }

    /// `lo_sd_tdf125551.pptx` slide 1's own `ppt/diagrams/drawing2.xml`,
    /// second `dsp:sp` — its `a:xfrm` verbatim. Every shape in that
    /// drawing carries `rot="5400000"`; the box is 785633 x 3047875 EMU,
    /// i.e. nearly four times taller than wide, and PowerPoint lays it
    /// FLAT across the frame. Dropping `@rot` therefore does not nudge
    /// this shape, it stands it on end.
    const ROTATED_DRAWING_XML: &[u8] = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm rot="5400000"><a:off x="1977187" y="-991464"/><a:ext cx="785633" cy="3047875"/></a:xfrm><a:prstGeom prst="round2SameRect"><a:avLst/></a:prstGeom></dsp:spPr></dsp:sp><dsp:sp><dsp:spPr><a:xfrm flipH="1" flipV="true"><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn dsp_shapes_read_the_xfrm_rotation_and_both_flip_spellings() {
        let tree = RawTree::parse(ROTATED_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 2);

        let rotated = &shapes[0];
        assert_eq!(rotated.rot_60kdeg, 5_400_000, "90 degrees, clockwise");
        assert!(!rotated.flip_h);
        assert!(!rotated.flip_v);
        assert_eq!(
            rotated.ext_emu,
            (785_633, 3_047_875),
            "the ext stays as authored -- rotation is a transform, not a \
             swap of cx/cy"
        );

        // `flipH="1"` and `flipV="true"` are both ECMA-legal spellings of
        // the same thing; a reader that only matched one of them would
        // still look correct on half the corpus.
        let flipped = &shapes[1];
        assert_eq!(flipped.rot_60kdeg, 0, "unauthored rot is no rotation");
        assert!(flipped.flip_h);
        assert!(flipped.flip_v);
    }

    /// `lo_sd_tdf125551.pptx` slide 1's own `ppt/diagrams/drawing1.xml`,
    /// second `dsp:sp`, trimmed to the elements under test: the shape's
    /// `dsp:style/a:fontRef` names `lt1` (white) and its run's own
    /// `a:rPr` authors `a:srgbClr val="00425E"` (dark blue) plus `i="1"`.
    /// PowerPoint paints the run dark blue and slanted.
    const RUN_PROPS_DRAWING_XML: &[u8] = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="294716" y="193185"/><a:ext cx="3559391" cy="386618"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="DBF3F9"/></a:solidFill></dsp:spPr><dsp:style><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></dsp:style><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="3200" i="1"><a:solidFill><a:srgbClr val="00425E"/></a:solidFill></a:rPr><a:t>Objetivos</a:t></a:r><a:r><a:rPr lang="en-US" sz="3200" b="1"/><a:t> plain</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn a_dsp_runs_own_rpr_colour_outranks_the_shapes_font_ref() {
        let tree = RawTree::parse(RUN_PROPS_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 1);
        let s = &shapes[0];

        // The shape-level style reference is still read -- it is the
        // fallback for a run that authors no colour of its own.
        assert_eq!(
            s.font_ref.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Scheme("lt1".into())),
        );

        let runs = &s.paragraphs[0].runs;
        assert_eq!(runs.len(), 2);
        assert_eq!(
            runs[0].color.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Srgb(Rgb {
                r: 0x00,
                g: 0x42,
                b: 0x5E
            })),
            "the run's own a:rPr/a:solidFill -- NOT the fontRef's lt1. \
             Reading only the fontRef painted this label white on a pale \
             blue bar, which is not a colour error so much as an \
             invisibility one"
        );
        assert!(runs[0].italic, "a:rPr@i=\"1\"");
        assert!(!runs[0].bold);

        // A run with no colour of its own must stay None, so the caller
        // can tell "author said nothing" from "author said white" and
        // fall back to the fontRef only in the first case.
        assert_eq!(runs[1].color, None, "no a:solidFill on this run's a:rPr");
        assert!(runs[1].bold, "a:rPr@b=\"1\"");
        assert!(!runs[1].italic);
    }

    /// `poi_smartart-simple.pptx` slide 1's own first `dsp:sp` and
    /// `lo_sd_bnc862510_5.pptx`'s own second, trimmed to the two elements
    /// that disagree: `dsp:spPr/a:xfrm` and `dsp:txXfrm`.
    const TX_XFRM_DRAWING_XML: &[u8] = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="475582" y="9397"/><a:ext cx="488696" cy="488696"/></a:xfrm></dsp:spPr><dsp:txBody><a:bodyPr anchor="ctr" lIns="306879" tIns="81280"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:t>abc</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="531971" y="75183"/><a:ext cx="375920" cy="155067"/></dsp:txXfrm></dsp:sp><dsp:sp><dsp:spPr><a:xfrm><a:off x="1016000" y="0"/><a:ext cx="5407508" cy="2032000"/></a:xfrm></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn="r"/><a:r><a:t>Text was expanded</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="1016000" y="0"/><a:ext cx="2703754" cy="2032000"/></dsp:txXfrm></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn dsp_shapes_read_the_tx_xfrm_text_box_the_body_pr_insets_the_anchor_and_the_algn() {
        let tree = RawTree::parse(TX_XFRM_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 2);

        let circle = &shapes[0];
        assert_eq!(
            circle.text_box_emu,
            Some(((56_389, 65_786), (375_920, 155_067))),
            "stored RELATIVE to the shape's own a:off (531971-475582, \
             75183-9397), which is the frame the paint offsets use"
        );
        // The distinction this pins: the text box is 155067 tall inside a
        // 488696-tall circle, and starts 65786 down. `anchor="ctr"` centres
        // in THAT, which is the circle's top third -- not in the circle,
        // which would sit the label ~14px lower than PowerPoint puts it.
        assert!(
            circle.text_box_emu.expect("read above").1 .1 < circle.ext_emu.1 / 2,
            "the text box is less than half the shape's height"
        );
        assert_eq!(circle.anchor, DiagramAnchor::Center);
        assert_eq!(circle.paragraphs[0].align, DiagramAlign::Center);
        assert_eq!(
            circle.body_insets_emu,
            (306_879, 81_280, DEFAULT_INSET_R_EMU, DEFAULT_INSET_B_EMU),
            "authored lIns/tIns; the two unauthored ones keep ECMA's own \
             defaults rather than collapsing to zero"
        );

        let half_width_box = &shapes[1];
        assert_eq!(
            half_width_box.text_box_emu,
            Some(((0, 0), (2_703_754, 2_032_000))),
            "same origin as the shape, but exactly HALF its 5407508 width \
             -- this is why PowerPoint wraps the label onto two lines"
        );
        assert_eq!(
            half_width_box.anchor,
            DiagramAnchor::Top,
            "unauthored @anchor is ECMA's own terminal default"
        );
        assert_eq!(half_width_box.paragraphs[0].align, DiagramAlign::Right);
    }

    #[test]
    fn dsp_shapes_skip_an_sp_with_no_xfrm() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr/></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        assert!(dsp_shapes_in_drawing(&tree, &package, drawing_part_name).is_empty());
    }

    /// Byte-for-byte the driving fixture's own fourth `dsp:sp` (the
    /// unlabeled ellipse, `Test_Examples/pptx/poi_smartart-simple.pptx`
    /// slide 1's own `ppt/diagrams/drawing1.xml`), confirming the exact
    /// gap this ticket closes: `spPr`'s direct fill child is `a:blipFill`,
    /// not `a:solidFill`.
    const BLIP_FILL_DRAWING_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp modelId="{B0DF3F4E-A375-EB49-AB27-EE2F66D1C44E}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="259428" y="225551"/><a:ext cx="488696" cy="488696"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom><a:blipFill rotWithShape="0"><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId1"/><a:stretch><a:fillRect l="-25000" r="-25000"/></a:stretch></a:blipFill><a:ln w="12700"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-GB"/></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;

    #[test]
    fn dsp_shapes_in_drawing_resolves_a_blip_fills_bytes_against_the_drawing_parts_own_rels() {
        let tree = RawTree::parse(BLIP_FILL_DRAWING_XML, &XmlLimits::default()).expect("parses");
        let media_bytes = b"not really a jpeg, just raw bytes to round-trip".to_vec();
        let (package, drawing_part_name) = package_with_drawing_and_one_image(&media_bytes);
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 1);
        let s = &shapes[0];
        assert_eq!(s.off_emu, (259428, 225551));
        assert_eq!(s.prst_geom.as_ref().map(|(n, _)| n.as_str()), Some("ellipse"));
        assert_eq!(
            s.fill_ref, None,
            "a:blipFill is the direct fill child here, not a:solidFill -- \
             the two are mutually exclusive"
        );
        assert_eq!(
            s.fill_image_bytes.as_deref(),
            Some(media_bytes.as_slice()),
            "the blip's r:embed must resolve through the DRAWING part's \
             own rels (this test's fixture package gives the slide no \
             rels at all -- only ppt/diagrams/_rels/drawing1.xml.rels \
             carries rId1)"
        );
        assert!(
            !s.fill_image_grayscale,
            "no a:grayscl authored on this blip"
        );
        assert_eq!(
            s.line_ref.as_ref().map(|f| &f.base),
            Some(&FillColorRef::Scheme("lt1".into())),
            "the a:ln-nested schemeClr is unaffected by the fill kind"
        );
    }

    #[test]
    fn dsp_shapes_blip_fill_grayscl_is_read_when_authored() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:blipFill><a:blip xmlns:r="urn:r" r:embed="rId1"><a:grayscl/></a:blip></a:blipFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let media_bytes = b"img".to_vec();
        let (package, drawing_part_name) = package_with_drawing_and_one_image(&media_bytes);
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].fill_image_bytes.as_deref(), Some(media_bytes.as_slice()));
        assert!(shapes[0].fill_image_grayscale);
    }

    #[test]
    fn dsp_shapes_blip_fill_with_a_dangling_rid_resolves_to_no_image_never_fabricated() {
        let xml = br#"<dsp:drawing xmlns:dsp="urn:d" xmlns:a="urn:a"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:blipFill><a:blip xmlns:r="urn:r" r:embed="rIdNoSuchRel"/></a:blipFill></dsp:spPr></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let (package, drawing_part_name) = package_with_drawing_and_one_image(b"unused");
        let shapes = dsp_shapes_in_drawing(&tree, &package, drawing_part_name);
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].fill_image_bytes, None);
        assert!(!shapes[0].fill_image_grayscale);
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
